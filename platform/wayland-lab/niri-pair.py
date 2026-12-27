"""Closed niri session. Only private test children and the outer virtual pointer."""
from contextlib import ExitStack, closing
import json
import os
from pathlib import Path
import runpy
import socket
import subprocess as sp
import time
from unittest.mock import patch

LAB=Path("/lab")
RUN=Path("/tmp/run")
OUT=Path("/shots")
if (not __debug__ or Path(__file__)!=LAB/"niri-pair.py" or Path.cwd()!=LAB
        or Path("/run/user").exists() or os.geteuid()==0
        or any(k in os.environ for k in ("DISPLAY","WAYLAND_DISPLAY","NIRI_SOCKET","SWAYSOCK"))):
    raise SystemExit("Use check-native-glass.sh --unified")
Pointer=runpy.run_path("/lab/pointer.py")["_Pointer"]
common=runpy.run_path("/lab/niri-lab.py")
launch,wait=common["launch"],common["wait"]
MENU_LAYER=os.getenv("MENU_LAYER")=="1"
COMPACT=os.getenv("COMPACT_MENU")=="1"
VERIFY_COMMIT=os.getenv("VERIFY_MENU_COMMIT")=="1"


def connect(stack,niri,path,viewer,desk,bar,dock,theme,key):
    with ExitStack() as tmp:
        ipc=tmp.enter_context(common["connection"](path,niri))
        pids=[viewer.pid,desk.pid]
        pins=[os.pidfd_open(pid) for pid in pids]
        for pin in pins:
            tmp.callback(os.close,pin)
        fds=[ipc.fileno(),bar.fileno(),dock.fileno(),*pins]
        args=[LAB/"adapter",*map(str,[*fds,niri.pid,*pids,int(theme=="dark")])]
        private={"TANDEM_PRIVATE_LAB":"1"}
        if COMPACT:
            private["TANDEM_COMPACT_MENU"]="1"
        if MENU_LAYER:
            # A focus check must not share a stream with layout actions.
            # The parent only keeps a handle for the disconnect exercise.
            menu = stack.enter_context(common["connection"](path,niri))
            private["TANDEM_MENU_FD"] = str(menu.fileno())
            fds.append(menu.fileno())
            with socket.socket(fileno=os.dup(ipc.fileno())) as duplicate:
                for wrong in (ipc,duplicate,bar):
                    test=sp.run(args,stdin=sp.DEVNULL,capture_output=True,timeout=3,
                                env=dict(private,TANDEM_MENU_FD=str(wrong.fileno())),
                                pass_fds=(*fds,duplicate.fileno()))
                    assert test.returncode==2 and not test.stdout
        for i,j in [(4,5),(6,7)]:
            wrong=args.copy()
            if i==4:
                wrong[i],wrong[j]=wrong[j],wrong[i]
            else:
                wrong[i]=str(os.getpid())
            test=sp.run(wrong,stdin=sp.DEVNULL,capture_output=True,env=private,pass_fds=fds,timeout=3)
            assert test.returncode==2 and not test.stdout
        adapter=launch(stack,"adapter-"+str(key),args,private,fds)
        if MENU_LAYER:
            adapter.probe=menu
    wait(adapter,lambda:"PREVIEW state normal" in viewer.log.read_text())
    return adapter


