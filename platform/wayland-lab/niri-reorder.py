"""Two pinned Qt children. Only xdg_toplevel.move can move either window."""
from contextlib import ExitStack
import json
import os
from pathlib import Path
import re
import runpy
import select
import socket
import subprocess as sp
import time

from PIL import ImageChops, ImageStat

LAB, RUN, OUT = Path("/lab"), Path("/tmp/run"), Path("/shots")
if (not __debug__ or Path.cwd()!=LAB or Path(__file__) != LAB/"niri-reorder.py"
        or Path("/run/user").exists() or os.geteuid()==0
        or any(k in os.environ for k in ("DISPLAY","WAYLAND_DISPLAY","NIRI_SOCKET","SWAYSOCK"))):
    raise SystemExit("Use check-niri-controls.sh --reorder")

Recorder = runpy.run_path("/lab/private_record.py")["Recorder"]
MOVE = re.compile(r"xdg_toplevel[#@]\d+\.move\(")
CONF = """
xwayland-satellite { off; }
hotkey-overlay { skip-at-startup; }
animations { slowdown 0.75; }
layout {
    background-color "BG"
    gaps 24
    focus-ring { off; }
    border { off; }
    default-column-width { proportion 0.5; }
}
blur { passes 3; offset 3; noise 0; saturation 1.0; }
window-rule {
    match app-id="^org[.]tandem[.]LabOwn$"
    open-floating false
    background-effect { xray false; }
    geometry-corner-radius 22
    clip-to-geometry true
    draw-border-with-background false
    shadow { on; softness 20; spread 1; offset x=0 y=6; color "#07162d38"; }
}
"""


