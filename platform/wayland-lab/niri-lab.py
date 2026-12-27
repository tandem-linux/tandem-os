"""Only for the private, networkless namespace created by check-niri.sh."""
from contextlib import ExitStack
import json
import os
from pathlib import Path
import select
import socket
import struct
import subprocess as sp
import sys
import time

LAB = Path("/lab")
QML = "/project/platform/wayland-lab/Native.qml"
RUN = Path("/tmp/run")


def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(2)
        except sp.TimeoutExpired:
            process.kill()
            process.wait()


def launch(stack, key, command, env, fds=()):
    log = Path("/tmp", key+".log")
    control = command[0] == LAB/"client" and env.get("TANDEM_LAB_DYNAMIC")=="1"
    with log.open("wb") as stream:
        proc = sp.Popen(command, stdin=sp.PIPE if control else sp.DEVNULL,
                        stdout=stream, stderr=sp.STDOUT, env=env, pass_fds=fds)
    if control:
        stack.callback(proc.stdin.close)
    stack.callback(stop, proc)
    proc.log = log
    return proc


def wait(proc, check):
    end = time.monotonic() + 10
    while proc.poll() is None and time.monotonic() < end:
        if value := check():
            return value
        time.sleep(.05)
    raise RuntimeError(f"{proc.log.stem} failed or timed out: {proc.log.read_text(errors='replace')[-600:]}")


def client(stack, socket_name, mode, env, focus=None):
    qt = dict(env, WAYLAND_DISPLAY=socket_name, QT_QPA_PLATFORM="wayland",
              QT_WAYLAND_SHELL_INTEGRATION="xdg-shell", QT_QUICK_BACKEND="software")
    if Path("/qt/lib").is_dir():
        qt.update(QT_PLUGIN_PATH="/qt/plugins", QML2_IMPORT_PATH="/qt/qml", LD_LIBRARY_PATH="/qt/lib")
    if focus:
        qt["TANDEM_LAB_FOCUS_FD"]=str(focus.fileno())
    qml = LAB/"Glass.qml" if env.get("TANDEM_LAB_GLASS") else QML
    proc = launch(stack, mode, [LAB/"client", mode, qml], qt, (focus.fileno(),) if focus else ())
    wait(proc, lambda: "LAB frame" in proc.log.read_text())
    if mode=="own":
        assert "LAB shared WindowBar" in proc.log.read_text()
    return proc


def connection(path, compositor):
    assert compositor.poll() is None and path.parent == RUN and path.is_socket()
    sock = socket.socket(socket.AF_UNIX)
    sock.settimeout(1)
    sock.connect(str(path))
    pid, uid, _ = struct.unpack("3i", sock.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12))
    assert pid==compositor.pid and uid==os.geteuid()
    return sock


def binding(path, compositor, owner):
    # Only the trusted launcher binds its own specific live child. Never
    # forward a title, arbitrary IPC reply or compositor path to the probe.
    with connection(path, compositor) as sock:
        sock.sendall(b'"FocusedWindow"\n')
        with sock.makefile("rb") as reader:
            line = reader.readline(16385)
    assert len(line)<=16384 and line.endswith(b"\n")
    row = json.loads(line)["Ok"]["FocusedWindow"]
    if not row or row.get("pid")!=owner.pid or not row.get("is_focused"):
        return None
    assert row["app_id"]=="org.tandem.LabOwn" and owner.poll() is None
    return int(row["id"]), int(row["workspace_id"])


