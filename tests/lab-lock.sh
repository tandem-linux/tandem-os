#!/bin/bash
# Debian preview or login edition only. Never open an existing session or password file.
set -euo pipefail
set +x
umask 077
ulimit -c 0
cd -- "$(dirname -- "$0")/.."
if [[ ( $# != 2 && $# != 3 ) || ! $1 =~ ^/mnt/h/tandem-linux/vm-(preview|login)/debian13-[A-Za-z0-9_-]+/tandem\.qcow2$ ||
      ! $2 =~ ^[0-9A-Fa-f]{64}$ || ( $# == 3 && ( $3 != gpu || $1 != /mnt/h/tandem-linux/vm-login/* ) ) ]]; then
    echo 'Usage: bash tests/lab-lock.sh /mnt/h/tandem-linux/vm-{preview,login}/debian13-.../tandem.qcow2 EXPECTED_SHA256 [gpu (login only)]' >&2
    exit 2
fi
if (( EUID == 0 )); then
    uid=${TANDEM_DEV_UID:-1000}
    [[ $uid =~ ^[1-9][0-9]*$ && -c /dev/kvm ]]
    IFS=: read -r login _ _ gid _ home _ < <(getent passwd "$uid")
    [[ $home == /* && -d $home ]]
    exec setpriv --reuid "$uid" --regid "$gid" --groups "$gid,$(stat -c %g /dev/kvm)" --no-new-privs \
        env HOME="$home" USER="$login" LOGNAME="$login" XDG_RUNTIME_DIR="/run/user/$uid" \
        bash tests/lab-lock.sh "$@"
fi
[[ -w /dev/kvm ]] || { echo 'KVM access required. Run via Ubuntu WSL as root to drop to the lab user.' >&2; exit 2; }
mountpoint -q /mnt/h
image=$1
expected=${2,,}
[[ -f $image && $(realpath -e "$image") == "$image" ]]
export PYTHONDONTWRITEBYTECODE=1 TANDEM_VM_GPU=0
if [[ $# == 3 ]]; then
    marker=${image%/*}/login-gpu.sha256
    [[ -f $marker && -s $marker && ! -L $marker ]] || { echo 'Missing login-gpu.sha256' >&2; exit 2; }
    python3 -IB -c 'import sys; from PIL import Image, features; features.check("jpg") or sys.exit("Pillow JPEG support required")'
    export TANDEM_VM_GPU=1
fi
verify_image() {
    local sum
    sum=$(sha256sum < "$image")
    [[ ${sum%% *} == "$expected" ]] || { echo 'Base SHA-256 mismatch' >&2; return 1; }
}
verify_image
qemu-img info --output=json -f qcow2 "$image" | python3 -IB -c '
import json,sys
info=json.load(sys.stdin)
if info["format"]!="qcow2" or "backing-filename" in info or "data-file" in info["format-specific"]["data"]:
    sys.exit("Require a standalone QCOW2 preview image")'
lab=/mnt/h/tandem-linux/vm-tests
mkdir -p "$lab"
[[ $(realpath -e "$lab") == "$lab" ]]
kind=lock
export TANDEM_VM_LOGIN=auto TANDEM_VM_NETWORK=none TANDEM_VM_AUDIO=none
if [[ $image == /mnt/h/tandem-linux/vm-login/* ]]; then
    kind=login
    export TANDEM_VM_LOGIN=sddm
    if [[ $TANDEM_VM_GPU == 1 ]]; then kind=login-gpu; fi
fi
case ${TANDEM_QA_NO_MODELS:-0} in
    0) ;;
    1) [[ $TANDEM_VM_LOGIN == sddm ]] || { echo 'Expected a login image.' >&2; exit 2; } ;;
    *) echo 'TANDEM_QA_NO_MODELS must be 0 or 1' >&2; exit 2 ;;
esac
case ${TANDEM_QA_USB:-0} in
    0) ;;
    1|multi) ;;
    *) echo 'TANDEM_QA_USB must be 0, 1 or multi' >&2; exit 2 ;;
esac
if [[ ${TANDEM_QA_USB:-0} != 0 ]]; then
    [[ $TANDEM_VM_LOGIN == sddm ]] || { echo 'USB tests require an SDDM login image.' >&2; exit 2; }
    usb_tools=(mkfs.fat mcopy mtype mdir fsck.fat)
    if [[ $TANDEM_QA_USB == multi ]]; then
        usb_tools+=(mkfs.exfat fsck.exfat exfatlabel)
        kind=multi-$kind
    fi
    for cmd in "${usb_tools[@]}"; do
        command -v "$cmd" >/dev/null || { echo "Missing test tool: $cmd" >&2; exit 2; }
    done
    kind=usb-$kind
fi
if [[ -n ${TANDEM_QA_SHARE:-} ]]; then
    [[ $TANDEM_VM_LOGIN == sddm && ${TANDEM_QA_USB:-0} == 0 &&
       $TANDEM_QA_SHARE =~ ^/var/tmp/tandem-qa-(sftp|smb)-[A-Za-z0-9]{8}/server\.tar$ &&
       $(realpath -e "$TANDEM_QA_SHARE") == "$TANDEM_QA_SHARE" &&
       $(stat -c %u:%a "${TANDEM_QA_SHARE%/*}") == 0:755 &&
       -f $TANDEM_QA_SHARE && $(stat -c %u:%a "$TANDEM_QA_SHARE") == 0:644 ]] ||
        { echo 'Use a standalone login test and a staged server archive.' >&2; exit 2; }
    kind=${BASH_REMATCH[1]}-$kind
fi
if [[ ${TANDEM_QA_REVIEW:-0} == 1 ]]; then
    [[ $TANDEM_VM_LOGIN == sddm && ${TANDEM_QA_USB:-0} == 0 && -z ${TANDEM_QA_SHARE:-} &&
       -s ${image%/*}/travel.sha256 && ! -L ${image%/*}/travel.sha256 ]] ||
        { echo 'Use a standalone review run with a travel demo image.' >&2; exit 2; }
    kind=review-$kind
fi
if [[ ${TANDEM_QA_SAVE_COPY:-0} == 1 ]]; then
    [[ ${TANDEM_QA_REVIEW:-0} == 1 ]] || { echo 'Saving a copy requires the review run.' >&2; exit 2; }
    kind=save-$kind
fi
case ${TANDEM_QA_CALENDAR_FILE:-0} in
    0) ;;
    1) [[ ${TANDEM_QA_DESKTOP:-} == reminder ]] || { echo 'Calendar file checks require TANDEM_QA_DESKTOP=reminder.' >&2; exit 2; }
       kind=ical-$kind ;;
    *) echo 'TANDEM_QA_CALENDAR_FILE must be 0 or 1' >&2; exit 2 ;;
esac
if [[ -n ${TANDEM_QA_DESKTOP:-} ]]; then
    [[ $TANDEM_VM_LOGIN == sddm && ${TANDEM_QA_USB:-0} == 0 && -z ${TANDEM_QA_SHARE:-} &&
       ${TANDEM_QA_REVIEW:-0} == 0 && $TANDEM_QA_DESKTOP =~ ^(notices|audio|calendar|reminder|planning|refresh|followup|pause|files|layout|intent|account|manual|note-list|wireless|bluetooth|terminal|browser)$ &&
       ( $TANDEM_QA_DESKTOP != pause || -s ${image%/*}/vm-pause.sha256 ) &&
       ( $TANDEM_QA_DESKTOP != refresh || $TANDEM_VM_GPU == 1 ) &&
       -f tests/guest-$TANDEM_QA_DESKTOP.py ]] ||
        { echo 'Select a single desktop test on a login image.' >&2; exit 2; }
    kind=$TANDEM_QA_DESKTOP-$kind
    if [[ $TANDEM_QA_DESKTOP == audio ]]; then export TANDEM_VM_AUDIO=wav; fi
fi
out=$(mktemp -d "$lab/$kind-$(date +%Y%m%d-%H%M%S)-XXXXXXXX")
state=$(mktemp -d /tmp/tandem-qa-lock-XXXXXXXX)
run="$state/run"
mkdir "$run"
printf '%s\n' "$run" >"$state/path"
export TANDEM_IMAGE="$image" TANDEM_VM_STATE_DIR="$state" TANDEM_BUILD_DIR="$state" TANDEM_VM_DIR="$run"
export TANDEM_TCG=0 TANDEM_VM_RAM=3072 TANDEM_BOOT_TIMEOUT=150 TANDEM_EXEC_TIMEOUT=15
exec > >(tee "$out/lab.log") 2>&1
logger_pid=$!
printf 'Evidence: %s\nPrivate run: %s\nVerified base: %s  %s\n' "$out" "$state" "$expected" "$image"
private_state() {
    [[ $state == /tmp/tandem-qa-lock-???????? && -d $state && -O $state && ! -L $state &&
       $TANDEM_VM_STATE_DIR == "$state" && $run == "$state/run" && $(cat "$state/path") == "$run" &&
       $(realpath -e "$run") == "$run" ]]
}
ctl() { private_state || return 2; bash vm.sh "$@"; }
finish() {
    local rc=$?
    trap - EXIT
    trap '' INT TERM HUP
    private_state || exit 2
    if [[ -e $state/qemu.pid || -S $state/qmp.sock || -S $state/qga.sock || -S $state/video.sock ]]; then
        if ! ctl stop; then
            echo "Private VM did not confirm shutdown. Preserving only this run at $state" >&2
            exit 1
        fi
    fi
    [[ ! -e $state/qemu.pid && ! -e $state/qmp.sock && ! -e $state/qga.sock && ! -e $state/video.sock &&
       ! -e $state/pause.sock && ! -e $state/pause.json ]] || exit 1
    for file in "$run/session.qcow2" "$run/serial.log" "$state/frame.ppm" "$state/viewer.lock" "$state/guest-output.wav" "$state/path"; do
        if [[ -f $file && ! -L $file ]]; then unlink "$file"; fi
    done
    rmdir "$run" "$state"
    verify_image
    echo 'PASS isolated VM stopped, disposable overlay removed, factory SHA-256 unchanged'
    # WSL may tear down the process group before an asynchronous tee flushes
    # its final line to the host. Close both writers before waiting for EOF.
    exec >&- 2>&-
    wait "$logger_pid" || exit 1
    exit "$rc"
}
trap finish EXIT
trap 'exit 130' INT TERM HUP
qemu-img create -q -f qcow2 -F qcow2 -b "$image" "$run/session.qcow2"
qemu-img info --output=json -f qcow2 "$run/session.qcow2" >"$out/overlay.json"
ctl resume-headless
ctl check
ctl info
python3 -IB - "$state" "$out" "$image" <<'PY'
import base64
from contextlib import closing
import os
from pathlib import Path
import re
import runpy
import secrets
import stat
import string
import struct
import sys
import time
import zlib

state,out,base=map(Path,sys.argv[1:])
manual = os.environ["TANDEM_VM_LOGIN"] == "sddm"
gpu = os.environ["TANDEM_VM_GPU"] == "1"
def require(ok,msg):
    if not ok:
        raise SystemExit("FAIL "+msg)

disk=state/"run/session.qcow2"
require(re.fullmatch(r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}",str(state)) and state.resolve()==state
        and state.stat().st_uid==os.geteuid() and stat.S_IMODE(state.stat().st_mode)==0o700
        and disk.resolve(strict=True)==disk and disk.is_file() and disk.stat().st_nlink==1
        and (state/"path").read_text()==str(disk.parent)+"\n","private state mismatch")
require(not gpu or manual,"GPU acceptance requires SDDM")
for sock in [state/"qmp.sock",state/"qga.sock"]+([state/"video.sock"] if gpu else []):
    require(sock.is_socket() and not sock.is_symlink() and sock.stat().st_uid==os.geteuid(),"socket mismatch")
sys.argv=["vm.py",str(state),"qa-lock-only"]
vm=runpy.run_path("vm.py")
Channel=vm["Channel"]
qmp=Channel("qmp")
drives=[d["inserted"] for d in qmp.call("query-block") if d.get("inserted",{}).get("drv")=="qcow2"]
require(len(drives)==1 and drives[0]["file"]==str(disk) and not drives[0]["ro"]
        and drives[0]["image"].get("backing-filename")==str(base)
        and qmp.call("query-kvm")["enabled"],"QMP did not identify this exact disposable overlay")
if gpu:
    # The viewer opens its own short QMP connections for input.
    qmp.f.close()
    qmp.s.close()
    del qmp
elif os.environ.get("TANDEM_QA_DESKTOP")=="pause":
    qmp.f.close()
    qmp.s.close()
    class ShortMonitor:
        def call(self,command,**kwargs):
            channel=Channel("qmp",4)
            with channel.s, channel.f:
                return channel.call(command,**kwargs)
    qmp=ShortMonitor()

def guest(program, *args, optional=False):
    rc,stdout,_=vm["execute"](["/bin/bash","-euc",program,"--",*args],user=False)
    if optional and rc:
        return ""
    require(rc==0,"guest health, packaged locker or test-account check failed")
    return stdout.decode().strip()

def check_renderer(stage,account):
    if gpu:
        gl=guest(vm["GPU_HEALTH"])
        print(stage,gl,flush=True)
        require("account="+account in gl.split() and "GL_RENDERER=virgl" in gl
                and "llvmpipe" not in gl.lower(),"unexpected GPU seat or renderer")

# Only the synthetic account of this new overlay is used.
guest(r"""
    test "$(hostname)" = tandem-vm
    test "$(id -u tandem)" = 1000
    test -x /opt/tandem/session/tandem-lock
    test -x /usr/sbin/chpasswd
    ! pgrep -u tandem -x 'swaylock|tandem-lock' >/dev/null || exit 1
""")
if manual:
    guest(vm["GREETER_HEALTH"]+r"""
        test ! -e /home/tandem/.cache/tandem/file-index/local-v1.sqlite
        ! pgrep -xu tandem 'tandem-os|tandem-indexd|sway' >/dev/null || exit 1
        test "$(loginctl show-seat seat0 -p ActiveSession --value)" != ""
        grep -qx 'Current=tandem' /etc/sddm.conf
        grep -qx 'User=' /etc/sddm.conf
        test ! -e /etc/systemd/system/graphical.target.wants/tandem-vm.service
        test -x /usr/local/libexec/tandem-vm-login
    """)
else:
    guest('test "$(systemctl show --value -p User tandem-vm.service)" = tandem')
zone=guest("busctl --system get-property org.freedesktop.timedate1 /org/freedesktop/timedate1 org.freedesktop.timedate1 Timezone",optional=True)
print("timedate1 Timezone:",zone if zone.startswith("s ") else "unavailable (optional)",flush=True)

def session():
    result=guest(r"""
        if test -e /etc/tandem-vm-login.conf; then
            systemctl is-active --quiet sddm.service
        else
            systemctl is-active --quiet tandem-vm.service
        fi
        session=$(loginctl show-user tandem -p Display --value)
        test "$(loginctl show-session "$session" -p Active --value)" = yes
        printf '%s %s %s\n' "$session" "$(pgrep -xu tandem sway)" "$(pgrep -xu tandem tandem-os)"
    """)
    require(len(result.split())==3,"expected one compositor and one desktop")
    return result

def locker():
    return guest(r"""
        for pid in $(pgrep -xu tandem tandem-lock || true); do
            exe=$(readlink /proc/$pid/exe) || continue
            test "$exe" = /opt/tandem/session/tandem-lock
            printf '%s\n' "$pid"
        done
    """)

def setup_once():
    # Neither command arguments nor output, logs or persisted files carry
    # the temporary input. Send just this fixture via guest-exec stdin.
    fixture="".join(secrets.choice(string.ascii_lowercase) for _ in range(16))
    data=base64.b64encode(("tandem:"+fixture+"\n").encode()).decode("ascii")
    agent=Channel("qga")
    with closing(agent.s),closing(agent.f):
        task=agent.call("guest-exec",path="/usr/sbin/chpasswd",
                        **{"input-data":data,"capture-output":False})
        deadline=time.monotonic()+12
        while time.monotonic()<deadline:
            result=agent.call("guest-exec-status",pid=task["pid"])
            if result.get("exited"):
                require(result.get("exitcode")==0,"ephemeral account setup failed")
                return fixture
            time.sleep(.1)
    raise SystemExit("FAIL account setup timeout")

W,H=1440,900
if gpu:
    import atexit
    import json
    import subprocess
    import threading
    sys.path.insert(0,str(Path("graphics").resolve(strict=True)))
    from transport import read_update

    class Viewer:
        """Keep consuming damage even while guest health checks are blocking."""
        def __init__(self):
            self.ready=threading.Condition()
            self.pixels=self.error=None
            self.frames=self.clears=self.wire_bytes=0
            self.proc=subprocess.Popen([sys.executable,"-B","vm.py",str(state),"gpu-display"],
                                       env=os.environ.copy(),stdin=subprocess.PIPE,stdout=subprocess.PIPE)
            self.worker=threading.Thread(target=self.receive,daemon=True)
            self.worker.start()
            atexit.register(self.close)

        def receive(self):
            scene=None
            try:
                while True:
                    scene,length=read_update(self.proc.stdout,scene)
                    # Only the reader mutates the PIL scene. Never hand a live
                    # buffer to the assertions, or reuse pixels across a reset.
                    rgb=None
                    if scene is not None:
                        if scene.size!=(W,H):
                            raise ValueError("unexpected GPU resolution")
                        rgb=scene.convert("RGB").tobytes() if scene.mode!="RGB" else scene.tobytes()
                    with self.ready:
                        self.pixels=rgb
                        self.frames+=1
                        self.wire_bytes+=length+20
                        if length==0:
                            self.clears+=1
                        self.ready.notify_all()
            except Exception as exc:
                with self.ready:
                    self.error=type(exc).__name__
                    self.ready.notify_all()

        def frame(self):
            with self.ready:
                self.ready.wait_for(lambda:self.pixels is not None or self.error,timeout=16)
                require(not self.error and self.proc.poll() is None,"GPU viewer stopped: "+str(self.error))
                require(self.pixels is not None,"no GPU frame")
                return self.pixels

        def send(self,events):
            require(not self.error and self.proc.poll() is None,"GPU input stream closed")
            self.proc.stdin.write(json.dumps(events,separators=(",",":")).encode()+b"\n")
            self.proc.stdin.flush()

        def close(self):
            atexit.unregister(self.close)
            try:
                self.proc.stdin.close()
            except BrokenPipeError:
                pass
            try:
                rc=self.proc.wait(timeout=15)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()
                raise
            finally:
                self.worker.join(timeout=3)
                self.proc.stdout.close()
            require(rc==0 and not self.worker.is_alive(),"viewer failed to close cleanly")
            print("GPU viewer closed after",self.frames,"updates and",self.clears,"session clears",flush=True)

def check_copier(account):
    if gpu:
        guest(r"""
            systemctl is-active --quiet tandem-login-display.service
            pid=$(pgrep -xu "$1" tandem-display)
            test "$pid" = "$(pgrep -x tandem-display)"
            grep -Eq '^CapEff:[[:space:]]+0+$' "/proc/$pid/status"
            grep -Eq '^NoNewPrivs:[[:space:]]+1$' "/proc/$pid/status"
        """,account)

def send(events):
    if gpu:
        viewer.send(events)
    else:
        qmp.call("input-send-event",events=events)

def chord(*keys):
    def event(code,down):
        return {"type":"key","data":{"down":down,"key":{"type":"qcode","data":code}}}
    events=[event(k,True) for k in keys]+[event(k,False) for k in reversed(keys)]
    send(events)

def type_keys(text):
    for key in text:
        chord(key)
        time.sleep(.065)

X,Y=W//2,round(.873*H)
def frame():
    if gpu:
        return viewer.frame()
    path=state/"frame.ppm"
    qmp.call("screendump",filename=str(path),format="ppm")
    raw=path.read_bytes()
    path.unlink()
    header=re.match(rb"P6\s+1440\s+900\s+255\s",raw)
    require(header and len(raw)-header.end()==W*H*3,"expected the 1440x900 QMP scanout")
    return raw[header.end():]

def save(name,pixels):
    def chunk(tag,value):
        return struct.pack(">I",len(value))+tag+value+struct.pack(">I",zlib.crc32(tag+value))
    rows=b"".join(b"\0"+pixels[i:i+3*W] for i in range(0,len(pixels),3*W))
    encoded=(b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">IIBBBBB",W,H,8,2,0,0,0))
             +chunk(b"IDAT",zlib.compress(rows,3))+chunk(b"IEND",b""))
    (out/(name+".png")).write_bytes(encoded)
    print("Captured",name,flush=True)
    return pixels

# Sample only the lock face. The independent minute clock and the desktop's
# animated elements must not count as input or error feedback.
def region(pixels,dx,dy,w,h):
    for y in range(Y+dy,Y+dy+h):
        i=3*(W*y+X+dx)
        for j in range(i,i+w*3,3):
            yield pixels[j],pixels[j+1],pixels[j+2]

def white(pixels,*box):
    return sum(min(rgb)>210 for rgb in region(pixels,*box))

def hint(pixels):
    return [min(rgb)>210 for rgb in region(pixels,-90,32,180,29)]

def changed(a,b):
    return sum(x!=y for x,y in zip(hint(a),hint(b)))

def alert(pixels):
    return sum(r>185 and r-g>26 and r-b>28 and g>90
               for dy in (-26,21) for r,g,b in region(pixels,-114,dy,228,5))>130

def caret(pixels,count):
    return white(pixels,round(-93+9.5*count)-1,-10,4,20)>=14

def dots(pixels,count):
    return caret(pixels,count) and all(
        white(pixels,round(-89+9.5*i)-2,-2,4,4)>=10 for i in range(count))

def empty(pixels):
    # JPEG compression dims the fine strokes of the translucent placeholder
    # on the dark background. Still require the caret, empty tail and hint.
    return (caret(pixels,0) and white(pixels,-87,-13,78,26)>(30 if gpu else 48)
            and white(pixels,0,-13,90,26)<25 and sum(hint(pixels))>70)

def wait_frame(name,condition,seconds=6,*,keep=True):
    deadline=time.monotonic()+seconds
    while time.monotonic()<deadline:
        pixels=frame()
        if condition(pixels):
            return save(name,pixels) if keep else pixels
        time.sleep(.07)
    if keep:
        save("unexpected-"+name,pixels)
        if gpu:
            print("Viewer updates",viewer.frames,flush=True)
            print(guest(r"""
                loginctl list-sessions --no-legend
                ps -C sway,tandem-os,tandem-display -o user,pid,comm || :
                journalctl -b -u tandem-login-display.service -n 16 --no-pager -o cat
            """,optional=True),flush=True)
    raise SystemExit("FAIL missing display state "+name)

def click(x, y, button="left"):
    require(button in ("left", "right"), "Unknown pointer button")
    send([
       {"type":"abs","data":{"axis":"x","value":round(x*32767/1439)}},
       {"type":"abs","data":{"axis":"y","value":round(y*32767/899)}}])
    time.sleep(.18)
    for down in [True,False]:
        send([{"type":"btn","data":{"button":button,"down":down}}])
        time.sleep(.08)
    time.sleep(.68)

def sign_in(label):
    guest(vm["GREETER_HEALTH"])
    check_renderer(label+"-greeter","sddm")
    require(not guest("pgrep -xu tandem tandem-os",optional=True),"desktop running before login")
    # Wait for the actual themed form, not just greeter process startup.
    # Qt 6's OpenGL text is antialiased differently from the software scene
    # graph. Count the translucent placeholder separately from the white name.
    ready=wait_frame(label+"-greeter",lambda p:
                     sum(min(c)>180 for c in region(p,-94,-14,93,28))>85
                     and white(p,-78,-70,156,35)>250 and sum(hint(p))>120,15)
    require(white(ready,10,-14,72,28)<35,"unexpected password field contents")
    check_copier("sddm")
    if label=="a":
        click(1375,30)
        alternate=wait_frame("a-appearance",lambda p:
            abs(sum(p[:W*3])-sum(ready[:W*3]))>W*3*38 and sum(hint(p))>65,8)
        chord("caps_lock")
        wait_frame("a-caps",lambda p:changed(p,alternate)>70,4)
        chord("caps_lock")
        wait_frame("a-caps-clear",lambda p:changed(p,alternate)<35,4,keep=False)
        guest(vm["GREETER_HEALTH"])
        print("PASS real greeter appearance and Caps Lock feedback",flush=True)
    type_keys(fixture)
    chord("ret")
    limit=time.monotonic()+30
    while time.monotonic()<limit:
        rc,_,_=vm["execute"](["bash","-c",vm["HEALTH"]])
        if rc==0:
            break
        time.sleep(.5)
    else:
        # Report only bounded service states and process counts in this
        # disposable guest. No command lines, user data or PAM messages.
        print("Login diagnostic",label,guest(r"""
            set +e
            sid=$(loginctl show-seat seat0 -p ActiveSession --value)
            for key in Class State Type Active Service; do
                loginctl show-session "$sid" -p "$key" 2>/dev/null
            done
            for name in sway tandem-os tandem-indexd; do
                echo "$name count=$(pgrep -xc "$name" || :)"
            done
            uid=$(id -u tandem)
            runtime="/run/user/$uid"
            for unit in tandem-indexd.socket tandem-indexd.service; do
                status=$(runuser -u tandem -- env XDG_RUNTIME_DIR="$runtime" systemctl --user is-active "$unit" 2>/dev/null)
                echo "$unit ${status:-unavailable}"
            done
            echo "Sway sockets=$(find "$runtime" -maxdepth 1 -type s -name 'sway-ipc.*.sock' 2>/dev/null | wc -l)"
            echo "Wayland sockets=$(find "$runtime" -maxdepth 1 -type s -name 'wayland-*' 2>/dev/null | wc -l)"
            for owner in sddm tandem; do
                journalctl -b _UID="$(id -u "$owner")" --no-pager -o cat |
                    grep -Eio 'failed to (open|start|create|acquire|initialize) (drm|backend|renderer|seat|display|EGL|session)|device or resource busy|permission denied|timed out|out of memory|core dumped|no DRM backend|no GPUs found|cannot open display|session is not active|could not take control|could not find socket' |
                    sort | uniq -c || :
            done
            exit 0
        """,optional=True),flush=True)
        raise SystemExit("FAIL SDDM did not reach the authenticated Wayland desktop")
    guest(r"""
        session=$(loginctl show-user tandem -p Display --value)
        test "$(loginctl show-session "$session" -p Class --value)" = user
        test "$(loginctl show-session "$session" -p Service --value)" = sddm
        test "$(loginctl show-session "$session" -p Remote --value)" = no
        test "$(loginctl show-seat seat0 -p ActiveSession --value)" = "$session"
        pid=$(pgrep -xu tandem tandem-os)
        for field in TANDEM_INDEX_MODE=service QT_IM_MODULE=fcitx; do
            grep -zFxq "$field" "/proc/$pid/environ"
        done
        systemctl is-active --quiet NetworkManager.service
        pgrep -xu tandem fcitx5 >/dev/null
    """)
    rc,_,_=vm["execute"](["bash","-ec", """
        systemctl --user is-active --quiet pipewire.service
        systemctl --user is-active --quiet tandem-indexd.service
        test -S "$XDG_RUNTIME_DIR/tandem/index.sock"
        test -x /opt/tandem/tandem-tasks
    """])
    require(rc==0,"missing user services after login")
    if os.environ.get("TANDEM_QA_NO_MODELS") == "1":
        guest(r"""
            test ! -e /etc/tandem-ai.env && test ! -e /opt/tandem-ai || exit 1
            pid=$(pgrep -xu tandem tandem-os)
            if grep -zq '^TANDEM_AGENT_MODEL_DIR=' "/proc/$pid/environ"; then exit 1; fi
        """)
        print("PASS no model bundles or model overrides, ACI task service present",flush=True)
    else:
        guest(r"""
            pid=$(pgrep -xu tandem tandem-os)
            grep -zFxq TANDEM_AGENT_MODEL_DIR=/opt/tandem-ai/tandem-qwen3 "/proc/$pid/environ"
            test -x /opt/tandem-ai/semantic/semantic-worker
        """)
    check_renderer(label+"-desktop","tandem")
    time.sleep(1.4)
    print("PASS authenticated SDDM Wayland user, input method, audio, network and private index",flush=True)
    return session()

def desktop_frame(name):
    if not gpu:
        return save(name,frame())
    # Wait for actual Dock icons on both themes. The guest can already
    # report a live desktop while the stream is switching away from SDDM.
    def dock(p):
        return (sum(r>185 and r-g>45 and b<155 for r,g,b in region(p,-336,20,48,46))>200 and
                any(sum(b>165 and b-r>55 for r,g,b in region(p,x,20,48,46))>200
                    for x in (-253,-210)))
    result=wait_frame(name,dock,16)
    check_copier("tandem")
    return result

fixture=setup_once()
if gpu:
    viewer=Viewer()
    viewer.frame()  # Let the child finish guest-agent setup before the next health query.
original=sign_in("a") if manual else session()
before=desktop_frame("00-desktop")
require(not empty(before),"desktop was not ready before the shortcut")

def restored(pixels):
    # Ignore small changes to the clock, cursor and transient status icons.
    return not empty(pixels) and sum(abs(a-b)>24 for a,b in zip(pixels[::113],before[::113]))<W*H*3/113*.12

def login_again(previous,*,menu=False):
    if os.environ.get("TANDEM_QA_DESKTOP")=="reminder":
        wait_frame("reminder-closed",restored,8)
        time.sleep(.7)
    confirm=guest(r"""
        pid=$(pgrep -xu tandem tandem-os)
        if grep -zFxq 'TANDEM_SDDM_SESSION=1' "/proc/$pid/environ"; then echo yes; fi
    """)
    if menu:
        require(confirm=="yes","login image has no logout confirmation")
        click(46,19)
        chord("end")
        time.sleep(.35)
        save("logout-menu",frame())
        chord("ret")
    else:
        chord("ctrl","q")
    if confirm=="yes":
        wait_frame("logout-confirm",logout_pending,6)
        require(previous==session(),"logout shortcut ended the session without confirmation")
        click(823,498)
    deadline=time.monotonic()+35
    while time.monotonic()<deadline:
        if guest(vm["GREETER_HEALTH"],optional=True) and not guest("pgrep -xu tandem tandem-os",optional=True):
            break
        time.sleep(.5)
    else:
        save("unexpected-logout",frame())
        print(guest("loginctl list-sessions --no-legend; ps -C sway,tandem-os -o user,pid,comm || :",optional=True),flush=True)
        if gpu:
            print(guest(r"""
                ps -C tandem-display -o user,pid,comm || :
                journalctl -b -u tandem-login-display.service -n 12 --no-pager -o cat
                journalctl -b -u sddm.service -n 12 --no-pager -o cat
                # Print only known error categories, never arbitrary messages
                # from the desktop, environment or PAM conversation.
                for owner in sddm tandem; do
                    echo "Display diagnostics for $owner"
                    journalctl -b _UID="$(id -u "$owner")" --no-pager -o cat |
                        grep -Eio 'failed to (open|start|create|acquire|initialize) (drm|backend|renderer|seat|display|EGL|session)|device or resource busy|permission denied|timed out|out of memory|core dumped|no DRM backend|no GPUs found|cannot open display|session is not active|could not take control|could not find socket' |
                        sort | uniq -c || :
                done
                journalctl -k -b --no-pager -o cat |
                    grep -Eio 'segfault|GPU hang|oom-kill|out of memory|GPU reset|DRM timeout' |
                    sort | uniq -c || :
            """,optional=True),flush=True)
        raise SystemExit("FAIL logout did not return to the Wayland greeter")
    if gpu and os.environ.get("TANDEM_QA_WAIT_LOGOUT")=="1":
        # Also cover a new systemd user manager after logind's exit delay.
        deadline=time.monotonic()+25
        while guest("systemctl show user@1000.service -p ActiveState --value")!="inactive":
            require(time.monotonic()<deadline,"user manager still active after logout")
            time.sleep(.5)
        print("PASS prior user manager fully exited",flush=True)
    fresh=sign_in("b")
    require(all(old!=new for old,new in zip(previous.split(),fresh.split())),
            "expected a fresh login, compositor and desktop after logout")
    return fresh

def logout_pending(pixels):
    # The default action is the blue Cancel button, not the adjacent Log Out.
    def blue(x):
        return sum(1 for y in range(486,511,2) for a in range(x-35,x+36,2)
                   for r,g,b in [pixels[3*(W*y+a):3*(W*y+a)+3]]
                   if b-r>65 and g-r>21 and 133<b<222)
    return blue(715)>245 and blue(823)<80

suite="review" if os.environ.get("TANDEM_QA_REVIEW")=="1" else os.environ.get("TANDEM_QA_DESKTOP")
if suite=="pause":
    def reattach():
        global viewer
        viewer.close()
        viewer=Viewer()
        return viewer
    try:
        resume=runpy.run_path("tests/guest-pause.py")["exercise"]
        resume(vm,frame,save,click,chord,guest,viewer if gpu else None,reattach)
        require(original==session() and locker(),"expected native locker on the original session after resume")
        wait_frame("pause-04-resumed",lambda p:empty(p) and not alert(p),16)
        type_keys(fixture)
        wait_frame("pause-masked",lambda p:dots(p,len(fixture)),keep=False)
        chord("ret")
        deadline=time.monotonic()+16
        while locker():
            require(time.monotonic()<deadline,"pause test did not return to the desktop")
            time.sleep(.2)
        time.sleep(1.4)
        require(original==session(),"session changed during VM pause")
        wait_frame("pause-05-unlocked",restored,12)
        print("PASS native lock after wake, masked input and return to the same desktop",flush=True)
    finally:
        if gpu:
            viewer.close()
    sys.exit(0)
if suite:
    # A dedicated feature run shares only the fresh login fixture.
    require(suite in ("review","audio","calendar","notices","reminder","planning","refresh","followup","files","layout","intent","account","manual","note-list","wireless","bluetooth","terminal","browser"),"Unknown feature test")
    try:
        exercise=runpy.run_path("tests/guest-"+suite+".py")["exercise"]
        if suite in ("reminder","planning"):
            exercise(vm,frame,save,click,chord,lambda:login_again(original))
        elif suite=="manual":
            exercise(vm,frame,save,click,chord,lambda:login_again(original),send)
        elif suite=="wireless" or (suite=="bluetooth" and os.environ.get("TANDEM_QA_BT_LOCK")=="1"):
            def lock_during_prompt(check):
                guest('loginctl lock-session "$(loginctl show-user tandem -p Display --value)"')
                wait_frame(suite+"-lock",lambda p:empty(p) and not alert(p),12,keep=False)
                pid=locker()
                require(pid and original==session(),"expected a native lock before checking the device prompt")
                check()
                require(pid==locker() and original==session(),"device prompt disturbed the lock")
                type_keys(fixture)
                wait_frame(suite+"-masked",lambda p:dots(p,len(fixture)),keep=False)
                chord("ret")
                deadline=time.monotonic()+15
                while locker():
                    require(time.monotonic()<deadline,"locked device test did not return")
                    time.sleep(.2)
                time.sleep(1)
            exercise(vm,frame,save,click,chord,lock_during_prompt)
            require(original==session(),"device controls changed the desktop session")
        elif suite=="account":
            def rotate():
                global fixture
                fixture="".join(secrets.choice(string.ascii_lowercase) for _ in range(18))
            def unlock(expected,automatic=False):
                if not automatic:
                    chord("ctrl","alt","l")
                wait_frame("account-idle" if automatic else "account-lock",
                           lambda p:empty(p) and not alert(p),18)
                require(locker() and expected==session(),"expected a real native lock")
                type_keys(fixture)
                wait_frame("account-masked",lambda p:dots(p,len(fixture)),keep=False)
                chord("ret")
                deadline=time.monotonic()+12
                while locker():
                    require(time.monotonic()<deadline,"account did not unlock")
                    time.sleep(.3)
                time.sleep(1)
                require(expected==session(),"unlock replaced the current session")
            exercise(vm,frame,save,click,chord,guest,session,locker,logout_pending,
                     lambda:type_keys(fixture),rotate,unlock,lambda:login_again(original,menu=True))
        elif suite=="files" or (suite=="browser" and os.environ.get("TANDEM_QA_WORKSPACES")=="1"):
            def while_locked(probe=None):
                if suite=="browser":
                    chord("ctrl","alt","shift","l")
                else:
                    chord("ctrl","alt","l")
                wait_frame(suite+"-09-lock",lambda p:empty(p) and not alert(p),12)
                locked_pid=locker()
                require(locked_pid and original==session(),"expected native lock in "+suite)
                if probe:
                    probe()
                require(locked_pid==locker() and original==session(),"native lock changed in "+suite)
                type_keys(fixture)
                wait_frame(suite+"-masked",lambda p:dots(p,len(fixture)),keep=False)
                chord("ret")
                deadline=time.monotonic()+15
                while locker():
                    require(time.monotonic()<deadline,suite+" did not unlock")
                    time.sleep(.2)
                time.sleep(1.4)
                require(original==session(),suite+" session changed")
            exercise(vm,frame,save,click,chord,while_locked)
        elif suite=="refresh":
            exercise(vm,frame,save,click,chord,viewer)
            require(original==session(),"Test terminal changed the desktop session")
        else:
            extra = {"updates": lambda: viewer.frames} if suite=="layout" and gpu else {}
            exercise(vm,frame,save,click,chord,**extra)
            require(original==session(),suite+" changed the desktop session")
    except Exception:
        sensitive = (suite=="account" or
                     (suite=="wireless" and os.environ.get("TANDEM_QA_WIFI_PERSONAL")=="1") or
                     (suite=="bluetooth" and os.environ.get("TANDEM_QA_BT_CONFIRM")=="1"))
        if not sensitive:
            save(suite+"-unexpected",frame())
        raise
    if gpu:
        viewer.close()
    sys.exit(0)
usb=os.environ.get("TANDEM_QA_USB") in ("1","multi")
share=bool(os.environ.get("TANDEM_QA_SHARE"))
if share:
    try:
        runpy.run_path("tests/guest-share.py")["exercise"](
            vm,frame,save,send,click,chord,type_keys)
    except Exception:
        save("share-unexpected",frame())
        raise
    require(original==session(),"File sharing tests changed the desktop session")
    before=desktop_frame("00-after-share")
if usb:
    def control(command,**params):
        if not gpu:
            return qmp.call(command,**params)
        monitor=Channel("qmp")
        with closing(monitor.s),closing(monitor.f):
            return monitor.call(command,**params)
    try:
        runpy.run_path("tests/guest-usb.py")["exercise"](
            control,guest,frame,save,click,chord,type_keys)
    except Exception:
        save("usb-unexpected",frame())
        raise
    require(original==session(),"USB tests changed the desktop session")
    before=desktop_frame("00-after-usb")
chord("ctrl","alt","l")
idle=wait_frame("01-lock",lambda p: empty(p) and not alert(p),12)
pid=locker()
require(pid and original==session(),"packaged native lock did not start on the original desktop")
type_keys("test")
wait_frame("02-masked",lambda p:dots(p,4))
chord("backspace")
wait_frame("03-backspace",lambda p:dots(p,3) and not caret(p,4))
chord("esc")
wait_frame("04-clear",lambda p:empty(p) and changed(p,idle)<30)
chord("caps_lock")
caps=wait_frame("05-caps-on",lambda p:empty(p) and changed(p,idle)>80)
chord("caps_lock")
wait_frame("06-caps-off",lambda p:empty(p) and changed(p,idle)<30)
print("PASS native lock, visible field, masked input, backspace, clear and Caps Lock feedback",flush=True)

# Exactly one deliberately invalid fixture followed by one authorized unlock.
type_keys("test")
wait_frame("masked-retry",lambda p:dots(p,4),keep=False)
chord("ret")
wait_frame("07-verifying",lambda p:white(p,-41,-13,82,26)>75 and sum(hint(p))<35,4)
wait_frame("08-retry",lambda p:empty(p) and alert(p) and changed(p,idle)>80 and changed(p,caps)>80,12)
require(pid==locker() and original==session(),"invalid input did not preserve the lock and desktop")
print("PASS visible validation and retry, original native lock remains active",flush=True)
type_keys(fixture)
wait_frame("masked-unlock",lambda p:dots(p,len(fixture)),keep=False)
chord("ret")
deadline=time.monotonic()+15
while locker():
    require(time.monotonic()<deadline,"authenticated session did not return")
    time.sleep(.2)
time.sleep(1.2)
require(original==session(),"session or desktop was restarted")
wait_frame("09-unlocked",restored,10)
print("PASS authenticated return to the original compositor, desktop and active session",flush=True)

# Closing the restored Files window removes its extra Dock entry.
guest('s=$(loginctl show-user tandem -p Display --value); for i in {1..32}; do '
      '[[ $(loginctl show-session "$s" -p LockedHint --value) == no ]] && exit 0; sleep .2; done; exit 1')
click(911 if usb or share else 739,828)
# A second open window shifts the placement down and right. Use the red
# close dot as an anchor for both the theme picker and the date button.
def settings_anchor(pixels):
    return [(x,y) for y in range(141,201) for x in range(421,491)
            for r,g,b in [pixels[3*(W*y+x):3*(W*y+x)+3]]
            if r>195 and r-g>80 and r-b>80]
wait_frame("settings-opening",lambda p:len(settings_anchor(p))>32,8,keep=False)
time.sleep(.35)
anchor=settings_anchor(save("10-settings",frame()))
require(len(anchor)>32,"could not locate Settings title bar")
left,top=(round(sum(axis)/len(axis)) for axis in zip(*anchor))
click(left+265,top+118)
settings=save("11-night",frame())
click(left+513,top+192)
time.sleep(1)
day=save("12-date",frame())
require(sum(abs(a-b)>45 for a,b in zip(day[::43],settings[::43]))>600,
        "settings did not open the date and time page")
guest("grep -Fxq 'appearance=dark' /home/tandem/.config/tandem/desktop.ini")
for prop in ("Timezone","CanNTP","NTP","NTPSynchronized"):
    val=guest("busctl --system get-property org.freedesktop.timedate1 /org/freedesktop/timedate1 org.freedesktop.timedate1 "+prop)
    require(val.startswith("b ") or val.startswith("s "),"timedate1 missing "+prop)
    print("timedate1",prop,val,flush=True)
require(original==session(),"session changed before logind test")
guest('loginctl lock-session "$(loginctl show-user tandem -p Display --value)"')
night=wait_frame("13-logind-lock",lambda p: empty(p) and not alert(p),12)
require(locker() and original==session(),"logind lock helper did not start")
require(sum(night[:W*3])<sum(idle[:W*3])*.65,"dark wallpaper not selected")
type_keys(fixture)
wait_frame("masked-logind",lambda p:dots(p,len(fixture)),keep=False)
chord("ret")
deadline=time.monotonic()+15
while locker():
    require(time.monotonic()<deadline,"logind test did not return")
    time.sleep(.2)
time.sleep(1)
require(original==session(),"user session was restarted after logind lock")
wait_frame("14-logind-unlocked",lambda p:not empty(p) and
           sum(abs(a-b)>24 for a,b in zip(p[::113],day[::113]))<W*H*3/113*.12)
print("PASS logind request, dark wallpaper, authenticated return to the same session",flush=True)
if manual:
    fresh=login_again(original)
    guest("grep -Fxq 'appearance=dark' /home/tandem/.config/tandem/desktop.ini")
    desktop_frame("15-returned")
    print("PASS logout, second interactive login and persisted desktop preference",flush=True)
del fixture
if gpu:
    viewer.close()
    require(viewer.clears>=3,"missing clear between Wayland sessions")
    guest("systemctl is-active --quiet tandem-login-display.service && exit 1; ! pgrep -x tandem-display >/dev/null")
    print("PASS one GPU viewer across SDDM, both locks, logout and second login",flush=True)
    viewer=Viewer()
    desktop_frame("16-reconnected")
    require(session()==fresh,"viewer reconnect changed the authenticated desktop")
    viewer.close()
    guest("systemctl is-active --quiet tandem-login-display.service && exit 1; ! pgrep -x tandem-display >/dev/null")
    print("PASS new GPU viewer received a fresh desktop without another login",flush=True)
PY
