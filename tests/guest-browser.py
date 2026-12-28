"""Firefox ESR in lab-lock's disposable SDDM guest. No host browser or network.

TANDEM_QA_DESKTOP=browser tests search and blank startup. Add
TANDEM_QA_BROWSER_RSS=1 to start Firefox by clicking a synthetic feed article instead.
TANDEM_QA_WORKSPACES=1 also locks the browser and switches to the desktop and back.
With the new session bindings it also tests Ctrl+Alt+F, Home and End.
TANDEM_QA_BROWSER_MEDIA=1 checks the guest's real MPRIS controls on test PCM sent to a null sink.
"""

import json
import os
from pathlib import Path
import re
import runpy
import secrets
import time


def require_fixture(vm):
    state = vm.get("state")
    if not (vm.get("action") == "qa-lock-only" and os.environ.get("TANDEM_VM_LOGIN") == "sddm"
            and os.environ.get("TANDEM_VM_NETWORK") == "none"
            and os.environ.get("TANDEM_QA_DESKTOP") == "browser"
            and re.fullmatch(r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}", str(state))
            and os.environ.get("TANDEM_VM_STATE_DIR") == str(state) and state.resolve() == state
            and state.stat().st_uid == os.geteuid() and state.stat().st_mode & 0o777 == 0o700
            and (state/"path").read_text() == str(state/"run")+"\n"):
        raise RuntimeError("Expected lab-lock's disposable offline SDDM fixture")
    pid = (state/"qemu.pid").read_text().strip()
    if not re.fullmatch(r"[1-9][0-9]*", pid):
        raise RuntimeError("Missing test QEMU")
    proc = Path("/proc")/pid
    if proc.stat().st_uid != os.geteuid() or (proc/"exe").resolve().name != "qemu-system-x86_64":
        raise RuntimeError("Unexpected test process")
    args = (proc/"cmdline").read_bytes().decode().split("\0")
    if (args.count("-nic") != 1 or args[args.index("-nic")+1] != "none"
            or any(a in ("-net", "-netdev", "-bt") or a.startswith(("vfio-", "usb-host")) for a in args)
            or f"unix:{state}/qmp.sock,server=on,wait=off" not in args
            or not any(a.startswith(f"file={state}/run/session.qcow2,") for a in args)):
        raise RuntimeError("Expected only the disposable -nic none guest")


