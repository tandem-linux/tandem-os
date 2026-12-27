"""Drive two separate toplevels only inside check-frame.sh's empty namespace."""
from contextlib import ExitStack, closing
import io
import json
import os
from pathlib import Path
import runpy
import signal
import socket
import subprocess as sp
import time
from PIL import Image

if (not __debug__ or os.geteuid()==0 or Path.cwd()!=Path("/lab")
        or Path(__file__)!=Path("/lab/frame.py") or Path("/run/user").exists()
        or any(k in os.environ for k in ("DISPLAY","SWAYSOCK","WAYLAND_DISPLAY","WAYLAND_SOCKET"))):
    raise SystemExit("Use check-frame.sh")
os.umask(0o077)
T=Path("/tmp/td-win.frame")
RUN=T/"run"
HOME=T/"home"
RUN.mkdir(parents=True)
HOME.mkdir()
(T/"client-focus").symlink_to("/lab/client-focus")
os.environ.update(TANDEM_PRIVATE_LAB="1",XDG_SESSION_TYPE="wayland",LIBGL_ALWAYS_SOFTWARE="1",
                  WLR_BACKENDS="headless",WLR_RENDERER="pixman",WLR_HEADLESS_OUTPUTS="1",
                  WLR_LIBINPUT_NO_DEVICES="1",XDG_RUNTIME_DIR=str(RUN),HOME=str(HOME),
                  DBUS_SESSION_BUS_ADDRESS="unix:path=/tmp/no-session-bus")
if Path("/sway").is_dir():
    os.environ.update(PATH="/sway/bin:/usr/bin:/bin",LD_LIBRARY_PATH="/sway/lib/x86_64-linux-gnu",
                      XDG_DATA_DIRS="/sway/share:/usr/share")
probe=runpy.run_path("/lab/probe.py")
focus=runpy.run_path("/lab/verify_focus.py")
buttons=runpy.run_path("/lab/headless_pointer.py")
Recorder=runpy.run_path("/lab/private_record.py")["Recorder"]
until=probe["until"]

def launch(lab, name, args, env, fds):
    with (T/(name+".log")).open("w") as log:
        proc=sp.Popen(args,stdin=sp.DEVNULL,stdout=log,stderr=sp.STDOUT,
                      env=env,pass_fds=fds,close_fds=True)
    lab.clients[name]=proc
    return proc

def qt_env(lab, theme):
    env=dict(lab.env,QT_QPA_PLATFORM="wayland",QT_QUICK_BACKEND="software",
             QT_AUTO_SCREEN_SCALE_FACTOR="1",QT_WAYLAND_SHELL_INTEGRATION="xdg-shell")
    if Path("/qt/lib").is_dir():
        env.update(LD_LIBRARY_PATH="/qt/lib",QML2_IMPORT_PATH="/qt/qml",QT_PLUGIN_PATH="/qt/plugins")
    return env