def trial(api,mouse,parent,env,outer,theme,blur):
    with ExitStack() as stack:
        niri,path,display=api["start_niri"](stack,parent,env,blur,overlap=True,unified=True)
        def query(key):
            with common["connection"](path,niri) as sock, sock.makefile("rb") as stream:
                sock.sendall(json.dumps(key).encode()+b"\n")
                line=stream.readline(131073)
                assert len(line)<=131072 and line.endswith(b"\n")
                return json.loads(line)["Ok"][key]
        def row(child):
            rows=[r for r in query("Windows") if r.get("pid")==child.pid]
            assert len(rows)<=1
            return rows[0] if rows else {}
        def frame():
            return api["capture"](parent,env)

        qt=dict(env,WAYLAND_DISPLAY=display,QT_QPA_PLATFORM="wayland",QT_QUICK_BACKEND="software",
                QT_WAYLAND_SHELL_INTEGRATION="xdg-shell",QT_WAYLAND_DISABLE_WINDOWDECORATION="1")
        if Path("/qt/lib").is_dir():
            qt.update(LD_LIBRARY_PATH="/qt/lib",QML2_IMPORT_PATH="/qt/qml",QT_PLUGIN_PATH="/qt/plugins")
        channels={}
        with ExitStack() as ends:
            fds=[]
            for slot in (1,2):
                lead,end=socket.socketpair(type=socket.SOCK_SEQPACKET)
                channels[slot]=stack.enter_context(lead)
                fds.append(ends.enter_context(end).fileno())
            desktop_env=dict(qt,TANDEM_NATIVE_TASK_FD=",".join(map(str,fds)))
            if MENU_LAYER:
                desktop_env["TANDEM_MENU_LAYER"]="1"
            desk=launch(stack,"desktop",["/desktop/tandem-os","--native-task","--windowed","--fresh",
                       "--offline","--"+theme],desktop_env,fds)
        wait(desk,lambda:row(desk).get("is_focused"))
        time.sleep(.8)
        views={}
        adapters={}
        keys={}
        focus,writer=socket.socketpair()
        stack.callback(focus.close)
        stack.callback(writer.close)
        focus.settimeout(3)
        for slot,rect in [(2,api["LOWER"]),(1,api["UPPER"])]:
            with ExitStack() as ends:
                lead,end=socket.socketpair(type=socket.SOCK_SEQPACKET)
                ends.enter_context(end)
                ends.enter_context(lead)
                viewer_env=dict(qt,TANDEM_LAB_GLASS="1",TANDEM_LAB_THEME=theme,TANDEM_LAB_SLOT=str(slot),
                                TANDEM_NATIVE_TASK_FD=str(end.fileno()))
                if blur and os.getenv("TITLE_BLUR"):
                    viewer_env["TANDEM_LAB_TITLE_BLUR"]="1"
                fds=[end.fileno()]
                if slot==1:
                    viewer_env["TANDEM_LAB_FOCUS_FD"]=str(writer.fileno())
                    fds.append(writer.fileno())
                viewer=launch(stack,"viewer-"+str(slot),[LAB/"client","own",LAB/"NativeOverlap.qml"],viewer_env,fds)
                views[slot]=viewer
                keys[slot]=wait(viewer,lambda:common["binding"](path,niri,viewer))
                w,h=rect[2:]
                wait(viewer,lambda:f"LAB frame {w}x{h} scale 1.00 bar 54" in viewer.log.read_text())
                adapters[slot]=connect(stack,niri,path,viewer,desk,lead,channels[slot],theme,slot)
                channels[slot].close()
            time.sleep(.55)
            image=frame()
            api["check_buttons"](image,*rect[:2])
            if slot==2:
                ridge=image
        writer.close()
        assert focus.recv(1)==b"A"
        assert keys[1][0]!=keys[2][0] and keys[1][1]==keys[2][1]
        assert len({v.pid for v in (*views.values(),desk)})==3
        if not blur:
            return ridge,image,None
        control=drive(api,stack,desk,views,adapters,niri,path,keys,env,focus,query,row,mouse,frame,theme,parent,outer)
        return ridge,image,control


