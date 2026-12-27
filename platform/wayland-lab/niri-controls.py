"""Isolated Qt protocol requests vs compositor geometry. No public endpoint."""
from contextlib import ExitStack, closing
import json
import os
from pathlib import Path
import re
import runpy
import select
import subprocess as sp
import sys
import time
from PIL import ImageChops

LAB=Path("/lab")
RUN=Path("/tmp/run")
if (not __debug__ or os.geteuid()==0 or Path(__file__)!=LAB/"niri-controls.py"
        or Path.cwd()!=LAB or Path("/run/user").exists() or sys.argv[1:] not in (["controls"], ["reorder"], ["plain"], ["record"])
        or any(k in os.environ for k in ("WAYLAND_DISPLAY","DISPLAY","SWAYSOCK","WAYLAND_SOCKET"))):
    raise SystemExit("Use check-niri-controls.sh")
helpers=runpy.run_path("/lab/niri-lab.py")
wait,launch,connection,capture=(helpers[k] for k in ("wait","launch","connection","capture"))
Pointer=runpy.run_path("/lab/pointer.py")["_Pointer"]


def query(path,peer,request):
    with connection(path,peer) as sock, sock.makefile("rb") as stream:
        sock.sendall(json.dumps(request).encode()+b"\n")
        line=stream.readline(16384)
        assert line.endswith(b"\n")
    return json.loads(line)["Ok"]


def current_niri(path,niri,owner):
    row=query(path,niri,"FocusedWindow")["FocusedWindow"]
    if not row or row.get("pid")!=owner.pid:
        return None
    assert row["app_id"]=="org.tandem.LabOwn" and row["is_focused"]
    layout=row["layout"]
    w,h=layout["window_size"]
    # Tiled windows can omit the screen position. Width and height come
    # from IPC. In that case derive the origin from the actual red light.
    x=y=None
    if layout["tile_pos_in_workspace_view"] is not None:
        x,y=layout["tile_pos_in_workspace_view"]
        dx,dy=layout["window_offset_in_tile"]
        x,y=round(x+dx),round(y+dy)
    return row["id"],row["workspace_id"],(x,y,w,h),row["is_floating"]


def origin(image):
    channels=image.split()
    masks=[band.point(lambda x:255 if abs(x-color)<=2 else 0)
           for band,color in zip(channels,(255,100,93))]
    mask=ImageChops.multiply(ImageChops.multiply(masks[0],masks[1]),masks[2])
    bounds=mask.getbbox()
    assert bounds and bounds[2]-bounds[0]<=14 and bounds[3]-bounds[1]<=14,bounds
    # Hover glyphs can obscure the center pixel. Require the whole red
    # contour, independent of the presence of that dark glyph.
    assert mask.histogram()[255]>=50
    return (bounds[0]+bounds[2])//2-28,(bounds[1]+bounds[3]+1)//2-27


def current_sway(ipc,env,owner):
    root=json.loads(sp.check_output(["swaymsg","-s",ipc,"-rt","get_tree"],env=env,timeout=4))
    def match(item):
        if item.get("pid")==owner.pid and item["focused"]:
            assert item["shell"]=="xdg_shell" and item["app_id"]=="org.tandem.LabOwn"
            r=item["rect"]
            return item["id"],0,(r["x"],r["y"],r["width"],r["height"]),item["type"]=="floating_con"
        for child in item["nodes"]+item["floating_nodes"]:
            result=match(child)
            if result:
                return result
    return match(root)