def start(lab, theme, pair=False):
    env=qt_env(lab,theme)
    names=("own","twin") if pair else ("own",)
    with ExitStack() as stack:
        channels={}
        dock_fds=[]
        for name in names:
            ctrl,end=socket.socketpair(type=socket.SOCK_SEQPACKET)
            channels[name]=stack.enter_context(ctrl)
            dock_fds.append(stack.enter_context(end).fileno())
        desktop=["/desktop/tandem-os","--native-task","--windowed","--fresh","--offline","--"+theme]
        if pair:
            # Two descriptor numbers for the same socket must be rejected.
            alias=os.dup(dock_fds[0])
            try:
                bad=[alias,dock_fds[0]]
                check=sp.run(desktop,env=dict(env,TANDEM_NATIVE_TASK_FD=",".join(map(str,bad))),
                             stdin=sp.DEVNULL,capture_output=True,pass_fds=bad,timeout=5)
                assert check.returncode==2
            finally:
                os.close(alias)
        launch(lab,"qt",desktop,dict(env,TANDEM_NATIVE_TASK_FD=",".join(map(str,dock_fds))),dock_fds)
        until("map desktop",lambda:lab.node("qt"))
        assert lab.node("qt")["rect"]==dict(x=0,y=0,width=1440,height=810)
        time.sleep(.55)
        for i,name in enumerate(names):
            ctrl,end=socket.socketpair(type=socket.SOCK_SEQPACKET)
            with ctrl:
                with end:
                    e=dict(env,TANDEM_NATIVE_TASK_FD=str(end.fileno()),TANDEM_LAB_GLASS="1",TANDEM_LAB_THEME=theme)
                    if pair: e["TANDEM_LAB_SLOT"]=str(i+1)
                    launch(lab,name,["/lab/client","own","/lab/Preview.qml"],e,[end.fileno()])
                until("map "+name,lambda:lab.node(name) and lab.node(name)["focused"])
                if pair:
                    x,y,w,h=[(107,70,809,512),(539,157,819,516)][i]
                    lab.change(name,f"resize set width {w} px height {h} px, move absolute position {x} px {y} px")
                    until("settled "+name,lambda:lab.node(name)["rect"]==dict(x=x,y=y,width=w,height=h)
                          and f"LAB frame {w}x{h} scale 1.00 bar 54" in lab.log(name))
                bind(lab,theme,name,"adapter"+str(i) if i else "adapter",ctrl,channels[name])
                channels[name].close()

def bind(lab,theme,name,key,bar,dock):
    with ExitStack() as stack:
        ipc=stack.enter_context(socket.socket(socket.AF_UNIX))
        ipc.connect(str(lab.ipc))
        pids=[lab.clients[k].pid for k in (name,"qt")]
        pins=[]
        for pid in pids:
            pin=os.pidfd_open(pid)
            stack.callback(os.close,pin)
            pins.append(pin)
        fds=[ipc.fileno(),bar.fileno(),dock.fileno(),*pins]
        def args_for(identity,handles=fds):
            return ["/lab/adapter",*map(str,[*handles,*identity,int(theme=="dark")])]
        prior=lab.node(name)["rect"]
        # Change only the compositor identity or only the pidfd order.
        # Swapping the numeric PIDs as well would also fail the app_id test.
        for bogus in [args_for([os.getpid(),*pids]),
                      args_for([lab.compositor.pid,*pids],[*fds[:3],*reversed(pins)])]:
            refused=sp.run(bogus,stdin=sp.DEVNULL,capture_output=True,pass_fds=fds,
                           env={"TANDEM_PRIVATE_LAB":"1"},timeout=3)
            assert refused.returncode==2 and not refused.stdout and lab.node(name)["rect"]==prior
        args=args_for([lab.compositor.pid,*pids])
        ctl=launch(lab,key,args,{"TANDEM_PRIVATE_LAB":"1"},fds)
    until("confirmed frame binding",lambda: "PREVIEW state normal" in lab.log(name) or ctl.poll() is not None)
    assert ctl.poll() is None, lab.log(key)

def capture(lab,theme,key):
    data=sp.check_output(["grim","-t","ppm","-"],env=lab.env,timeout=4)
    img=Image.open(io.BytesIO(data))
    assert img.size==(1440,810)
    img.save(f"/shots/{theme}-{key}.jpg",quality=92,subsampling=1)
    return img