def watch(stack, path, niri, env, grant, pidfd, focus, owner, peers=(), *, tiled_sibling=None):
    """No window data or target selection over stdin. A fresh process
    and fresh sockets are mandatory after every invalidation."""
    cancel, control=socket.socketpair()
    stack.callback(cancel.close)
    window,workspace=grant
    with connection(path,niri) as events, connection(path,niri) as query,control:
        fields=dict(NIRI_FD=query.fileno(),NIRI_EVENTS_FD=events.fileno(),OWN_PIDFD=pidfd,
                    OWN_SIGNAL_FD=focus.fileno(),LAB_CANCEL_FD=control.fileno())
        benv=dict(env,NIRI_PID=str(niri.pid),OWN_PID=str(owner.pid),
                  OWN_WINDOW=str(window),OWN_WORKSPACE=str(workspace),LAB_PID=str(os.getpid()))
        if tiled_sibling is not None:
            assert not peers
            child,wid=tiled_sibling
            pin=os.pidfd_open(child.pid)
            stack.callback(os.close,pin)
            fields["TILED_SIBLING_FD"]=pin
            benv.update(TILED_SIBLING_ID=str(wid), TILED_SIBLING_PID=str(child.pid))
        if peers:
            assert len(peers)==2
            for role,(child,wid) in zip(("DESK","SIBLING"),peers):
                pin=os.pidfd_open(child.pid)
                stack.callback(os.close,pin)
                fields[f"PAIR_{role}_FD"]=pin
                benv[f"PAIR_{role}_ID"]=str(wid)
                benv[f"PAIR_{role}_PID"]=str(child.pid)
        benv.update({k:str(v) for k,v in fields.items()})
        child=sp.Popen([LAB/"observer","--ignored","--nocapture"],env=benv,
            stdin=sp.PIPE,stdout=sp.PIPE,bufsize=0,pass_fds=tuple(fields.values()))
        stack.callback(child.stdout.close)
        stack.callback(child.stdin.close)
        stack.callback(stop,child)

    def expect(label,timeout=3):
        end=time.monotonic()+timeout
        while time.monotonic()<end:
            if not select.select([child.stdout],[],[],max(0,end-time.monotonic()))[0]:
                break
            line=child.stdout.readline(128)
            if not line:
                break
            if line.startswith(b"LAB_OBSERVATION="):
                assert line==b"LAB_OBSERVATION="+label.encode()+b"\n", (label,line[:64])
                if label=="unavailable":
                    assert child.wait(3)==0
                    assert b"LAB_OBSERVATION" not in child.stdout.read()
                return
        raise AssertionError(f"missing observation {label}")
    return child,expect,cancel


def lock_private(stack, display, env):
    # Only the nested compositor inside the disposable namespace. Never
    # supply credentials or try to unlock it. End the experiment locked.
    assert Path("/lab/check.py")==Path(__file__) and display.startswith("wayland-")
    assert (RUN/display).is_socket() and not Path("/run/user").exists()
    path=Path("/usr/bin/swaylock")
    local=dict(env,WAYLAND_DISPLAY=display)
    if Path("/sway").is_dir():
        local["LD_LIBRARY_PATH"]="/sway/lib/x86_64-linux-gnu"
        path=Path("/sway/bin/swaylock")
    rd,wr=os.pipe()
    try:
        lock=launch(stack,"lock",[path,"--ready-fd",str(wr),"--color","15191f"],local,(wr,))
        os.close(wr)
        wr=-1
        assert select.select([rd],[],[],5)[0] and os.read(rd,8) and lock.poll() is None, lock.log.read_text()[-300:]
        return lock
    finally:
        os.close(rd)
        if wr>=0:
            os.close(wr)


def capture(parent, env):
    from io import BytesIO
    from PIL import Image
    local=dict(env,WAYLAND_DISPLAY=parent)
    grim=Path("/usr/bin/grim")
    if Path("/sway").is_dir():
        local["LD_LIBRARY_PATH"]="/sway/lib/x86_64-linux-gnu"
        grim=Path("/sway/bin/grim")
    assert (RUN/parent).is_socket() and not Path("/run/user").exists()
    data=sp.check_output([grim,"-t","ppm","-"],env=local,timeout=6)
    image=Image.open(BytesIO(data))
    assert image.size==(1280,800)
    image.load()
    return image


def glass_frame(parent, env, theme, blur):
    time.sleep(.75)
    image=capture(parent,env)
    image.save("/shots/"+theme+("-on" if blur else "-off")+".jpg", quality=95, subsampling=0)
    return image.convert("L")


def glass_trial(parent, env):
    from PIL import ImageChops, ImageStat
    def energy(im, rect):
        left,top,right,bottom=rect
        delta=ImageChops.difference(im.crop(rect), im.crop((left+1,top,right+1,bottom)))
        return ImageStat.Stat(delta).mean[0]
    outputs={}
    for theme in ["light","dark"]:
        mode=dict(env,TANDEM_LAB_GLASS="1",TANDEM_LAB_THEME=theme)
        off,on=[trial(parent, mode, True, enabled) for enabled in [False,True]]
        sidebar=(226,467,400,586)
        outside=(107,460,151,611)
        before,after=energy(off,sidebar),energy(on,sidebar)
        drift=ImageStat.Stat(ImageChops.difference(off.crop(outside),on.crop(outside))).mean[0]
        outputs[theme]=dict(sidebar=sidebar,control=outside,off=before,on=after,
                            ratio=after/max(.001,before),control_delta=drift)
        print("Glass", theme, outputs[theme],flush=True)
    Path("/shots/results.json").write_text(json.dumps(outputs,indent=2)+"\n")
    for data in outputs.values():
        assert data["off"]>1 and data["ratio"]<.50 and data["control_delta"]<1, data