def trial(stack, api, pointer, env, nenv, outer, theme, mode):
    blur = mode != "plain"
    wait, launch = api["wait"], api["launch"]
    cfg = Path("/tmp/niri.kdl")
    cfg.write_text(CONF.replace("BG", "#dce6f2" if theme=="light" else "#151d2b"))
    sp.run([LAB/"niri","validate","-c",cfg],env=nenv,timeout=5,check=True)
    niri = launch(stack, "niri", [LAB/"niri","-c",cfg], nenv)
    ipc = wait(niri,lambda: next(RUN.glob(f"niri.wayland-*.{niri.pid}.sock"),None))
    display = ipc.name.split(".")[1]
    assert display != outer["WAYLAND_DISPLAY"] and (RUN/display).is_socket()
    qt = dict(env, WAYLAND_DISPLAY=display, QT_QPA_PLATFORM="wayland",QT_QUICK_BACKEND="software",
              QT_WAYLAND_SHELL_INTEGRATION="xdg-shell",WAYLAND_DEBUG="client",TANDEM_LAB_GLASS="1",
              TANDEM_LAB_THEME=theme,TANDEM_LAB_TITLE_BLUR="1" if blur else "0")
    if Path("/qt/lib").is_dir():
        qt.update(LD_LIBRARY_PATH="/qt/lib",QML2_IMPORT_PATH="/qt/qml",QT_PLUGIN_PATH="/qt/plugins")
    children, pins, signals = [], [], []
    for slot in (1,2):
        focus,writer = socket.socketpair()
        stack.callback(focus.close)
        focus.settimeout(2)
        with writer:
            child = launch(stack, "photo"+str(slot),[LAB/"client","own",LAB/"NativeGlass.qml"],
                           dict(qt,TANDEM_LAB_SLOT=str(slot),TANDEM_LAB_FOCUS_FD=str(writer.fileno())),
                           (writer.fileno(),))
        children.append(child)
        pins.append(os.pidfd_open(child.pid))
        stack.callback(os.close,pins[-1])
        signals.append(focus)
        wait(child,lambda: "NATIVE glass" in child.log.read_text() and "LAB frame" in child.log.read_text())
        assert focus.recv(1)==b"A"
    assert signals[0].recv(1)==b"L"
    pointer.click(304,322)
    assert signals[0].recv(1)==b"A" and signals[1].recv(1)==b"L"
    time.sleep(.5)
    info = {"steps":{},"blur_requested":blur}
    ids = []
    def snapshot():
        with api["connection"](ipc,niri) as sock, sock.makefile("rb") as stream:
            sock.sendall(b'"Windows"\n')
            line=stream.readline(16384)
            assert line.endswith(b"\n")
        return json.loads(line)["Ok"]["Windows"]

    def windows(*,allow_other=False):
        rows=snapshot()
        assert len(rows)==2 and all(r["app_id"]=="org.tandem.LabOwn" for r in rows)
        assert not select.select(pins,[],[],0)[0] and all(c.poll() is None for c in children)
        by_pid={r["pid"]:r for r in rows}
        ordered=[by_pid[c.pid] for c in children]
        keys=[(r["id"],r["workspace_id"]) for r in ordered]
        assert keys[0][0]!=keys[1][0] and keys[0][1]==keys[1][1]
        if not ids:
            ids.extend(keys)
        assert keys==ids and all(not r["is_floating"] for r in ordered)
        active=[r["is_focused"] for r in ordered]
        if allow_other:
            assert sum(active)==1
            info["horizontal_focus"]=active.index(True)+1
        else:
            assert active==[True,False],active
        return [r["layout"] for r in ordered]

    def grant(*, wrong_sibling=False):
        assert not select.select(signals,[],[],0)[0]
        observer,expect,_ = api["watch"](stack,ipc,niri,env,ids[0],pins[0],signals[0],children[0],
                                        tiled_sibling=(children[1],max(w for w,_ in ids)+1
                                                       if wrong_sibling else ids[1][0]))
        if wrong_sibling:
            expect("unavailable")
            return
        expect("focused_tiled")
        observer.stdin.write(b"?")
        expect("focused_tiled")
        return expect

    def sample(name,columns):
        time.sleep(.5)
        layout=windows()
        cols=[r["pos_in_scrolling_layout"] for r in layout]
        assert cols==[[col,1] for col in columns],(name,cols,layout)
        assert all(r["window_size"]==[604,752] for r in layout),layout
        shot=api["capture"](outer["WAYLAND_DISPLAY"],env)
        # Each independently decoded photograph stays with its process.
        for proc,col in zip(children,columns):
            x=24+(col-1)*628
            region=shot.crop((x+34,110,x+565,695))
            stats=ImageStat.Stat(region.convert("L"))
            assert stats.stddev[0]>15
            assert (stats.mean[0]>130)==(proc is children[0]),stats.mean
            latest=re.findall(r"LAB frame (\d+x\d+) scale (\S+) bar (\d+)",proc.log.read_text())[-1]
            assert latest==("604x752","1.00","54"),latest
            assert "NATIVE glass 0 22 54" in proc.log.read_text()
            regions=re.findall(r"LAB title-blur ([0-9 ]+)",proc.log.read_text())
            assert (regions[-1:] == ["0 0 604 54"] if blur else not regions)
            assert not re.search(r"\.qml:\d+:",proc.log.read_text())
            assert shot.getpixel((x+1,25))!=shot.getpixel((x+55,34))
        shot.save(OUT/f"{theme}-{name}.jpg",quality=95,subsampling=0)
        info["steps"][name]=dict(seconds=round(time.monotonic()-started,3),columns=cols)
        print("PASS",theme,name,cols,flush=True)
        time.sleep(.55)

    def drag(x,finish,*,horizontal=False):
        # Qt's drag threshold is 5 px. Establish the native grab first.
        pointer.move(x,51)
        time.sleep(.12)
        start=children[0].log.stat().st_size
        pointer.press()
        time.sleep(.12)
        try:
            if horizontal:
                pointer.move(x+14,51)
                time.sleep(.18)
                for step in range(1,12):
                    pointer.move(x+14+step*11,51)
                    time.sleep(.05)
                time.sleep(.2)
            else:
                extract(x,finish)
        finally:
            pointer.release()
        time.sleep(.4)
        trace=children[0].log.read_bytes()[start:].decode(errors="replace")
        assert len(MOVE.findall(trace))==1,"expected one native drag"
        assert not MOVE.search(children[1].log.read_text())

    def extract(x,finish):
        # Cross niri's detach threshold vertically before moving sideways.
        pointer.move(x,63)
        time.sleep(.2)
        for step in range(1,24):
            pointer.move(x,63+step*15)
            time.sleep(.045)
        time.sleep(.6)
        # Hold a real grab stationary for comparison with the same translucent
        # frame without the background-effect region. Save the unscaled pixels.
        direction="out" if finish>x else "back"
        in_flight=api["capture"](outer["WAYLAND_DISPLAY"],env)
        info["steps"][direction]=dict(seconds=round(time.monotonic()-started,3))
        in_flight.save(OUT/f"{theme}-{direction}.png",compress_level=1)
        time.sleep(.35)
        for step in range(1,33):
            s=step/32
            pointer.move(round(x+(finish-x)*s*s*(3-2*s)),408)
            time.sleep(.042)
        time.sleep(.35)

    movie=Recorder(OUT/(theme+".mp4"),outer=outer) if mode=="record" else None
    if movie:
        movie.start()
    started=time.monotonic()
    try:
        sample("start",[1,2])
        grant(wrong_sibling=True)
        info["wrong_sibling_refused"]=True
        drag(326,326,horizontal=True)
        time.sleep(.45)
        control=windows(allow_other=True)
        assert [r["pos_in_scrolling_layout"] for r in control]==[[1,1],[2,1]]
        if info["horizontal_focus"]==2:
            assert signals[0].recv(1)==b"L" and signals[1].recv(1)==b"A"
            pointer.click(310,342)
            assert signals[0].recv(1)==b"A" and signals[1].recv(1)==b"L"
        sample("horizontal",[1,2])
        info["steps"]["horizontal"].update(move_requests=1)
        for name,src,dst,cols in (("swapped",326,1190,[2,1]),("restored",954,90,[1,2])):
            revoked=grant()
            drag(src,dst)
            revoked("unavailable")
            sample(name,cols)
            info["steps"][name].update(revoked=True, move_requests=1)
        # First click after the compositor's grab must reach the same menu.
        def menu_region():
            frame=api["capture"](outer["WAYLAND_DISPLAY"],env)
            return frame.crop((477,85,600,140)).convert("L")
        normal=menu_region()
        pointer.click(595,51)
        time.sleep(.65)
        opened=menu_region()
        delta=ImageStat.Stat(ImageChops.difference(opened,normal)).mean[0]
        assert delta>12,delta
        info["menu_delta"]=round(delta,2)
        time.sleep(.5)
        pointer.click(287,270)
        time.sleep(.4)
        closed=menu_region()
        drift=ImageStat.Stat(ImageChops.difference(closed,normal)).mean[0]
        assert drift<1,drift
        info["menu_restore_delta"]=round(drift,2)
        info["blur_region"]=[0,0,604,54] if blur else None
        windows()
        revoked=grant()
        pointer.click(950,350)
        revoked("unavailable")
        assert signals[0].recv(1)==b"L" and signals[1].recv(1)==b"A"
        time.sleep(.6)
        info.update(stable_children=True,stable_workspace=True,first_menu_click=True,
                    focus_revoked=True,modifiers=False)
    finally:
        if movie:
            movie.finish()
    # Closing the registered peer must revoke even when the owner retains focus.
    pointer.click(330,322)
    assert signals[0].recv(1)==b"A" and signals[1].recv(1)==b"L"
    time.sleep(.35)
    windows()
    revoked=grant()
    children[1].terminate()
    children[1].wait(timeout=3)
    revoked("unavailable")
    assert children[0].poll() is None
    def still_focused():
        rows=snapshot()
        if len(rows)!=1:
            return False
        owner=rows[0]
        assert owner["pid"]==children[0].pid and owner["app_id"]=="org.tandem.LabOwn"
        assert (owner["id"],owner["workspace_id"])==ids[0]
        return owner["is_focused"] and not owner["is_floating"]
    wait(niri,still_focused)
    info.update(peer_exit_revoked=True,remaining_focused=True)
    print("PASS",theme,"two native title drags, same owner and workspace, two revocations, menu, focus",flush=True)
    return info


def run(api,pointer,env,nenv,outer,mode):
    report=dict(compositor="niri 26.04",physical=False,input="left button",outputs=1)
    for theme in ("light","dark"):
        with ExitStack() as stack:
            report[theme]=trial(stack,api,pointer,env,nenv,outer,theme,mode)
    (OUT/"report.json").write_text(json.dumps(report,indent=2)+"\n")