def exercise(lab,mouse,theme):
    start(lab,theme)
    ctl=lab.clients["adapter"]
    initial=lab.node("own")
    target=initial["id"]
    initial_rect=initial["rect"]
    dock=lab.node("qt")
    assert dock["id"]!=target and dock["pid"]!=initial["pid"] and initial_rect["width"]==908
    def node():
        n=lab.node("own")
        assert n and n["id"]==target and n["pid"]==initial["pid"]
        return n
    def click(dx,dy=27):
        r=node()["rect"]
        pad=16 if r["width"]==908 else 0
        mouse.click(r["x"]+dx+pad,r["y"]+dy+pad)
    def pause():
        time.sleep(1.22 if os.getenv("RECORD") else .43)
    def ack(state,trigger):
        line="PREVIEW state "+state
        before=lab.log("own").count(line)
        trigger()
        until(state,lambda:lab.log("own").count(line)==before+1 or ctl.poll()!=None)
        assert ctl.poll() is None,lab.log("adapter")
        n=node()
        assert n["visible"]==(state!="hidden") and n["focused"]==(state!="hidden")
        assert lab.node("qt")["rect"]==dock["rect"]
        if state=="normal": assert n["rect"]==initial_rect
        return n["rect"]
    report={"original":initial_rect,"wrong_compositor_refused":True,"wrong_pidfd_refused":True}
    with ExitStack() as stack:
        observer,ctrl=stack.enter_context(focus["observe"](lab))
        read=focus["read"]
        focus["grant"](ctrl)
        read(observer,focus["FLOATING"])
        mouse.move(1250,630)
        pause()
        if os.getenv("RECORD"):
            movie=Recorder(Path("/shots")/(theme+".mp4"))
            movie.start()
            stack.callback(movie.finish)
        pause()
        first=capture(lab,theme,"normal")
        zoom=ack("zoom",lambda:click(71))
        assert zoom["width"]>initial_rect["width"] and zoom["height"]>initial_rect["height"]
        assert zoom["y"]>=38 and zoom["y"]+zoom["height"]<=(705 if theme=="light" else 698)
        report["zoom"]=zoom
        pause()
        enlarged=capture(lab,theme,"zoom")
        ack("hidden",lambda:click(49))
        read(observer,focus["OFF"])
        assert lab.node("qt")["focused"]
        pause()
        hidden=capture(lab,theme,"dock")
        # Check pixels from the private compositor as well as its metadata.
        # A stale surface or a permanently transparent one must fail here.
        def sample(img):
            return img.crop((410,245,1030,540)).resize((24,12)).tobytes()
        def delta(a,b):
            return sum(abs(x-y) for x,y in zip(sample(a),sample(b)))/len(sample(a))
        assert delta(enlarged,hidden)>15
        dock_click=lambda: mouse.click(884,742)
        assert ack("zoom",dock_click)==zoom
        read(observer,focus["OFF"])
        pause()
        assert delta(enlarged,capture(lab,theme,"zoom-back"))<1
        ack("normal",lambda:click(71))
        pause()
        assert delta(first,capture(lab,theme,"normal-back"))<1
        report["zoom_restore_exact"]=True
        orig=lab.log("own").count("PREVIEW image")
        click(initial_rect["width"]-32-74)
        until("next image",lambda:lab.log("own").count("PREVIEW image")==orig+1)
        pause()
        focus["grant"](ctrl)
        read(observer,focus["FLOATING"])
        ack("hidden",lambda:click(49))
        pause()
        ack("normal",dock_click)
        # A transition away and back between queries still revokes a grant.
        read(observer,focus["OFF"])
        mouse.move(1210,620)
        pause()
        report["normal_restore_exact"]=True
        report["old_grant_after_restore"]="unavailable"
        assert lab.log("own").count("PREVIEW image")==orig+1
        restored=capture(lab,theme,"restored")
        assert delta(first,restored)>15
        report["photo_region_checked"]=True
        click(28)
        assert lab.clients["own"].wait(timeout=4)==0
        assert ctl.wait(timeout=3)==0 and observer.wait(timeout=3)==0
        assert not observer.stdout.read()
        pause()
        assert lab.node("qt")["focused"] and lab.node("qt")["id"]==dock["id"]
        footer=(833,730,954,755)
        after=capture(lab,theme,"closed").crop(footer)
        def diff_dock(img):
            return sum(abs(x-y) for x,y in zip(after.tobytes(),img.crop(footer).tobytes()))
        assert diff_dock(first)<1000 and diff_dock(hidden)>5000
        report["client_exit_reclaimed"]=True
        for key in ["own","qt"]:
            assert ".qml:" not in lab.log(key),lab.log(key)[-600:]
    print("PASS",theme,"real desktop Dock + floating viewer",report,flush=True)
    return report

