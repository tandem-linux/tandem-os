"""Two private synthetic outputs. No option accepts a display, PID or input."""
import contextlib
import io
import json
import os
from pathlib import Path
import re
import runpy
import socket
import struct
import subprocess as sp
import time
from PIL import Image

if (not __debug__ or os.geteuid()==0 or Path(__file__)!=Path("/lab/outputs.py")
        or Path.cwd()!=Path("/lab") or Path("/run/user").exists()
        or any(k in os.environ for k in ("WAYLAND_DISPLAY","DISPLAY","SWAYSOCK","WAYLAND_SOCKET"))):
    raise SystemExit("Use check-outputs.sh")
os.umask(0o077)
T=Path("/tmp")
RUN=T/"run"
HOME=T/"home"
RUN.mkdir()
HOME.mkdir()
(T/"client-focus").symlink_to("/lab/client-focus")
os.environ.update(TANDEM_PRIVATE_LAB="1",XDG_SESSION_TYPE="wayland",LIBGL_ALWAYS_SOFTWARE="1",
                  WLR_BACKENDS="headless",WLR_RENDERER="pixman",WLR_HEADLESS_OUTPUTS="2",
                  WLR_LIBINPUT_NO_DEVICES="1",XDG_RUNTIME_DIR=str(RUN),HOME=str(HOME),
                  DBUS_SESSION_BUS_ADDRESS="unix:path=/tmp/no-session-bus")
if Path("/sway").is_dir():
    os.environ.update(PATH="/sway/bin:/usr/bin:/bin",LD_LIBRARY_PATH="/sway/lib/x86_64-linux-gnu",
                      XDG_DATA_DIRS="/sway/share:/usr/share")
probe=runpy.run_path("/lab/probe.py")
focus=runpy.run_path("/lab/verify_focus.py")
pointer=runpy.run_path("/lab/pointer.py")["_Pointer"]
until=probe["until"]
PANELS={"HEADLESS-1":(0,1000,600,1),"HEADLESS-2":(1000,850,600,2)}


def outputs(lab):
    active={row["name"]:(row["rect"]["x"],row["rect"]["width"],row["rect"]["height"],row["scale"])
            for row in lab.msg("get_outputs") if row["active"]}
    assert active==PANELS,active
    return active


def nested(lab):
    binary=Path("/lab/niri")
    if not binary.is_file():
        return "not tested"
    cfg=T/"niri.kdl"
    cfg.write_text("xwayland-satellite { off; }\nanimations { off; }\nhotkey-overlay { skip-at-startup; }\n")
    env=dict(lab.env,WINIT_UNIX_BACKEND="wayland",RUST_LOG="warn")
    env.pop("LD_LIBRARY_PATH",None)
    if Path("/niri-libs").is_dir():
        env["LD_LIBRARY_PATH"]="/niri-libs"
    assert sp.check_output([binary,"--version"],env=env,text=True,timeout=5).split()[:2]==["niri","26.04"]
    niri=lab.launch("niri",[binary,"-c",cfg],env)
    try:
        path=until("nested niri",lambda:next(RUN.glob(f"niri.wayland-*.{niri.pid}.sock"),None))
        with socket.socket(socket.AF_UNIX) as ipc:
            ipc.settimeout(5)
            ipc.connect(str(path))
            pid,uid,_=struct.unpack("3i",ipc.getsockopt(socket.SOL_SOCKET,socket.SO_PEERCRED,12))
            assert pid==niri.pid and uid==os.geteuid() and niri.poll() is None
            ipc.sendall(b'"Outputs"\n')
            with ipc.makefile("rb") as reader:
                reply=reader.readline(16384)
            assert reply.endswith(b"\n")
            count=len(json.loads(reply)["Ok"]["Outputs"])
            assert count>0
            print("INFO outer outputs",len(outputs(lab)),"nested niri 26.04 Winit outputs",count,flush=True)
            return count
    finally:
        niri.terminate()
        niri.wait(timeout=4)


def shot(lab, output=None):
    args=["grim","-t","ppm"]
    if output:
        args+=["-o",output,"-s",str(PANELS[output][3])]
    else:
        args+=["-s","1"]
    frame=Image.open(io.BytesIO(sp.check_output([*args,"-"],env=lab.env,timeout=5)))
    frame.load()
    return frame


def frame(lab, key, output, *, buffer_scale=None):
    x,w,h,scale=PANELS[output]
    if buffer_scale is not None:
        scale=buffer_scale
    def fits():
        node=lab.node(key)
        entries=re.findall(r"LAB frame (.+)",lab.log(key))
        return (node and node["rect"]==dict(x=x,y=0,width=w,height=h) and not node["deco_rect"]["height"]
                and entries and entries[-1]==f"{w}x{h} scale {scale:.2f} bar 54")
    until("logical size and scale on "+output,fits)
    assert lab.log(key).count("LAB shared WindowBar")==1
    assert lab.node(key)["app_id"]=="org.tandem.LabOwn" and lab.node(key)["shell"]=="xdg_shell"