def controls(stack,label,env,display,parent,mouse,ipc,peer=None):
    qt=dict(env,WAYLAND_DISPLAY=display,QT_QPA_PLATFORM="wayland",QT_QUICK_BACKEND="software",
            QT_WAYLAND_SHELL_INTEGRATION="xdg-shell",WAYLAND_DEBUG="client",TANDEM_LAB_GLASS="1")
    if Path("/qt/lib").is_dir():
        qt.update(LD_LIBRARY_PATH="/qt/lib",QML2_IMPORT_PATH="/qt/qml",QT_PLUGIN_PATH="/qt/plugins")
    owner=launch(stack,label,[LAB/"client","own",LAB/"Controls.qml"],qt)
    pin=os.pidfd_open(owner.pid)
    stack.callback(os.close,pin)
    def snapshot():
        assert owner.poll() is None and not select.select([pin],[],[],0)[0]
        if peer:
            return current_niri(ipc,peer,owner)
        return current_sway(ipc,env,owner)
    wait(owner,lambda:"LAB frame" in owner.log.read_text())
    bound=wait(owner,snapshot)[:2]

    def state():
        row=snapshot()
        assert row and row[:2]==bound,"lost the approved window"
        rect,floating=row[2:]
        x,y,w,h=rect
        if x is None:
            x,y=origin(capture(parent,env))
            rect=(x,y,w,h)
        assert 0<=x<x+w<=1280 and 0<=y<y+h<=800 and w>=560 and h>=370,rect
        return rect,floating

    # Verify actual rendered controls and geometry independently of requests.
    def sample(step):
        time.sleep(.52)
        rect,floating=state()
        x,y,w,h=rect
        image=capture(parent,env)
        left,top=origin(image)
        assert abs(left-x)<=1 and abs(top-y)<=1,(step,rect,left,top)
        trace=owner.log.read_text()
        qt_state=re.findall(r"LAB visibility (\d+)",trace)[-1]
        maximized=peer is not None and step in ("set_maximized","native_max")
        assert qt_state==("4" if maximized else "2"),(step,qt_state)
        frames=re.findall(r"LAB frame (\d+)x(\d+)",trace)
        assert tuple(map(int,frames[-1]))==(w,h),(step,rect,frames[-1])
        print(label,step,rect,"floating" if floating else "tiled","visibility",qt_state,flush=True)
        return rect,floating

    def click(which):
        (x,y,w,h),_=state()
        before=len(owner.log.read_bytes())
        if which=="restore":
            mouse.click(x+w//2,y+h//2,delay=.12)
        else:
            mouse.click(x+(71 if which=="zoom" else 49),y+27,delay=.12)
        mouse.move(844,457)
        time.sleep(.3)
        trace=owner.log.read_bytes()[before:].decode(errors="replace")
        requests=re.findall(r"xdg_toplevel[#@]\d+\.((?:un)?set_(?:maximized|minimized|fullscreen))\(",trace)
        assert ("LAB "+which) in trace,("no Qt click",which,requests)
        print("  clicked",which,"xdg",requests,flush=True)
        return requests

    mouse.move(844,457)
    original=sample("initial")
    assert original[1]==(label!="niri-tile")
    assert "set_maximized" in click("zoom")
    enlarged=sample("set_maximized")
    normal=click("zoom" if peer else "restore")
    # Sway leaves the floating client in Windowed state. Qt may then
    # legitimately elide a redundant showNormal request.
    if peer:
        assert normal==["unset_maximized"]
    else:
        assert normal in ([],["unset_maximized"])
    restored=sample("normal_after_maximize")
    assert restored==original,(restored,original)
    if peer:
        assert enlarged==((0,0,1280,800),False) and enlarged[0][2]>original[0][2]
        # This is the only native action, restricted to the previously bound
        # live test child. Both toggles target its ID, never "current focus".
        for step,expected in (("native_max",enlarged),("native_restore",original)):
            state()
            reply=query(ipc,peer,{"Action":{"MaximizeWindowToEdges":{"id":bound[0]}}})
            assert reply=="Handled"
            assert sample(step)==expected
    else:
        assert enlarged==original
    assert "set_minimized" in click("minimize")
    minimized=sample("set_minimized")
    assert minimized==original
    restore_trace=click("restore")
    assert not restore_trace
    assert sample("normal_after_minimize")==original
    trace=owner.log.read_text()
    assert not re.search(r"\.(qml|js):\d+:",trace)
    print("PASS",label,"geometry, shared controls, no visible minimize",flush=True)


def main():
    os.umask(0o077)
    RUN.mkdir()
    Path("/tmp/home").mkdir()
    base=dict(PATH="/usr/bin:/bin",LANG="C.UTF-8",HOME="/tmp/home",
              XDG_RUNTIME_DIR=str(RUN),XDG_SESSION_TYPE="wayland",
              LIBGL_ALWAYS_SOFTWARE="1",TANDEM_PRIVATE_LAB="1")
    swayenv=dict(base,WLR_BACKENDS="headless",WLR_HEADLESS_OUTPUTS="1",WLR_RENDERER="pixman",
                 WLR_LIBINPUT_NO_DEVICES="1")
    if Path("/sway").is_dir():
        swayenv.update(PATH="/sway/bin:/usr/bin:/bin",LD_LIBRARY_PATH="/sway/lib/x86_64-linux-gnu",
                       XDG_DATA_DIRS="/sway/share:/usr/share")
    cfg=Path("/tmp/sway.conf")
    cfg.write_text('xwayland disable\noutput * mode 1280x800\nfocus_follows_mouse no\n'
                   'default_border none\nfor_window [app_id="^org[.]tandem[.]LabOwn$"] floating enable\n')
    with ExitStack() as stack:
        outer=launch(stack,"sway",["sway","-c",cfg],swayenv)
        parent=wait(outer,lambda:next((p.name for p in RUN.glob("wayland-*") if p.is_socket()),None))
        ipc=wait(outer,lambda:next(RUN.glob("sway-ipc.*.sock"),None))
        outputs=json.loads(sp.check_output(["swaymsg","-s",ipc,"-rt","get_outputs"],env=swayenv,timeout=4))
        assert len(outputs)==1 and outputs[0]["name"]=="HEADLESS-1"
        assert outputs[0]["rect"]==dict(x=0,y=0,width=1280,height=800)
        mouse=stack.enter_context(closing(Pointer(RUN/parent,1280,800)))
        if sys.argv[1]=="controls":
            with ExitStack() as test:
                controls(test,"sway",swayenv,parent,parent,mouse,ipc)
        nenv=dict(base,WAYLAND_DISPLAY=parent,WINIT_UNIX_BACKEND="wayland",RUST_LOG="warn")
        if Path("/niri-libs").is_dir():
            nenv["LD_LIBRARY_PATH"]="/niri-libs"
        version=sp.check_output([LAB/"niri","--version"],env=nenv,timeout=4,text=True)
        assert version.split()[:2]==["niri","26.04"]
        if sys.argv[1]!="controls":
            reorder=runpy.run_path("/lab/niri-reorder.py")["run"]
            reorder(helpers,mouse,base,nenv,dict(swayenv,WAYLAND_DISPLAY=parent),sys.argv[1])
            assert not Path("/tmp/.X11-unix").exists()
            return
        for floating in (True,False):
            conf=Path("/tmp/niri.kdl")
            conf.write_text('xwayland-satellite { off; }\nanimations { off; }\n'
                           'hotkey-overlay { skip-at-startup; }\n'
                           'layout { gaps 0; focus-ring { off; }; border { off; }; default-column-width { fixed 670; }; }\n'
                           'window-rule { match app-id="^org[.]tandem[.]LabOwn$"; open-floating '
                           +str(floating).lower()+'; }\n')
            sp.run([LAB/"niri","validate","-c",conf],env=nenv,timeout=5,check=True)
            with ExitStack() as test:
                peer=launch(test,"niri",[LAB/"niri","-c",conf],nenv)
                path=wait(peer,lambda:next(RUN.glob(f"niri.wayland-*.{peer.pid}.sock"),None))
                display=path.name.split(".")[1]
                assert display!=parent and (RUN/display).is_socket()
                controls(test,"niri-float" if floating else "niri-tile",base,display,parent,mouse,path,peer)
        assert not Path("/tmp/.X11-unix").exists()


if __name__=="__main__":
    main()