def trial(parent, env, floating, glass=None, motion=None):
    with ExitStack() as stack:
        conf=Path("/tmp/config.kdl")
        conf.write_text('xwayland-satellite { off; }\nanimations { off; }\n'
                        'hotkey-overlay { skip-at-startup; }\n'
                        'window-rule { match app-id="^org[.]tandem[.]LabOwn$"; open-floating '
                        + ('true' if floating else 'false') + '; }\n')
        if glass is not None:
            conf.write_text(conf.read_text()+"""
cursor { hide-after-inactive-ms 100; }
layout {
    gaps 0
    default-column-width { proportion 1.0; }
    focus-ring { off; }
    border { off; }
}
blur { passes 3; offset 3; noise 0; saturation 1.0; }
window-rule {
    match app-id="^org[.]tandem[.]LabOwn$"
    geometry-corner-radius 22
    clip-to-geometry true
    draw-border-with-background false
    shadow { on; softness 30; spread 4; offset x=0 y=12; color "#00000050"; }
    background-effect { blur BLUR; xray false; }
}
""".replace("BLUR",str(glass).lower()))
        nenv=dict(env, WAYLAND_DISPLAY=parent, RUST_LOG="warn", WINIT_UNIX_BACKEND="wayland")
        if Path("/niri-libs").is_dir():
            nenv["LD_LIBRARY_PATH"]="/niri-libs"
        sp.run([LAB/"niri","validate","-c",conf],env=nenv,timeout=5,check=True)
        niri=launch(stack,"niri",[LAB/"niri","-c",conf],nenv)
        path=wait(niri,lambda:next(RUN.glob(f"niri.wayland-*.{niri.pid}.sock"),None))
        display=path.name.split(".")[1]
        assert display!=parent and (RUN/display).is_socket()
        if glass is not None:
            scene=client(stack,display,"scene",env)
            wait(scene,lambda:"LAB focus 1" in scene.log.read_text())
            def foreground():
                owner=client(stack,display,"own",env)
                wait(owner,lambda:binding(path,niri,owner))
                return owner
            if motion:
                result=motion(scene, foreground, lambda:capture(parent,env))
                assert scene.poll() is None and niri.poll() is None
                return result
            foreground()
            assert scene.poll() is None
            return glass_frame(parent,env,env["TANDEM_LAB_THEME"],glass)
        focus,writer=socket.socketpair()
        stack.callback(focus.close)
        focus.settimeout(3)
        with writer:
            owner=client(stack,display,"own",env,writer)
        assert focus.recv(1)==b"A"
        window,workspace=wait(owner,lambda:binding(path,niri,owner))
        pidfd=os.pidfd_open(owner.pid)
        stack.callback(os.close,pidfd)

        def check(expected, *, wid=window, ws=workspace, host=niri.pid):
            with connection(path,niri) as sock:
                benv=dict(env, NIRI_FD=str(sock.fileno()), OWN_PIDFD=str(pidfd),
                          NIRI_PID=str(host), OWN_PID=str(owner.pid),
                          OWN_WINDOW=str(wid), OWN_WORKSPACE=str(ws))
                output=sp.check_output([LAB/"observer","--ignored","--nocapture"],
                        env=benv, pass_fds=(pidfd,sock.fileno()), timeout=4, text=True)
            labels=[s for s in output.splitlines() if s.startswith("LAB_OBSERVATION=")]
            assert labels==["LAB_OBSERVATION="+expected], (mode, expected,labels)
        mode="focused_floating" if floating else "focused_tiled"
        check(mode)
        check("unavailable",wid=window+1)
        check("unavailable",ws=workspace+1)
        check("unavailable",host=owner.pid)
        grant=(window,workspace)
        if sys.argv[2]=="2" and not floating:
            active,expect,cancel=watch(stack,path,niri,env,grant,pidfd,focus,owner)
            expect(mode)
            start=time.monotonic()
            expect("unavailable",timeout=35)
            elapsed=time.monotonic()-start
            assert 29<elapsed<35, elapsed
            check(mode)
            print("PASS idle lease expired without input in",round(elapsed,2),"seconds",flush=True)
        active,expect,cancel=watch(stack,path,niri,env,grant,pidfd,focus,owner)
        expect(mode)
        active.stdin.write(b"?")
        expect(mode)
        cancel.sendall(b"X")
        expect("unavailable")
        active,expect,cancel=watch(stack,path,niri,env,grant,pidfd,focus,owner)
        expect(mode)
        # No read request between focus loss and return. Even when the original
        # toplevel and workspace match again, the old grant must be gone.
        other=client(stack,display,"qt",env)
        wait(other,lambda:"LAB focus 1" in other.log.read_text())
        assert focus.recv(1,socket.MSG_PEEK)==b"L"
        check("unavailable")
        stop(other)
        assert wait(owner,lambda:binding(path,niri,owner))==(window,workspace)
        expect("unavailable")
        assert focus.recv(1)==b"L" and focus.recv(1)==b"A"
        check(mode)
        active,expect,cancel=watch(stack,path,niri,env,grant,pidfd,focus,owner)
        expect(mode)
        cancel.close()
        expect("unavailable")
        active,expect,cancel=watch(stack,path,niri,env,grant,pidfd,focus,owner)
        expect(mode)
        if sys.argv[2]=="1":
            lock=lock_private(stack,display,env)
            expect("unavailable")
            notified=bool(select.select([focus],[],[],.5)[0])
            if notified:
                assert focus.recv(1)==b"L"
            print("Qt reported loss on lock:",notified,flush=True)
            check("unavailable")
            assert lock.poll() is None,(lock.returncode,lock.log.read_text()[-340:],niri.log.read_text()[-220:])
            print("PASS private nested session lock", mode, "revoked without a new query",flush=True)
        else:
            stop(owner)
            expect("unavailable")
            check("unavailable")
        assert not Path("/tmp/.X11-unix").exists()
        print("PASS continuous",mode,"repeat read, revoke, focus round trip, authority loss",flush=True)
        print("PASS niri",mode,"wrong window/workspace/peer, focus transfer, fresh grant",flush=True)