# Only the verified guest user's Sway tree. Never return titles or argv.
PROBE = r"""
import json,os,re,socket,subprocess as sp,sys
from pathlib import Path
home=Path("/home/tandem")
firefox="/usr/lib/firefox-esr/firefox-esr"
if (not os.geteuid() or Path.home()!=home or home.stat().st_uid!=os.geteuid()
        or socket.gethostname()!="tandem-vm" or not Path("/etc/tandem-vm-login.conf").is_file()
        or os.listdir("/sys/class/net")!=["lo"] or not Path(os.environ["SWAYSOCK"]).is_socket()
        or os.environ.get("XDG_SESSION_TYPE")!="wayland"
        or sp.call(["systemctl","is-active","--quiet","sddm.service"],timeout=2)):
    raise SystemExit("Not the isolated login fixture")
ip="/usr/sbin/ip" if os.access("/usr/sbin/ip",os.X_OK) else "/usr/bin/ip"
for family,field in (("-4","ipv4/ip_forward"),("-6","ipv6/conf/all/forwarding")):
    if (Path("/proc/sys/net",field).read_text().strip()!="0" or
            sp.check_output([ip,family,"route","show","default"],timeout=2).strip()):
        raise SystemExit("Unexpected routing")
if (os.path.realpath("/usr/bin/firefox-esr")!=firefox or not os.access(firefox,os.X_OK)
        or not os.access("/usr/bin/wl-copy",os.X_OK) or not os.access("/usr/bin/wl-paste",os.X_OK)):
    raise SystemExit("Firefox ESR path or guest clipboard tool unavailable")

target=sys.argv[1]
if target!="about:blank" and not re.fullmatch(r"http://127\.0\.0\.1:[1-9][0-9]{3,4}/maple",target):
    raise SystemExit("Unexpected target")
result={}
def visit(node,ws=None):
    if node.get("type")=="workspace":
        ws=node
    pid=node.get("pid")
    if pid and ws and node["type"] in ("con","floating_con"):
        proc=Path("/proc")/str(pid)
        exe=os.path.realpath(proc/"exe")
        kind={"/opt/tandem/tandem-os":"desk",firefox:"browser"}.get(exe)
        if not kind or kind in result or proc.stat().st_uid!=os.geteuid():
            raise SystemExit("Unexpected or duplicate application surface")
        result[kind]=dict(pid=pid,con=node["id"],workspace=ws["id"],dedicated=ws["name"]=="tandem-browser",
                          focused=bool(node.get("visible") and node.get("focused")),full=node["fullscreen_mode"])
        if kind=="browser":
            args=(proc/"cmdline").read_bytes().split(b"\0")
            if target=="about:blank":
                if b"about:blank" not in args:
                    raise SystemExit("Unconfirmed blank startup target")
            elif (args.count(b"--new-window")!=1 or args[args.index(b"--new-window")+1:]!=[target.encode("ascii"),b""]):
                raise SystemExit("Unconfirmed article startup target")
            title=(node.get("name") or "").strip()
            brand=r"(?:Mozilla )?Firefox(?: ESR)?"
            blank=r"(?:about:blank|空白页|空白页面|新标签页|新建标签页|New Tab)"
            if re.fullmatch(blank+r"(?:\s*[—–-]\s*"+brand+r")?|"+brand,title,re.I):
                result["page"]="blank"
            elif re.fullmatch(r"TANDEM MAPLE(?:\s*[—–-]\s*"+brand+r")?",title):
                result["page"]="maple"
            else:
                result["page"]="pending"
    for child in node.get("nodes",[])+node.get("floating_nodes",[]):
        visit(child,ws)
visit(json.loads(sp.check_output(["/usr/bin/swaymsg","-r","-t","get_tree"],timeout=3)))
print(json.dumps(result))
"""

# A transient guest user unit supplies one immutable document. No directory
# serving, request logging, redirects, scripts or external subresources.
SERVER = r'''
import os,socketserver,sys
from http.server import BaseHTTPRequestHandler
from pathlib import Path
if not os.geteuid() or os.listdir("/sys/class/net")!=["lo"]:
    raise SystemExit(1)
rss=sys.argv[1]=="rss"
media=sys.argv[1]=="media"
feed=(b'<?xml version="1.0"?><rss version="2.0"><channel><title>LOCAL</title>'
      b'<item><title>MAPLE</title><link>/maple</link></item></channel></rss>')
body=b"""<!doctype html><html><head><meta charset=utf-8><title>TANDEM MAPLE</title>
<style>body{background:#103449;color:#ebf9ff;margin:0;font:22px sans-serif;display:grid;
place-items:center;height:100vh;text-align:center}strong{color:#75e3c2;font-size:68px;
letter-spacing:.04em}p{letter-spacing:.12em}</style></head>
<body><main><strong>TANDEM MAPLE</strong><p>FIREFOX ESR &middot; LOCAL TEST</p></main></body></html>"""
if media:
    # A single embedded PCM file. No network audio or JavaScript. There is
    # no host audio device in this test, only the guest PipeWire dummy sink.
    import base64, io, wave
    buf=io.BytesIO()
    with wave.open(buf,"wb") as wav:
        wav.setparams((1,1,8000,0,"NONE","not compressed"))
        # Firefox may ignore completely silent streams for media controls.
        import random
        rng=random.Random(42)
        wav.writeframes(bytes(rng.randrange(126,131) for _ in range(8000))*90)
    body=body.replace(b"</main>",b'<audio controls loop preload="auto" src="data:audio/wav;base64,'+
                      base64.b64encode(buf.getvalue())+b'"></audio></main>')
class Page(BaseHTTPRequestHandler):
    timeout=2
    def log_message(self,*args):
        pass
    def send_error(self,*args,**kwargs):
        self.close_connection=True
    def do_GET(self):
        if (self.client_address[0]!="127.0.0.1" or self.path!=self.server.expected
                or self.headers.get("Host")!="127.0.0.1:"+str(self.server.server_address[1])):
            return
        first=self.path=="/feed.xml"
        data=feed if first else body
        mime="application/rss+xml" if first else "text/html"
        self.send_response_only(200)
        self.send_header("Content-Type",mime+"; charset=utf-8")
        self.send_header("Cache-Control","no-store")
        self.send_header("Content-Security-Policy","default-src 'none'; style-src 'unsafe-inline'"+
                         ("; media-src data:" if media else ""))
        self.send_header("Content-Length",str(len(data)))
        self.send_header("Connection","close")
        self.end_headers()
        self.wfile.write(data)
        self.server.expected="/maple" if first else ""
        if first:
            Path(os.environ["RUNTIME_DIRECTORY"],"fetched").touch()

with socketserver.TCPServer(("127.0.0.1",0),Page) as server:
    server.expected="/feed.xml" if rss else "/"
    Path(os.environ["RUNTIME_DIRECTORY"],"port").write_text(str(server.server_address[1]))
    while server.expected:
        server.handle_request()
'''