def lights(lab,key,output):
    frame(lab,key,output)
    _,w,h,scale=PANELS[output]
    expected=[(255,100,93),(255,190,64),(79,202,134)]
    def ready():
        raw=shot(lab,output)
        assert raw.size==(w*scale,h*scale)
        for dx,col in zip((28,49,71),expected):
            px=raw.getpixel((dx*scale,27*scale))
            if max(abs(a-b) for a,b in zip(px,col))>4:
                return False
        # The photo begins immediately below the shared title bar.
        return raw.getpixel((120*scale,54*scale-1))!=raw.getpixel((120*scale,54*scale))
    until("active RGB controls and rendered title edge on "+output, ready)
    return 54*scale


def menu(lab,mouse,key,output, *, buffer_scale=None):
    left,w,_,_=PANELS[output]
    for state in (1,0):
        prior=lab.log(key).count("LAB layout true")
        mouse.click(left+w-33,27)
        until("B layout button",lambda: lab.log(key).count("LAB layout true")==prior+1)
        mouse.click(left+w-88,78)
        until("fullscreen transition",lambda:lab.node(key)["fullscreen_mode"]==state)
    frame(lab,key,output,buffer_scale=buffer_scale)


def move(lab,first,second):
    lab.change("own","move container to output "+second)
    lab.change("qt","move container to output "+first)
    lab.focus("own")
    frame(lab,"own",second)
    frame(lab,"qt",first)