def disconnect(lab,mouse,mode):
    """Only the disposable photo viewer may auto-close after loss of its owner."""
    start(lab,"light")
    viewer,desk,ctl=(lab.clients[k] for k in ("own","qt","adapter"))
    r=lab.node("own")["rect"]
    if mode=="unresponsive":
        ctl.send_signal(signal.SIGSTOP)
        until("paused adapter",lambda:"State:\tT" in Path(f"/proc/{ctl.pid}/status").read_text())
    try:
        mouse.click(r["x"]+65,r["y"]+43)
        if mode!="unresponsive":
            until("hidden viewer",lambda:"PREVIEW state hidden" in lab.log("own"))
            assert not lab.node("own")["visible"]
            if mode=="adapter":
                ctl.kill()
            elif mode=="desktop":
                desk.terminate()
            else:
                raise AssertionError(mode)
        assert viewer.wait(timeout=6)==0
        assert not any(v.get("pid")==viewer.pid for v in probe["walk"](lab.msg("get_tree")))
        if mode!="desktop":
            assert lab.node("qt")["focused"]
        assert ".qml:" not in lab.log("own")
    finally:
        if mode=="unresponsive": ctl.send_signal(signal.SIGCONT)
    assert ctl.wait(timeout=3)==(-signal.SIGKILL if mode=="adapter" else 0)
    if desk.poll() is None: desk.terminate()
    desk.wait(timeout=4)
    lab.clients.clear()
    print("PASS",mode,"no orphaned viewer",flush=True)
    return True

def viewer_click(lab,mouse,key,button):
    r=lab.node(key)["rect"]
    inset=0 if r["width"]>1200 else 16
    mouse.click(r["x"]+inset+button,r["y"]+inset+27)

def slot_click(mouse,key):
    mouse.click(855 if key=="own" else 930,742)

