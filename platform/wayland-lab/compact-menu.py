"""Real small-output scrolling in the paired desktop. No action on power entries."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import os
from pathlib import Path
import runpy
import signal
import socket
import time
from unittest.mock import patch

from PIL import ImageChops, ImageStat

LAB, OUT = Path("/lab"), Path("/shots")
if (not __debug__ or os.geteuid() == 0 or Path.cwd() != LAB
        or Path(__file__) != LAB/"compact-menu.py" or Path("/run/user").exists()
        or os.getenv("COMPACT_MENU") != "1" or os.getenv("MENU_LAYER") != "1"
        or any(k in os.environ for k in ("DISPLAY","WAYLAND_DISPLAY","NIRI_SOCKET","SWAYSOCK"))):
    raise SystemExit("Use check-native-glass.sh --compact-menu")


@contextmanager
def paused_adapter(child):
    """Temporarily delay replies from one direct, disposable Rust child."""
    assert child.args[0]==LAB/"adapter" and child.poll() is None
    pin=os.pidfd_open(child.pid)
    try:
        assert child.poll() is None and Path("/proc",str(child.pid),"exe").samefile(LAB/"adapter")
        signal.pidfd_send_signal(pin,signal.SIGSTOP)
        try:
            end=time.monotonic()+1
            while not (event:=os.waitid(os.P_PIDFD,pin,os.WSTOPPED|os.WNOHANG)):
                assert time.monotonic()<end, "adapter did not stop"
                time.sleep(.005)
            assert event.si_pid==child.pid and event.si_code==os.CLD_STOPPED
            yield
        finally:
            signal.pidfd_send_signal(pin,signal.SIGCONT)
    finally:
        os.close(pin)


def exercise(stack, outer, parent, pointer, theme, frame, desk, traffic, check_menu,
             layers, expect, wait, row, views, adapters):
    assert outer["WLR_BACKENDS"] == "headless" and outer["WLR_HEADLESS_OUTPUTS"] == "1"
    assert outer["WLR_LIBINPUT_NO_DEVICES"] == "1" and outer["TANDEM_PRIVATE_LAB"] == "1"
    assert outer["XDG_RUNTIME_DIR"] == "/tmp/run" and Path("/tmp/run",parent).is_socket()
    with patch.dict(os.environ, outer):
        key = runpy.run_path("/lab/pointer.py")["private_key_events"](stack,pointer)
    movie = None
    if os.getenv("RECORD"):
        recorder = runpy.run_path("/lab/private_record.py")["Recorder"]
        capture_env = dict(outer, WAYLAND_DISPLAY=parent)
        if Path("/sway").is_dir():
            capture_env["PATH"] = "/sway/bin:/usr/bin:/bin"
        movie = recorder(OUT/(theme+".mp4"), outer=capture_env)
        movie.start()
    start = time.monotonic()
    idle = traffic()
    results = {"moments":{}}
    def shot(tag):
        time.sleep(.36)
        image = frame()
        assert image.size == (1024,540)
        results["moments"][tag] = round(time.monotonic()-start,3)
        image.save(OUT/f"{theme}-{tag}.jpg",quality=96,subsampling=0)
        print(theme,tag,results["moments"][tag],flush=True)
        time.sleep(.45 if movie else .06)
        return image
    def verify():
        current = traffic()
        if current != idle:
            # Only report fixed state tags. Never copy titles or file paths.
            events = {n:[line.split()[-1] for line in view.log.read_text().splitlines()
                         if "PREVIEW state " in line or "PREVIEW image " in line]
                      for n,view in views.items()}
            raise AssertionError(("unexpected preview change",idle,current,events))
        check_menu()
    def highlight(image, cy):
        # Find painted blue selection, away from the overlay's shadow.
        count=sum(abs(r-66)+abs(g-118)+abs(b-174)<14
                  for r,g,b in image.crop((28,cy-9,223,cy+9)).getdata())
        assert count>1750, (cy,count)
        return count
    def distance(a,b):
        box = (26,75,156,450)
        return ImageStat.Stat(ImageChops.difference(a.crop(box),b.crop(box)).convert("L")).mean[0]
    def open_menu():
        assert not layers()
        pointer.click(55,17)
        wait(desk,layers)
        time.sleep(.36)
        verify()
    def close_menu():
        key(keycode=1)
        wait(desk,lambda:not layers())
        assert traffic()==idle and row(desk)["is_focused"]
    def wheel(sign):
        for _ in range(5):
            pointer.scroll_vertical(sign*15)
            time.sleep(.09)
        time.sleep(.28)
        verify()
    try:
        shot("windows")
        open_menu()
        expect("unavailable")
        top = shot("open")
        areas = [list(map(int,line.split()[-5:])) for line in desk.log.read_text().splitlines()
                 if line.startswith("LAB menu-blur ")]
        assert areas==[[12,37,234,496,17]],areas
        results["menu_blur_region"]=areas[0]
        # Hold an ordinary, enabled row and scroll down and back while pressed.
        # Releasing over that same row must not activate it.
        pointer.move(98,135)
        time.sleep(.32)
        pointer.press()
        try:
            wheel(1)
            bottom=shot("wheel")
            wheel(-1)
        finally:
            pointer.release()
        time.sleep(.28)
        verify()
        pointer.move(55,17)
        back=shot("back")
        delta=distance(top,bottom)
        drift=distance(top,back)
        print("wheel delta and drift",delta,drift,flush=True)
        assert delta>4 and drift<1,(delta,drift)
        results.update(wheel_delta=round(delta,3),return_delta=round(drift,3),
                       held_scroll_cancelled=True,focus_revoked=True)
        # From no selection Up goes to the very last enabled action. It is
        # deliberately never activated. Check keyboard scrolling in both directions.
        key(keycode=103)
        verify()
        up=shot("up")
        results["last_highlight"]=highlight(up,509)
        key(keycode=108)
        verify()
        down=shot("down")
        results["first_highlight"]=highlight(down,61)
        key(keycode=107)
        verify()
        results["end_highlight"]=highlight(frame(),509)
        key(keycode=102)
        verify()
        results["home_highlight"]=highlight(frame(),61)
        key(keycode=107)
        verify()
        # At maximum scroll only the bottom part of Settings is visible.
        # That partial row cannot be activated, even with a fresh click.
        pointer.click(85,50)
        time.sleep(.35)
        verify()
        results["clipped_row_ignored"]=True
        close_menu()
        open_menu()
        reset=shot("reset")
        results["reopen_delta"]=round(distance(top,reset),3)
        assert results["reopen_delta"]<1
        # A click on the exposed preview must cancel the menu, never hit a row.
        pointer.click(721,249)
        wait(desk,lambda:not layers() and row(views[1])["is_focused"])
        assert traffic()==idle
        shot("dismissed")
        results.update(escape=True,focus_loss_cancelled=True,unchanged_traffic=True,
                       keyboard_interactivity="None",layer="Top")
        print("PASS",theme,"wheel, held release, Up, Down, End, Home, Escape, reopen, focus loss",flush=True)
    finally:
        if movie:
            movie.finish()

    # Stop recording before injecting faults. Verify that Settings does not
    # replace the active desktop in its menu bar, even on an older build
    # without the request/commit diagnostics.
    pointer.click(18,393)
    wait(desk,lambda:row(desk)["is_focused"])
    time.sleep(.36)
    bar=(147,2,355,30)
    baseline=frame().crop(bar)
    source="mouse" if theme=="light" else "return"
    def counters():
        lines=desk.log.read_text().splitlines()
        return tuple(lines.count("LAB menu-"+event) for event in ("request","commit"))
    def reject(disconnect):
        label="disconnect" if disconnect else "timeout"
        open_menu()
        pointer.move(96,96)
        time.sleep(.32)
        highlight(frame(),97)
        verify()
        requests,commits=counters()
        pending=False
        held=source=="mouse"
        if held:
            pointer.press()
            time.sleep(.09)
        try:
            # The keyboard helper has a post-key delay. Observe the menu
            # concurrently rather than waiting through the focus deadline.
            with ThreadPoolExecutor(max_workers=1) as keys:
                with paused_adapter(adapters[1]):
                    if disconnect:
                        adapters[1].probe.shutdown(socket.SHUT_RDWR)
                    start_input=time.monotonic()
                    if held:
                        pointer.release()
                        held=False
                    else:
                        pending=keys.submit(key,keycode=28)
                    time.sleep(.12)
                    # No adapter reply is possible. The old build would
                    # already have dismissed the menu and entered Settings.
                    wait(desk,lambda:counters()[0]>requests or not layers())
                    during=counters()
                    mapped=bool(layers())
                    blocked_ms=round((time.monotonic()-start_input)*1000)
                    print("CHECK",theme,source,label,blocked_ms,"ms mapped",mapped,
                          "requests/commits",during,flush=True)
                    assert mapped,"menu action dismissed before a fresh focus reply"
                    assert during==(requests+1,commits),during
                    verify()
                    if not disconnect:
                        # Resume only after the deadline. The adapter's late
                        # positive reply must not commit this or a new menu.
                        wait(desk,lambda:not layers())
                wait(desk,lambda:not layers())
                elapsed=round((time.monotonic()-start_input)*1000)
                if pending:
                    pending.result()
        finally:
            if held:
                pointer.release()
        time.sleep(.45)
        assert counters()==(requests+1,commits)
        assert not layers() and row(desk)["is_focused"] and traffic()==idle
        diff=ImageChops.difference(baseline,frame().crop(bar)).convert("L")
        drift=round(ImageStat.Stat(diff).mean[0],3)
        assert drift<1,("desktop menu bar changed",drift)
        results[label]=dict(input=source,blocked_ms=blocked_ms,dismissed_ms=elapsed,
                            requests=1,commits=0,menu_bar_delta=drift)
        print("PASS",theme,source,label,results[label],flush=True)
    reject(False)
    reject(True)
    assert all(v.poll() is None for v in (*adapters.values(),*views.values()))
    attempts=desk.log.read_text().count("LAB menu-blur ")
    pointer.click(55,17)
    wait(desk,lambda:desk.log.read_text().count("LAB menu-blur ")>attempts)
    time.sleep(.55)
    assert desk.log.read_text().count("LAB menu-blur ")==attempts+1
    assert not layers() and traffic()==idle, "failed probe was reused or fell back"
    for slot,x in ((1,628),(2,694)):
        if slot==2:
            pointer.click(18,393)
            wait(desk,lambda:row(desk)["is_focused"])
        before=traffic()
        pointer.click(x,491,delay=.14)
        # niri publishes focus before the Qt process consumes the acknowledgement.
        wait(adapters[slot],lambda:traffic()[slot][0]>before[slot][0])
        wait(adapters[slot],lambda:row(views[slot])["is_focused"])
        assert traffic()[slot][0]==before[slot][0]+1,(slot,before,traffic())
        assert traffic()[3-slot]==before[3-slot]
        assert all(v.poll() is None for v in (*adapters.values(),*views.values()))
    results.update(probe_loss_dismissed=True,probe_reuse_denied=True,reopen_observed=True,
                   dock_after_disconnect=[1,2],invalid_menu_fds_refused=True)
    print("PASS",theme,"lost probe rejected immediate input, no fallback, both Dock buttons still focused their windows",flush=True)
    return results