def drag(lab,mouse,height=54,grant=None):
    lab.change("own","floating enable, resize set width 670 px height 414 px, move absolute position 90 px 70 px")
    until("floating on first output",lambda: lab.node("own")["rect"]==dict(x=90,y=70,width=670,height=414))
    until("floating first scale",lambda:f"670x414 scale 1.00 bar {height}" in lab.log("own"))
    if grant:
        grant()
    mouse.move(410,70+height//2)
    time.sleep(.18)
    mouse.press()
    try:
        for x in (424,510,670,820,945,1080,1210,1340,1440):
            time.sleep(.085)
            mouse.move(x,115)
        time.sleep(.2)
    finally:
        mouse.release()
    until("floating drag across outputs",lambda:lab.node("own")["rect"]["x"]>=1000)
    until("buffer scale after title drag",lambda:f"670x414 scale 2.00 bar {height}" in lab.log("own"))
    assert re.search(r"xdg_toplevel[#@]\d+\.move\(",lab.log("own"))
    print("PASS title drag through xdg_toplevel.move to second output",flush=True)


def qt_env(lab,theme):
    env=dict(lab.env,QT_QPA_PLATFORM="wayland",QT_QUICK_BACKEND="software",
             QT_AUTO_SCREEN_SCALE_FACTOR="1",QT_WAYLAND_SHELL_INTEGRATION="xdg-shell",
             WAYLAND_DEBUG="client",TANDEM_LAB_GLASS="1",TANDEM_LAB_THEME=theme)
    if Path("/qt/lib").is_dir():
        env.update(LD_LIBRARY_PATH="/qt/lib",QML2_IMPORT_PATH="/qt/qml",QT_PLUGIN_PATH="/qt/plugins")
    return env


def dispatch(lab,mouse,x,height=54):
    pos=lab.node("own")["rect"]
    mouse.click(pos["x"]+x,pos["y"]+height//2)


def drag_regression(lab,mouse,qml,height,theme):
    env=qt_env(lab,theme)
    if height==54:
        del env["TANDEM_LAB_GLASS"]
    lab.command("focus output HEADLESS-1")
    proc=lab.launch("own",["/lab/client","own",qml],env)
    lab.clients["own"]=proc
    # A node can already exist while Qt is still handling the initial
    # tiled configure. Wait for the first actual 1x frame before resizing.
    until("fixture mapped",lambda: lab.node("own") and lab.node("own")["focused"]
          and f"LAB frame 1000x600 scale 1.00 bar {height}" in lab.log("own"))
    drag(lab,mouse,height)
    dispatch(lab,mouse,71,height)
    until("first click after handoff",lambda:".set_maximized(" in lab.log("own"))
    dispatch(lab,mouse,28,height)
    assert proc.wait(timeout=4)==0
    assert not re.search(r"\.qml:\d+:|\.js:\d+:",lab.log("own"))
    del lab.clients["own"]
    print("PASS",Path(qml).name,theme,"drag, first click maximize request, close",flush=True)


def exercise(lab,mouse,theme):
    env=qt_env(lab,theme)
    for key,output in zip(("own","qt"),PANELS):
        lab.command("focus output "+output)
        lab.clients[key]=lab.launch(key,["/lab/client","own","/lab/Dual.qml"],env)
        until("QT map "+key,lambda:lab.node(key))
        frame(lab,key,output)
    assert lab.clients["own"].pid!=lab.clients["qt"].pid
    lab.focus("own")
    read,grant,denied,tiled=map(focus.get,("read","grant","OFF","TILED"))
    with focus["observe"](lab) as (observer,ctrl):
        read(observer,denied)
        grant(ctrl)
        read(observer,tiled)
        one,two=PANELS
        pixels=[lights(lab,"own",one)]
        menu(lab,mouse,"own",one)
        mouse.move(501,330)
        # Explicitly renew after the layout test. Fullscreen transitions
        # may themselves retract a permission before moving the windows.
        grant(ctrl)
        read(observer,tiled)
        move(lab,one,two)
        read(observer,denied)
        pixels.append(lights(lab,"own",two))
        grant(ctrl)
        read(observer,tiled)
        menu(lab,mouse,"own",two)
        mouse.move(1490,250)
        grant(ctrl)
        read(observer,tiled)
        lab.focus("qt")
        lab.focus("own")
        read(observer,denied)
        lab.focus("qt")
        grant(ctrl,permitted=False)
        read(observer,denied)
        lab.focus("own")
        grant(ctrl)
        read(observer,tiled)
        time.sleep(.3)
        image=shot(lab)
        assert image.size==(1850,600)
        image.save(Path("/shots")/(theme+".jpg"),quality=87,subsampling=1)
        move(lab,two,one)
        pixels.append(lights(lab,"own",one))
        read(observer,denied)
        grant(ctrl)
        read(observer,tiled)
        assert pixels==[54,108,54]
        print("PASS",theme,"tiled round trip, B",pixels,"fullscreen x2, cross-output and focus revocation",flush=True)
        # Real button activation is distinct from compositor policy. Capture
        # the requests on the client's own wire, never claim forced behaviour.
        def before_drag():
            read(observer,denied)
            grant(ctrl)
            read(observer,focus["FLOATING"])
        drag(lab,mouse,grant=before_drag)
        read(observer,denied)
        grant(ctrl)
        read(observer,focus["FLOATING"])
        initial=lab.node("own")["rect"]
        dispatch(lab,mouse,71)
        until("maximize request",lambda:".set_maximized(" in lab.log("own"))
        time.sleep(.35)
        zoom_changed=lab.node("own")["rect"]!=initial
        dispatch(lab,mouse,49)
        until("minimize request",lambda:".set_minimized(" in lab.log("own"))
        time.sleep(.35)
        still_visible=bool(lab.node("own") and lab.node("own")["visible"])
        dispatch(lab,mouse,28)
        assert lab.clients["own"].wait(timeout=4)==0
        assert observer.wait(timeout=3)==0 and not observer.stdout.read()
        print("PASS",theme,"maximize/minimize requests, geometry changed",zoom_changed,
              "visible after minimize",still_visible,"close and pidfd cleanup",flush=True)
        assert not any(re.search(r"\.qml:\d+:|\.js:\d+:",lab.log(k)) for k in ("qt","own"))
        return dict(title_physical=pixels,fullscreen_cycles=2,crossing_revoked=True,
                    same_id_refused=True,focus_return_revoked=True,xdg_drag=True,drag_revoked=True,
                    maximize_requested=True,geometry_changed_after_maximize=zoom_changed,
                    minimize_requested=True,visible_after_minimize=still_visible,close_and_reclaim=True)


def main():
    lab=probe["Lab"](T)
    try:
        lab.connect()
        assert (RUN/lab.env["WAYLAND_DISPLAY"]).parent==lab.ipc.parent==RUN
        assert not Path("/tmp/.X11-unix").exists()
        report={"sway":outputs(lab),"nested_outputs":nested(lab)}
        outputs(lab)
        with contextlib.closing(pointer(RUN/lab.env["WAYLAND_DISPLAY"],1850,600)) as mouse:
            for theme in ("light","dark"):
                report[theme]=exercise(lab,mouse,theme)
                lab.clients["qt"].terminate()
                lab.clients["qt"].wait(timeout=4)
                lab.clients.clear()
            drag_regression(lab,mouse,"/project/platform/wayland-lab/Native.qml",54,"light")
            drag_regression(lab,mouse,"/lab/Glass.qml",68,"light")
            drag_regression(lab,mouse,"/lab/Glass.qml",68,"dark")
            report["first_click_after_drag"]=["Native","Glass light","Glass dark"]
        Path("/shots/report.json").write_text(json.dumps(report,indent=2)+"\n")
    except Exception:
        for key in lab.clients:
            lines=[s for s in lab.log(key).splitlines() if "LAB " in s or ".qml:" in s or ".js:" in s]
            print(key,lines[-10:])
        raise
    finally:
        lab.close()


if __name__=="__main__":
    main()