def paired(lab,mouse,theme):
    start(lab,theme,True)
    keys=("own","twin")
    ctl={"own":"adapter","twin":"adapter1"}
    initial={key:lab.node(key) for key in keys}
    assert initial["own"]["app_id"]==initial["twin"]["app_id"]=="org.tandem.LabOwn"
    for field in ("id","pid"):
        assert initial["own"][field]!=initial["twin"][field]
    def node(k):
        n=lab.node(k)
        assert n["id"]==initial[k]["id"] and n["pid"]==initial[k]["pid"]
        return n
    def ack(k,state,trigger):
        other=keys[1-keys.index(k)]
        frozen=node(other)
        msg="PREVIEW state "+state
        count=lab.log(k).count(msg)
        trigger()
        until(k+" "+state,lambda:lab.log(k).count(msg)==count+1 or lab.clients[ctl[k]].poll() is not None)
        assert lab.clients[ctl[k]].poll() is None
        n=node(k)
        assert n["visible"]==(state!="hidden") and n["focused"]==(state!="hidden")
        if state=="normal":
            assert n["rect"]==initial[k]["rect"]
        sibling=node(other)
        for field in ("rect","visible","fullscreen_mode"):
            assert frozen[field]==sibling[field],(other,field)
        return n["rect"]
    def dock(k,state):
        return ack(k,state,lambda:slot_click(mouse,k))
    def light(k,button,state):
        return ack(k,state,lambda:viewer_click(lab,mouse,k,button))
    def beat():
        time.sleep(1.18 if os.getenv("RECORD") else .49)
    def park():
        mouse.move(1255,673)
    report={"original":[initial[k]["rect"] for k in keys],"separate_pid_and_surface":True,
            "same_app_id":True,"duplicate_channel_refused":True}
    markers=[]
    with ExitStack() as stack:
        observer,ctrl=stack.enter_context(focus["observe"](lab))
        read=focus["read"]
        grant=focus["grant"]
        # B has the same public app_id but is not A's process.
        grant(ctrl,permitted=False)
        read(observer,focus["OFF"])
        park()
        beat()
        origin=time.monotonic()
        if os.getenv("RECORD"):
            movie=Recorder(Path("/shots")/(theme+".mp4"))
            movie.start()
            stack.callback(movie.finish)
        def mark():
            markers.append(round(time.monotonic()-origin,2))
        beat()
        start_frame=capture(lab,theme,"normal")
        # The menu uses the same typed task channel as the two Dock buttons.
        mouse.click(232,19)
        beat()
        capture(lab,theme,"menu")
        ack("own","normal",lambda:mouse.click(276,66))
        report["menu_switch"]=True
        grant(ctrl)
        read(observer,focus["FLOATING"])
        park()
        beat()
        first=capture(lab,theme,"front")
        # Actual overlap must have changed, not just a window-tree flag.
        def pixels(img,box):
            return img.crop(box).resize((32,16)).tobytes()
        def diff(a,b,box=(615,276,824,484)):
            va,vb=pixels(a,box),pixels(b,box)
            return round(sum(abs(i-j) for i,j in zip(va,vb))/len(va),2)
        assert diff(first,start_frame)>12
        mark()
        light("own",49,"hidden")
        beat()
        zoom=light("twin",71,"zoom")
        assert zoom["width"]==1416 and zoom["y"]==48
        report["zoom"]=zoom
        beat()
        capture(lab,theme,"zoom")
        light("twin",49,"hidden")
        assert lab.node("qt")["focused"] and not any(node(k)["visible"] for k in keys)
        beat()
        hidden=capture(lab,theme,"dock")
        # Restore FIFO in light, LIFO in dark. Neither restoration may
        # inadvertently pop the other member of Sway's shared scratchpad.
        mark()
        order=("own","twin") if theme=="light" else ("twin","own")
        report["restore_order"]=[keys.index(k)+1 for k in order]
        for i,k in enumerate(order):
            if k=="twin":
                assert dock(k,"zoom")==zoom
                beat()
                light(k,71,"normal")
            else:
                dock(k,"normal")
                read(observer,focus["OFF"])
            if not i: assert not node(order[1])["visible"]
            park()
            beat()
        if theme=="dark":
            dock("twin","normal")
            park()
            beat()
        restored=capture(lab,theme,"restored")
        assert diff(start_frame,restored)<1
        assert diff(first,hidden)>12 or diff(start_frame,hidden)>12
        assert all(node(k)["rect"]==initial[k]["rect"] and node(k)["visible"] for k in keys)
        report.update(overlap_mean_difference=diff(first,start_frame),restored_mean_change=diff(start_frame,restored),
                      sibling_geometry_unchanged=True,old_grant_after_restore="unavailable",both_hidden=True)
        mark()
        dock("own","normal")
        park()
        beat()
        viewer_click(lab,mouse,"own",28)
        assert lab.clients["own"].wait(timeout=4)==0 and lab.clients["adapter"].wait(timeout=3)==0
        assert observer.wait(timeout=3)==0 and not observer.stdout.read()
        assert node("twin")["visible"] and node("twin")["rect"]==initial["twin"]["rect"]
        beat()
        # Still clickable under the original, non-compacted Dock index.
        slot_click(mouse,"twin")
        until("surviving window",lambda:node("twin")["focused"])
        beat()
        viewer_click(lab,mouse,"twin",28)
        assert lab.clients["twin"].wait(timeout=4)==0 and lab.clients["adapter1"].wait(timeout=3)==0
        assert lab.node("qt")["focused"]
        beat()
        report.update(both_closed=True,chapters=markers)
        for name in ("own","twin","qt"):
            assert ".qml:" not in lab.log(name),lab.log(name)[-700:]
    print("PASS paired",theme,"same app ID, independent focus, hide both, restore",report["restore_order"],
          "zoom preserved, revocation, sibling close",flush=True)
    return report