def main():
    if not __debug__ or os.getuid()==0 or Path(__file__)!=LAB/"check.py" or Path.cwd()!=LAB:
        raise SystemExit("Use check-niri.sh")
    os.umask(0o077)
    RUN.mkdir(mode=0o700)
    Path("/tmp/home").mkdir()
    env=dict(PATH="/usr/bin:/bin",LANG="C.UTF-8",HOME="/tmp/home",
             XDG_RUNTIME_DIR=str(RUN),XDG_SESSION_TYPE="wayland",
             LIBGL_ALWAYS_SOFTWARE="1",TANDEM_PRIVATE_LAB="1")
    cfg=Path("/tmp/sway.conf")
    cfg.write_text("xwayland disable\noutput * mode 1280x800\nfocus_follows_mouse no\n")
    if sys.argv[2] in ("3","4"):
        cfg.write_text(cfg.read_text()+"default_border none\n")
    senv=dict(env,WLR_BACKENDS="headless",WLR_RENDERER="pixman",WLR_LIBINPUT_NO_DEVICES="1")
    sway=Path("/usr/bin/sway")
    if Path("/sway").is_dir():
        sway=Path("/sway/bin/sway")
        senv.update(LD_LIBRARY_PATH="/sway/lib/x86_64-linux-gnu",XDG_DATA_DIRS="/sway/share:/usr/share")
    with ExitStack() as stack:
        outer=launch(stack,"sway",[sway,"-c",cfg],senv)
        parent=wait(outer,lambda:next((p.name for p in RUN.glob("wayland-*") if p.is_socket()),None))
        if sys.argv[1]=="1":
            client(stack,parent,"own",env)
            print("PASS sandboxed headless Sway and own Qt WindowBar only")
            return
        if Path("/niri-libs").is_dir():
            env["LD_LIBRARY_PATH"]="/niri-libs"
        version=sp.check_output([LAB/"niri","--version"],env=env,timeout=4,text=True)
        assert version.split()[:2]==["niri","26.04"], "Requires niri 26.04"
        env.pop("LD_LIBRARY_PATH",None)
        print("PASS niri 26.04 version, private headless Wayland",flush=True)
        if sys.argv[2]=="3":
            return glass_trial(parent,env)
        if sys.argv[2]=="4":
            import runpy
            return runpy.run_path("/lab/motion.py")["experiment"](trial, parent, env)
        for floating in (False,True):
            trial(parent,env,floating)


if __name__=="__main__":
    main()