def exercise(api,parent,env,outer):
    assert (RUN/parent).is_socket() and not Path("/tmp/.X11-unix").exists()
    report=dict(niri="26.04",renderer="software",desktop_size=[1440,900],ridge=api["RIDGE"])
    if MENU_LAYER:
        report.update(lower_rect=api["LOWER"],upper_rect=api["UPPER"],controls=api["CONTROLS"])
    with closing(Pointer(RUN/parent,*api["SCREEN"])) as mouse:
        if COMPACT:
            assert MENU_LAYER and api["SCREEN"] == (1024,540)
            report=dict(niri="26.04",renderer="software",desktop_size=api["SCREEN"],
                        lower_rect=api["LOWER"],upper_rect=api["UPPER"],physical=False)
            for theme in ("light","dark"):
                mouse.move(989,510)
                _,_,report[theme]=trial(api,mouse,parent,env,outer,theme,True)
            report["passed"]=True
            (OUT/"metrics.json").write_text(json.dumps(report,indent=2)+"\n")
            return
        if os.getenv("CHECK_LOCK")=="1":
            _,_,locked=trial(api,mouse,parent,env,outer,"dark",True)
            report.update(lock=locked,passed=True)
            (OUT/"metrics.json").write_text(json.dumps(report,indent=2)+"\n")
            return
        for theme in ("light","dark"):
            mouse.move(1380,702)
            before,off,_=trial(api,mouse,parent,env,outer,theme,False)
            after,on,control=trial(api,mouse,parent,env,outer,theme,True)
            glass=api["compare_pair"](theme,before,off,after,on)
            assert all(glass["checks"].values())
            report[theme]=dict(glass=glass,control=control)
    report["passed"]=True
    (OUT/"metrics.json").write_text(json.dumps(report,indent=2)+"\n")


