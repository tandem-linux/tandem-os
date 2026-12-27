"""Account settings on lab-lock's disposable, offline SDDM guest only."""
import os
import re
import time


def exercise(vm, frame, save, click, chord, guest, session, locker, logout_pending,
             enter_fixture, rotate, unlock, login_again):
    state = vm.get("state")
    if not (vm.get("action") == "qa-lock-only" and os.environ.get("TANDEM_VM_LOGIN") == "sddm"
            and os.environ.get("TANDEM_VM_NETWORK") == "none"
            and os.environ.get("TANDEM_QA_DESKTOP") == "account"
            and re.fullmatch(r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}", str(state))
            and os.environ.get("TANDEM_VM_STATE_DIR") == str(state) and state.resolve() == state
            and (state/"path").read_text() == str(state/"run")+"\n"):
        raise RuntimeError("Expected a disposable login fixture")

    def until(condition, label, seconds=7):
        deadline = time.monotonic()+seconds
        while not condition():
            if time.monotonic() > deadline:
                raise RuntimeError("Missing "+label)
            time.sleep(.2)

    def idle_seconds():
        return guest(r"""
            pid=$(pgrep -xu tandem swayidle)
            tr '\0' '\n' <"/proc/$pid/cmdline" | awk '$0=="timeout"{getline;print;exit}'
        """)

    # Only check that the native tool is in the foreground and waiting
    # without echo. Never read its input or capture a password prompt mid-entry.
    def waiting():
        return guest(r"""
            python3 -IB - <<'PY'
import os,subprocess,termios
ids=subprocess.run(["pgrep","-U","tandem","-x","passwd"],capture_output=True).stdout.split()
if len(ids)==1:
    path="/proc/"+ids[0].decode()+"/fd/0"
    with open(path,"rb",buffering=0) as tty:
        if os.isatty(tty.fileno()) and not termios.tcgetattr(tty)[3]&termios.ECHO:
            print("ready")
PY
        """,optional=True) == "ready"

    def back():
        return not guest("pgrep -xu tandem foot || :",optional=True)

    original = session()
    guest(r"""
        pid=$(pgrep -xu tandem tandem-os)
        grep -zFxq 'TANDEM_SDDM_SESSION=1' "/proc/$pid/environ"
        test -x /opt/tandem/session/password.sh
        test ! -e /home/tandem/.config/tandem/idle-seconds
    """)
    assert idle_seconds() == "300"
    chord("ctrl","q")
    until(lambda: logout_pending(frame()), "logout confirmation")
    chord("ret")
    time.sleep(.65)
    assert logout_pending(save("account-01-confirm",frame())) and session()==original
    chord("esc")
    until(lambda: not logout_pending(frame()), "dismissed logout")
    assert session()==original
    print("PASS Ctrl+Q, Enter stays, Escape cancels and preserves session",flush=True)

    click(739,828)
    pixels = save("account-02-settings",frame())
    anchor = [(x,y) for y in range(135,210) for x in range(405,500)
              for r,g,b in [pixels[3*(1440*y+x):3*(1440*y+x)+3]]
              if r>195 and r-g>80 and r-b>80]
    assert len(anchor)>32,"Missing settings title bar"
    x,y = (round(sum(a)/len(a)) for a in zip(*anchor))
    print("Settings anchor",x,y,flush=True)
    click(x+515,y+233)
    save("account-03-login",frame())
    click(x+103,y+305)
    save("account-04-minute",frame())
    assert guest("cat /home/tandem/.config/tandem/idle-seconds") == "60"
    assert idle_seconds() == "300"
    print("PASS one-minute preference saved, current monitor unchanged",flush=True)
    def open_tool():
        click(x+493,y+140)
        until(waiting,"system password prompt")
    open_tool()
    def complete_guide(pixels):
        # For this 1440 x 900 fixture the terminal is centred. Verify both
        # the blue title and the separate muted Esc guide before any input.
        def ink(y, height, color):
            r,g,b=color
            return sum(1 for row in range(y,y+height) for x in range(408,801,2)
                       for a,c,d in [pixels[(1440*row+x)*3:(1440*row+x)*3+3]]
                       if abs(a-r)<60 and abs(c-g)<55 and abs(d-b)<50)
        return ink(249,45,(150,196,255))>26 and ink(338,40,(162,177,199))>55
    time.sleep(.35)
    assert complete_guide(save("account-05-native",frame())), "Incomplete password guide"
    chord("esc")
    until(back,"cancelled password tool",10)
    time.sleep(.8)
    unlock(original)
    print("PASS cancellation retains the original temporary fixture",flush=True)
    open_tool()
    enter_fixture()
    chord("ret")
    time.sleep(1)
    rotate()
    for _ in range(2):
        until(waiting,"masked new password prompt")
        enter_fixture()
        chord("ret")
        time.sleep(.6)
    until(back,"return to the desktop",12)
    time.sleep(.8)
    unlock(original)
    print("PASS password change and native unlock in the original session",flush=True)
    fresh = login_again()
    assert idle_seconds()=="60" and fresh!=original
    print("PASS confirmed logout, SDDM login with new fixture, 60-second idle monitor",flush=True)
    time.sleep(24)
    chord("shift")
    reset = time.monotonic()
    time.sleep(42)
    assert not locker() and fresh==session()
    until(locker,"automatic idle lock",30)
    print(f"Idle lock after {time.monotonic()-reset:.1f}s since last input",flush=True)
    unlock(fresh,automatic=True)
    print("PASS real idle timeout, input reset and unlock",flush=True)