def exercise(vm, frame, save, click, chord, lock_external=None):
    require_fixture(vm)
    run, capture, verify_text, _, _ = runpy.run_path("tests/guest-review.py")["desktop_checks"](
        vm, frame, save, click, chord, "browser")

    rss = os.environ.get("TANDEM_QA_BROWSER_RSS")=="1"
    media = os.environ.get("TANDEM_QA_BROWSER_MEDIA")=="1"
    if media and (rss or os.environ.get("TANDEM_VM_AUDIO")!="none"):
        raise RuntimeError("Media check requires a dedicated guest without host audio")
    target = "about:blank"

    def inspect():
        rc, out, _ = vm["execute"](["/usr/bin/python3","-IBc",PROBE,target])
        if rc:
            raise RuntimeError("Unverified Firefox ESR installation, isolation or Sway identity")
        return json.loads(out)

    def wait(read, accepts, label, seconds=20):
        deadline = time.monotonic()+seconds
        while time.monotonic()<deadline:
            value = read()
            if accepts(value):
                return value
            time.sleep(.2)
        raise RuntimeError("Missing "+label)

    original = inspect()
    desk = original.get("desk")
    if (not desk or not desk["full"] or not desk["focused"] or desk["dedicated"]
            or "browser" in original or len(frame()) != 1440*900*3):
        raise RuntimeError("Expected the clean fullscreen 1440x900 desktop")

    def check(expected):
        if inspect() != expected:
            raise RuntimeError("Guest surface, title or focus changed before input")

    def opened(snapshot):
        window = snapshot.get("browser")
        return (snapshot.get("desk")==dict(desk,focused=False) and window and window["focused"]
                and window["dedicated"] and window["workspace"]!=desk["workspace"]
                and snapshot.get("page")==("maple" if rss else "blank"))

    def rendered(pixels):
        # The local page's solid background away from text and browser chrome.
        points = [3*(1440*y+x) for x in (155,300,1090,1240) for y in (270,365,640,765)]
        return sum(all(abs(a-b)<18 for a,b in zip(pixels[i:i+3],(16,52,73))) for i in points)>=14

    def paste(expected, text):
        check(expected)
        run(r"""
            set -o pipefail
            printf %s "$1" | /usr/bin/wl-copy >/dev/null 2>&1
            /usr/bin/wl-paste --no-newline | cmp -s - <(printf %s "$1")
        """,text)
        check(expected)
        chord("ctrl","v")
        time.sleep(.35)
        check(expected)

    def rss_button():
        # The sheet is centered again when the list gains a row. Locate the
        # primary Subscribe/Refresh button each time, before targeting a peer.
        return int(run(r"""
            python3 -IB - <<'PY'
import re,subprocess
raw=subprocess.check_output(["grim","-t","ppm","-"],timeout=4)
pixels=raw[re.match(rb"P6\s+1440\s+900\s+255\s",raw).end():]
hits=[]
for y in range(440,545):
    line=pixels[(1440*y+533)*3:(1440*y+588)*3]
    if any(line.count(bytes.fromhex(c))>=27 for c in ("436a97","4c7db6")):
        hits.append(y)
assert hits and 30<=max(hits)-min(hits)<=36, "Missing RSS action"
print((min(hits)+max(hits))//2)
PY
        """))

    def pin_card():
        # 1440x900, fresh login fixture, no preexisting subscription or layout.
        run(r"""
            test -x /usr/bin/curl
            pid=$(pgrep -xu tandem tandem-os)
            ! grep -zFxq -- '--offline' "/proc/$pid/cmdline" || exit 1
            python3 -IB - <<'PY'
import json,re
from pathlib import Path
path=Path.home()/".config/tandem/desktop.ini"
values=[s.partition("=")[2] for s in path.read_text().splitlines() if s.startswith("widgets=")] if path.exists() else []
if values:
    raw,=values
    if raw.startswith('"'):
        raw=json.loads(re.sub(r"(?<!\\)\\x([0-9a-fA-F]{1,4})",lambda m:r"\u"+m[1].zfill(4),raw))
    state=json.loads(raw)
    assert not any(state.get(k) for k in ("feed","positions","stacks","showDesktopCards"))
    assert state.get("shown",["weather","calendar","clock"])==["weather","calendar","clock"]
PY
        """)
        for x,y in ((1327,19),(1366,101),(1219,386)):  # Control Center / More / Widgets
            check(original)
            click(x,y)
            time.sleep(.55)
        capture("media-01-catalogue" if media else "rss-01-catalogue")
        if media:
            verify_text("467,348 150x40","正在播放","chi_sim",7)
            check(original)
            click(690,367)
            time.sleep(.5)
            chord("esc")
            capture("media-02-pinned")
            check(original)
            return
        # Row 8, right column of the two-column editor. A fresh news card
        # occupies the third row below weather and calendar/clock.
        verify_text("727,540 147x40","新闻订阅","chi_sim",7)
        check(original)
        click(946,560)
        time.sleep(.5)
        chord("esc")
        capture("rss-02-pinned")
        check(original)
        click(164,462)
        capture("rss-03-subscribe")
        return rss_button()

    if rss:
        subscribe_y=pin_card()
    else:
        if media:
            pin_card()
        chord("ctrl","k")
        time.sleep(.55)
        for letter in "firefox":
            check(original)
            chord(letter)
            time.sleep(.08)
        capture("01-search")
        try:
            verify_text("492,244 204x43","Firefox",psm=7)
        except RuntimeError:
            verify_text("492,251 61x28","Firefox",psm=7)
        check(original)
        chord("ret")
        blank = wait(inspect, opened, "focused Firefox ESR about:blank in tandem-browser",35)
        time.sleep(1)
        check(blank)
        save("browser-02-blank",frame())
        print("PASS verified Firefox ESR on tandem-browser, blank target, original desktop retained",flush=True)

    unit = "tandem-qa-browser-"+secrets.token_hex(8)
    run(r"""
        systemd-run --user --quiet --collect --unit="$1" --service-type=exec \
            -p "RuntimeDirectory=$1" -p RuntimeDirectoryMode=0700 -p "RuntimeMaxSec=$4" \
            /usr/bin/python3 -IBc "$2" "$3"
    """,unit,SERVER,"rss" if rss else "media" if media else "blank","75" if rss else "45")
    try:
        port = run(r"""
            path="$XDG_RUNTIME_DIR/$1/port"
            for _ in {1..40}; do
                if test -s "$path"; then cat "$path"; exit 0; fi
                sleep .1
            done
            exit 1
        """,unit)
        if not re.fullmatch("[1-9][0-9]{3,4}",port) or not 1024<=int(port)<=65535:
            raise RuntimeError("Missing guest loopback port")
        url = "http://127.0.0.1:"+port+"/"
        if rss:
            target=url+"maple"
            check(original)
            click(676,subscribe_y-47)
            paste(original,url+"feed.xml")
            if rss_button()!=subscribe_y:
                raise RuntimeError("Subscription sheet moved before approval")
            click(559,subscribe_y)
            run(r"""
                for _ in {1..70}; do
                    test ! -f "$XDG_RUNTIME_DIR/$1/fetched" || exit 0
                    sleep .1
                done
                exit 1
            """,unit)
            capture("rss-04-article",1)
            refresh_y=rss_button()
            if not 18<=subscribe_y-refresh_y<=26:
                raise RuntimeError("Expected one new RSS article")
            article_y=refresh_y+75
            verify_text(f"536,{article_y-15} 135x30","MAPLE",psm=7)
            check(original)
            click(571,article_y)
            loaded=wait(inspect,opened,"focused Firefox ESR with the exact RSS target and MAPLE title",35)
        else:
            check(blank)
            chord("ctrl","l")
            time.sleep(.25)
            paste(blank,url)
            chord("ret")
            loaded = dict(blank,page="maple")
            wait(inspect,lambda snapshot:snapshot==loaded,"TANDEM MAPLE title on the original browser window")
        save("browser-03-maple",wait(frame,rendered,"rendered guest loopback page"))
        check(loaded)
        if rss:
            print("PASS RSS MAPLE click opened the resolved loopback article in dedicated Firefox ESR",flush=True)
        else:
            print("PASS TANDEM MAPLE loaded in the same focused Firefox window from loopback",flush=True)
        if media:
            runpy.run_path("tests/guest-media.py")["check_media"](
                run, capture, click, chord, verify_text, inspect, wait, check, loaded, desk)
        if os.environ.get("TANDEM_QA_WORKSPACES")=="1":
            if lock_external is None:
                raise RuntimeError("Expected native workspace lock check")
            lock_external()
            wait(inspect,lambda s:s==loaded,"unchanged Firefox after unlock")
            wait(frame,rendered,"same local article after unlock")
            chord("ctrl","alt","pgup")
            hidden=dict(loaded,desk=desk,browser=dict(loaded["browser"],focused=False))
            wait(inspect,lambda s:s==hidden,"original desktop with Firefox still open")
            save("browser-switch",wait(frame,lambda p:not rendered(p),"visible desktop"))
            check(hidden)
            chord("ctrl","alt","pgdn")
            wait(inspect,lambda s:s==loaded,"same browser after returning")
            save("browser-restored",wait(frame,rendered,"same rendered article"))
            check(loaded)
            print("PASS locked Firefox, unlocked, switched to the desktop and back to the same article",flush=True)
            runpy.run_path("tests/guest-terminal.py")["check_shortcuts"](
                vm, frame, save, chord, inspect, wait, "browser", loaded, hidden, rendered)
        chord("ctrl","w")
        wait(inspect,lambda snapshot:snapshot==original,"return to original desktop con_id and workspace")
        time.sleep(.6)
        check(original)
        save("browser-04-return",wait(frame,lambda pixels:not rendered(pixels),"returned desktop frame"))
        print("PASS Firefox closed, original fullscreen desktop and workspace restored",flush=True)
    finally:
        run('systemctl --user stop "$1.service" >/dev/null 2>&1 || :',unit)