def paired_failure(lab,mouse,stall=False):
    start(lab,"light",True)
    original=lab.node("twin")
    # While the QML surface is contracting, the user takes control by
    # selecting the sibling. Never hide or kill the original on a stale click.
    before=lab.log("twin").count("PREVIEW state normal")
    viewer_click(lab,mouse,"twin",49)
    lab.change("own","focus")
    until("stale hide declined",lambda:lab.log("twin").count("PREVIEW state normal")==before+1)
    time.sleep(.45)
    assert lab.node("own")["focused"] and lab.node("twin")["visible"]
    assert lab.node("twin")["rect"]==original["rect"]
    slot_click(mouse,"twin")
    until("focus recovered",lambda:lab.node("twin")["focused"])
    for k in ("twin","own"):
        viewer_click(lab,mouse,k,49)
        until("hidden "+k,lambda:"PREVIEW state hidden" in lab.log(k))
    assert not lab.node("twin")["visible"] and not lab.node("own")["visible"]
    adapter=lab.clients["adapter"]
    if stall:
        adapter.send_signal(signal.SIGSTOP)
        try:
            until("frozen while hidden",lambda:"State:\tT" in Path(f"/proc/{adapter.pid}/status").read_text())
            slot_click(mouse,"own")
            assert lab.clients["own"].wait(timeout=7)==0
            assert "PREVIEW hidden adapter timeout" in lab.log("own")
        finally:
            adapter.send_signal(signal.SIGCONT)
        assert adapter.wait(timeout=3)==0
    else:
        adapter.kill()
        assert adapter.wait(timeout=3)==-signal.SIGKILL
        assert lab.clients["own"].wait(timeout=4)==0
    until("removed first",lambda:not any(n.get("pid")==lab.clients["own"].pid
                                          for n in probe["walk"](lab.msg("get_tree"))))
    slot_click(mouse,"own")
    time.sleep(.32)
    assert not lab.node("twin")["visible"]
    slot_click(mouse,"twin")
    until("selective restore",lambda:lab.node("twin")["focused"] and lab.node("twin")["visible"])
    after=lab.node("twin")
    assert all(after[f]==original[f] for f in ("rect","pid","id"))
    time.sleep(.48)
    viewer_click(lab,mouse,"twin",28)
    assert lab.clients["twin"].wait(timeout=4)==0 and lab.clients["adapter1"].wait(timeout=3)==0
    assert lab.node("qt")["focused"]
    print("PASS", "stall" if stall else "loss",
          "of hidden adapter 1 does not redirect its Dock slot or lose window 2",flush=True)
    return dict(lost_adapter=1,orphan_reclaimed=True,old_slot_inert=True,survivor_restored=True,
                stale_hide_declined=True)

def main():
    lab=probe["Lab"](T)
    try:
        lab.connect()
        assert lab.ipc.parent==(RUN/lab.env["WAYLAND_DISPLAY"]).parent==RUN
        assert not Path("/tmp/.X11-unix").exists()
        os.environ["WAYLAND_DISPLAY"]=lab.env["WAYLAND_DISPLAY"]
        report={"compositor":lab.msg("get_version")["human_readable"]}
        with closing(buttons["connect_pointer"]()) as mouse:
            for theme in ("light","dark"):
                report[theme]=(paired if os.getenv("PAIR") else exercise)(lab,mouse,theme)
                lab.clients["qt"].terminate()
                lab.clients["qt"].wait(timeout=5)
                lab.clients.clear()
            if os.getenv("PAIR"):
                for key in ("reclaim","stall"):
                    report[key]=paired_failure(lab,mouse,key=="stall")
                    lab.clients["qt"].terminate()
                    lab.clients["qt"].wait(timeout=5)
                    lab.clients.clear()
            else:
                report["reclaim"]={mode:disconnect(lab,mouse,mode)
                                   for mode in ("adapter","desktop","unresponsive")}
        Path("/shots/frame.json").write_text(json.dumps(report,indent=2)+"\n")
    except Exception:
        for key in lab.clients:
            print(key,lab.log(key)[-1100:])
        for v in probe["walk"](lab.msg("get_tree")):
            print([v.get(k) for k in ("id","type","name","app_id","focused","visible","rect","fullscreen_mode")])
        raise
    finally:
        lab.close()

if __name__=="__main__":
    main()