def drive(api,stack,desk,views,adapters,niri,path,keys,env,focus,query,row,mouse,frame,theme,parent,outer):
    spaces={r["name"]:r["id"] for r in query("Workspaces")}
    home,shelf=spaces["TandemDesk"],spaces["TandemShelf"]
    assert home!=shelf and keys[1][1]==keys[2][1]==home
    zoom=(12,48,1416,736 if theme=="light" else 730)
    original={1:api["UPPER"],2:api["LOWER"]}
    history=[]
    marks=[]
    key=None
    def state(slot):
        v=views[slot]
        r=row(v)
        assert (v.poll() is None and r and r["id"]==keys[slot][0] and r["is_floating"]
                and r["app_id"]=="org.tandem.LabOwn" and r["workspace_id"] in (home,shelf))
        g=r["layout"]
        rect=tuple(round(a+b) for a,b in zip(g["tile_pos_in_workspace_view"],g["window_offset_in_tile"]))+tuple(g["window_size"])
        return r["workspace_id"],rect,r["is_focused"]
    def settle():
        time.sleep(.7 if os.getenv("RECORD") else .42)
    def park():
        mouse.move(1360,716)
        settle()
    def shot(label):
        im=frame()
        im.save(OUT/(theme+"-"+label+".jpg"),quality=92,subsampling=0)
        return im
    def click(x,y):
        mouse.click(x,y,delay=.12)
    def decisions():
        lines=desk.log.read_text().splitlines()
        return tuple(lines.count("LAB menu-"+tag) for tag in ("request","commit"))
    def operation(label,slot,xy,rect,hidden=False):
        other=3-slot
        frozen=state(other)[:2]
        v=views[slot]
        ctl=adapters[slot]
        msg="PREVIEW state "+("hidden" if hidden else "zoom" if rect==zoom else "normal")
        prev=v.log.read_text().count(msg)
        if label=="menu" and key:
            key(keycode=28)
            print("Return",decisions(),"layers",len(menu_surfaces()),"desktop",row(desk)["is_focused"],flush=True)
        else:
            click(*xy)
        try:
            wait(ctl,lambda:v.log.read_text().count(msg)>prev)
            expected=(shelf if hidden else home,rect,not hidden)
            wait(ctl,lambda:state(slot)==expected)
            assert state(other)[:2]==frozen
            assert any(r["id"]==home and r["is_focused"] and r["is_active"] for r in query("Workspaces"))
        except Exception:
            print("Failed",label,"adapter",ctl.poll(),"viewer",v.poll(),flush=True)
            if v.poll() is None:
                print("geometry",state(slot),flush=True)
            raise
        park()
        history.append(dict(action=label,slot=slot,rect=rect,hidden=hidden))
        print("PASS",theme,label,slot,rect,flush=True)
    def dock(slot):
        return (855 if slot==1 else 930,832)
    def lamp(rect,button):
        return (rect[0]+button,rect[1]+27)

    def menu_surfaces():
        return [s for s in query("Layers") if s["namespace"]=="tandem-menu"]
    def check_menu():
        layers=menu_surfaces()
        assert len(layers)==1,("expected one mapped menu",len(layers))
        layer=layers[0]
        assert layer["layer"]=="Top" and layer["keyboard_interactivity"]=="None"
        assert any(w["id"]==home and w["is_focused"] and w["is_active"]
                   and w["output"]==layer["output"] for w in query("Workspaces"))
        assert row(desk)["is_focused"] and query("FocusedWindow")["pid"]==desk.pid
        assert all(state(k)==(home,original[k],False) for k in (1,2))
        return layer
    def traffic():
        counts={}
        for k,v in views.items():
            log=v.log.read_text()
            counts[k]=(log.count("PREVIEW state "),log.count("PREVIEW image"))
        return counts
    def menu_open():
        assert not menu_surfaces()
        click(232,19)
        wait(desk,menu_surfaces)
        settle()
        return check_menu()

    first=views[1]
    pin=os.pidfd_open(first.pid)
    stack.callback(os.close,pin)
    observer,expect,cancel=common["watch"](stack,path,niri,env,keys[1],pin,focus,first,
             peers=((desk,row(desk)["id"]),(views[2],keys[2][0])))
    expect("focused_floating")
    assert state(1)==(home,original[1],True) and state(2)==(home,original[2],False)
    if COMPACT:
        test=runpy.run_path("/lab/compact-menu.py")["exercise"]
        try:
            return test(stack,outer,parent,mouse,theme,frame,desk,traffic,check_menu,
                        menu_surfaces,expect,wait,row,views,adapters)
        except Exception:
            for slot,a in adapters.items():
                print("Adapter",slot,a.poll(),a.log.read_text()[-128:],flush=True)
            print("Clients",desk.poll(),[v.poll() for v in views.values()],"niri",niri.poll(),flush=True)
            raise
    if os.getenv("CHECK_LOCK")=="1":
        assert not os.getenv("RECORD")
        private_lock=runpy.run_path("/lab/check.py")["lock_private"]
        display=path.name.split(".")[1]
        assert display!=parent and path.name==f"niri.{display}.{niri.pid}.sock"
        if MENU_LAYER:
            # In this variant the switch to the bar already revokes the
            # preview's lease. The non-layer variant tests lock-only revoke.
            idle=traffic()
            menu_open()
            expect("unavailable")
            mouse.move(276,98)
            settle()
            mouse.press()
            settle()
            check_menu()
            assert traffic()==idle
        lock=private_lock(stack,display,env)
        if MENU_LAYER:
            wait(desk,lambda:not menu_surfaces())
            mouse.release()
            settle()
            assert traffic()==idle and not menu_surfaces()
        else:
            expect("unavailable")
        assert lock.poll() is None and query("FocusedWindow") is None
        assert len(query("Windows"))==3
        assert not any(w["is_focused"] for w in query("Windows"))
        assert all(child.poll() is None for child in (desk,*views.values(),*adapters.values()))
        result=dict(revoked=True,windows_alive=3,focused_window=None)
        if MENU_LAYER:
            print("PASS menu cancelled during a held press on lock, no action on release",flush=True)
            if VERIFY_COMMIT:
                assert decisions()==(0,0)
                result.update(requests=0,commits=0)
            result.update(lease_revoked_on_bar_focus=True,menu_dismissed_on_lock=True,
                          release_without_action=True)
        else:
            print("PASS locked private pair revoked without another request, no focus for controls",flush=True)
        return result
    initial=frame()
    origin=time.monotonic()
    if os.getenv("RECORD"):
        record=runpy.run_path("/lab/private_record.py")["Recorder"]
        capture_env=dict(outer,WAYLAND_DISPLAY=parent)
        if Path("/sway").is_dir():
            capture_env["PATH"]="/sway/bin:/usr/bin:/bin"
        movie=record(OUT/(theme+".mp4"),outer=capture_env)
        movie.start()
        stack.callback(movie.finish)
    def mark():
        marks.append(round(time.monotonic()-origin,2))

    menu_info={}
    choice=(276,98)
    def highlight(im):
        # Inside the lower preview's title bar, away from its window lights.
        # Sample the actual uncompressed composite, not the Qt layer buffer.
        box=(251,90,412,113)
        x,y,w,_=original[2]
        assert x<box[0]<choice[0]<box[2]<x+w and y<box[1]<choice[1]<box[3]<y+54
        patch=im.crop(box)
        return sum(api["maxerr"](rgb,(66,118,174))<=6 for rgb in patch.getdata())
    settle()
    if MENU_LAYER:
        # Dismiss over empty desktop first. Merely leaving the panel must not
        # send a request to either preview, nor count as an outside click.
        idle=traffic()
        menu_open()
        outside=(1360,716)
        mouse.move(*outside)
        settle()
        check_menu()
        click(*outside)
        wait(desk,lambda:not menu_surfaces())
        settle()
        assert traffic()==idle and row(desk)["is_focused"]
        assert all(state(k)==(home,original[k],False) for k in (1,2))
        closed=frame()
        layer=menu_open()
        before=highlight(frame())
        mouse.move(*choice)
        settle()
        check_menu()
        if not os.getenv("RECORD"):
            # A held button is not authorization to run a row. Neither is
            # dragging from one valid entry to a different one.
            mouse.press()
            settle()
            check_menu()
            assert traffic()==idle
            mouse.move(choice[0],choice[1]-36)
            settle()
            mouse.release()
            settle()
            check_menu()
            assert traffic()==idle
            mouse.move(*choice)
            settle()
            print("PASS",theme,"held press and release on another row sent no request",flush=True)
            menu_info.update(held_press_no_action=True,cross_row_release_no_action=True)
        selected=highlight(shot("menu"))
        assert selected>=1600 and selected-before>=1400,(before,selected)
        assert traffic()==idle
        menu_info.update(namespace=layer["namespace"],layer=layer["layer"],
                       keyboard_interactivity=layer["keyboard_interactivity"],
                       desktop_focused=True,outside_dismissed_without_action=True,
                       choice=choice,hover_pixels=selected,before_hover_pixels=before,
                       closed_pixels=highlight(closed))
        assert menu_info["closed_pixels"]<100
        regions=[list(map(int,line.split()[-5:])) for line in desk.log.read_text().splitlines()
                 if line.startswith("LAB menu-blur ")]
        assert len(regions)==2 and regions[0]==regions[1]
        x,y,width,height,radius=regions[0]
        assert (y,width,height,radius)==(42,234,166,17)
        assert x+6<choice[0]<x+width-6 and y+42<choice[1]<y+78
        menu_info["blur_region"]=regions[0]
    else:
        click(232,19)
        settle()
        shot("menu")
    if VERIFY_COMMIT:
        if theme=="dark":
            # Register the private keyboard *after* opening the menu. The
            # outer seat may exist before the nested client receives keys.
            # Only repeat the idempotent Home navigation, never Return.
            assert MENU_LAYER and outer["WLR_BACKENDS"]=="headless"
            mouse.move(1360,716)
            settle()
            with patch.dict(os.environ,outer):
                key=runpy.run_path("/lab/pointer.py")["private_key_events"](stack,mouse)
            first_row=(251,54,412,77)
            def top_pixels():
                crop=frame().crop(first_row)
                return sum(api["maxerr"](rgb,(66,118,174))<=6 for rgb in crop.getdata())
            assert top_pixels()<100
            for attempt in range(1,4):
                key(keycode=102)
                check_menu()
                lit=top_pixels()
                if lit>=1600:
                    break
            assert lit>=1600, "keyboard never highlighted the first menu item"
            key(keycode=108)
            check_menu()
            assert top_pixels()<100 and highlight(frame())>=1600
            menu_info.update(home_attempts=attempt,first_row_pixels=lit,return_presses=1)
            print("PASS keyboard ready before Return, Home attempts",attempt,flush=True)
        assert decisions()==(0,0)
    operation("menu",2,choice,original[2])
    front=shot("front")
    if MENU_LAYER:
        wait(desk,lambda:not menu_surfaces())
        assert not row(desk)["is_focused"] and query("FocusedWindow")["pid"]==views[2].pid
        assert state(1)==(home,original[1],False)
        after=traffic()
        assert after[1]==idle[1] and after[2]==(idle[2][0]+1,idle[2][1])
        assert highlight(front)<100
        if VERIFY_COMMIT:
            assert decisions()==(1,1),decisions()
            menu_info.update(requests=1,commits=1,input="return" if theme=="dark" else "mouse")
        menu_info.update(closed_after_selection=True,ack_slot=2,focused_slot=2)
        print("PASS",theme,"menu layer",menu_info,flush=True)
    sample=(560,380,885,541)
    switched=api["diff"](initial,front,sample)
    assert switched>10,switched
    operation("activate",1,dock(1),original[1])
    expect("unavailable")
    assert observer.poll()==0
    mark()
    operation("minimize",1,lamp(original[1],49),original[1],True)
    assert state(2)[2]
    operation("zoom",2,lamp(original[2],71),zoom)
    api["check_buttons"](shot("zoom"),*zoom[:2])
    operation("minimize-enlarged",2,lamp(zoom,49),zoom,True)
    assert row(desk)["is_focused"] and state(1)[0]==state(2)[0]==shelf
    bare=shot("dock")
    assert api["diff"](initial,bare,sample)>10
    mark()
    order=[1,2] if theme=="light" else [2,1]
    for i,slot in enumerate(order):
        operation("restore",slot,dock(slot),zoom if slot==2 else original[1])
        if i==0:
            assert state(3-slot)[0]==shelf
        if slot==2:
            operation("unzoom",2,lamp(zoom,71),original[2])
    if order[-1]!=1:
        operation("activate",1,dock(1),original[1])
    assert state(1)==(home,original[1],True) and state(2)==(home,original[2],False)
    restored=shot("restored")
    delta=api["diff"](initial,restored,sample)
    title=api["diff"](initial,restored,api["RIDGE"])
    assert delta<1 and title<1,(delta,title)
    mark()
    for slot in (1,2):
        click(*lamp(original[slot],28))
        assert views[slot].wait(timeout=4)==0
        assert adapters[slot].wait(timeout=4)==0
        assert not row(views[slot])
        park()
        if slot==1:
            assert state(2)[:2]==(home,original[2])
            # When focus returns Qt can show the three glyphs. Do not
            # confuse a dark glyph at the center with a missing control.
            last=frame()
            x,y=original[2][:2]
            for center,color in [(28,(255,100,93)),(49,(255,190,64)),(71,(79,202,134))]:
                samples=last.crop((x+center-6,y+21,x+center+7,y+34))
                hits=sum(api["maxerr"](rgb,color)<=5 for rgb in samples.getdata())
                assert hits>=36,(center,hits)
            print("PASS",theme,"survivor controls",flush=True)
    assert row(desk)["is_focused"] and len(query("Windows"))==1
    for p in (desk,*views.values()):
        assert ".qml:" not in p.log.read_text(),p.log.read_text()[-360:]
    regions={}
    if os.getenv("TITLE_BLUR"):
        for slot,child in views.items():
            changes=[list(map(int,line.split()[-4:])) for line in child.log.read_text().splitlines()
                     if line.startswith("LAB title-blur ")]
            assert [0,0,original[slot][2],54] in changes
            assert all(0<=h<=55 for x,y,w,h in changes)
            assert any(y>5 and 0<w<original[slot][2] for x,y,w,h in changes)
            assert [0,0,0,0] in changes
            regions[str(slot)]=changes
    result=dict(events=history,title_blur_regions=regions,old_grant_after_return="unavailable",restore_order=order,
                same_identity=True,both_closed=True,sibling_unchanged=True,
                overlap_delta=switched,restored_photo_delta=delta,restored_title_delta=title,chapters=marks)
    if MENU_LAYER:
        result["menu_layer"]=menu_info
    return result
