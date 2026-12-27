#!/bin/bash
# Debian preview or login edition only. Never open an existing session or password file.
set -euo pipefail
set +x
umask 077
ulimit -c 0
cd -- "$(dirname -- "$0")/.."
if [[ $# != 2 || ! $1 =~ ^/mnt/h/tandem-linux/vm-(preview|login)/debian13-[A-Za-z0-9_-]+/tandem\.qcow2$ ||
      ! $2 =~ ^[0-9A-Fa-f]{64}$ ]]; then
    echo 'Usage: bash tests/lab-lock.sh /mnt/h/tandem-linux/vm-{preview,login}/debian13-.../tandem.qcow2 EXPECTED_SHA256' >&2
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
export PYTHONDONTWRITEBYTECODE=1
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
fi
out=$(mktemp -d "$lab/$kind-$(date +%Y%m%d-%H%M%S)-XXXXXXXX")
state=$(mktemp -d /tmp/tandem-qa-lock-XXXXXXXX)
run="$state/run"
mkdir "$run"
printf '%s\n' "$run" >"$state/path"
export TANDEM_IMAGE="$image" TANDEM_VM_STATE_DIR="$state" TANDEM_BUILD_DIR="$state" TANDEM_VM_DIR="$run"
export TANDEM_VM_GPU=0 TANDEM_TCG=0 TANDEM_VM_RAM=3072 TANDEM_BOOT_TIMEOUT=150 TANDEM_EXEC_TIMEOUT=15
exec > >(tee "$out/lab.log") 2>&1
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
    if [[ -e $state/qemu.pid || -S $state/qmp.sock || -S $state/qga.sock ]]; then
        if ! ctl stop; then
            echo "Private VM did not confirm shutdown. Preserving only this run at $state" >&2
            exit 1
        fi
    fi
    [[ ! -e $state/qemu.pid && ! -e $state/qmp.sock && ! -e $state/qga.sock ]] || exit 1
    for file in "$run/session.qcow2" "$run/serial.log" "$state/frame.ppm" "$state/path"; do
        if [[ -f $file && ! -L $file ]]; then unlink "$file"; fi
    done
    rmdir "$run" "$state"
    verify_image
    echo 'PASS isolated VM stopped, disposable overlay removed, factory SHA-256 unchanged'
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
def require(ok,msg):
    if not ok:
        raise SystemExit("FAIL "+msg)

disk=state/"run/session.qcow2"
require(re.fullmatch(r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}",str(state)) and state.resolve()==state
        and state.stat().st_uid==os.geteuid() and stat.S_IMODE(state.stat().st_mode)==0o700
        and disk.resolve(strict=True)==disk and disk.is_file() and disk.stat().st_nlink==1
        and (state/"path").read_text()==str(disk.parent)+"\n","private state mismatch")
for sock in (state/"qmp.sock",state/"qga.sock"):
    require(sock.is_socket() and not sock.is_symlink() and sock.stat().st_uid==os.geteuid(),"socket mismatch")
sys.argv=["vm.py",str(state),"qa-lock-only"]
vm=runpy.run_path("vm.py")
Channel=vm["Channel"]
qmp=Channel("qmp")
drives=[d["inserted"] for d in qmp.call("query-block") if d.get("inserted",{}).get("drv")=="qcow2"]
require(len(drives)==1 and drives[0]["file"]==str(disk) and not drives[0]["ro"]
        and drives[0]["image"].get("backing-filename")==str(base)
        and qmp.call("query-kvm")["enabled"],"QMP did not identify this exact disposable overlay")

def guest(program, *args, optional=False):
    rc,stdout,_=vm["execute"](["/bin/bash","-euc",program,"--",*args],user=False)
    if optional and rc:
        return ""
    require(rc==0,"guest health, packaged locker or test-account check failed")
    return stdout.decode().strip()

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

def chord(*keys):
    def event(code,down):
        return {"type":"key","data":{"down":down,"key":{"type":"qcode","data":code}}}
    events=[event(k,True) for k in keys]+[event(k,False) for k in reversed(keys)]
    qmp.call("input-send-event",events=events)

def type_keys(text):
    for key in text:
        chord(key)
        time.sleep(.065)

W,H=1440,900
X,Y=W//2,round(.873*H)
def frame():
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
    # The placeholder is translucent over a light or dark photograph.
    return (caret(pixels,0) and white(pixels,-87,-13,78,26)>48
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
    raise SystemExit("FAIL missing display state "+name)

def click(x, y):
    qmp.call("input-send-event",events=[
       {"type":"abs","data":{"axis":"x","value":round(x*32767/1439)}},
       {"type":"abs","data":{"axis":"y","value":round(y*32767/899)}}])
    time.sleep(.18)
    for down in [True,False]:
        qmp.call("input-send-event",events=[{"type":"btn","data":{"button":"left","down":down}}])
        time.sleep(.08)
    time.sleep(.68)

def sign_in(label):
    guest(vm["GREETER_HEALTH"])
    require(not guest("pgrep -xu tandem tandem-os",optional=True),"desktop running before login")
    # Wait for the actual themed form, not just greeter process startup.
    ready=wait_frame(label+"-greeter",lambda p: white(p,-94,-14,93,28)>75
                     and white(p,-78,-70,156,35)>115 and sum(hint(p))>65,15)
    require(white(ready,10,-14,72,28)<35,"unexpected password field contents")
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
        raise SystemExit("FAIL SDDM did not reach the authenticated Wayland desktop")
    guest(r"""
        session=$(loginctl show-user tandem -p Display --value)
        test "$(loginctl show-session "$session" -p Class --value)" = user
        test "$(loginctl show-session "$session" -p Service --value)" = sddm
        test "$(loginctl show-session "$session" -p Remote --value)" = no
        test "$(loginctl show-seat seat0 -p ActiveSession --value)" = "$session"
        pid=$(pgrep -xu tandem tandem-os)
        for field in TANDEM_INDEX_MODE=service TANDEM_AGENT_MODEL_DIR=/opt/tandem-ai/tandem-qwen3 QT_IM_MODULE=fcitx; do
            grep -zFxq "$field" "/proc/$pid/environ"
        done
        systemctl is-active --quiet NetworkManager.service
        pgrep -xu tandem fcitx5 >/dev/null
    """)
    rc,_,_=vm["execute"](["bash","-ec", """
        systemctl --user is-active --quiet pipewire.service
        systemctl --user is-active --quiet tandem-indexd.service
        test -S "$XDG_RUNTIME_DIR/tandem/index.sock"
        test -x /opt/tandem-ai/semantic/semantic-worker
    """])
    require(rc==0,"missing user services after login")
    time.sleep(1.4)
    print("PASS authenticated SDDM Wayland user, input method, audio, network and private index",flush=True)
    return session()

fixture=setup_once()
original=sign_in("a") if manual else session()
before=save("00-desktop",frame())
require(not empty(before),"desktop was not ready before the shortcut")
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
def restored(pixels):
    # Compare a broad sample with the original desktop, ignoring small
    # changes to the clock, cursor and transient status icons.
    return not empty(pixels) and sum(abs(a-b)>24 for a,b in zip(pixels[::113],before[::113]))<W*H*3/113*.12
wait_frame("09-unlocked",restored,10)
print("PASS authenticated return to the original compositor, desktop and active session",flush=True)

click(739,828)
save("10-settings",frame())
click(720,284)
settings=save("11-night",frame())
click(976,374)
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
    chord("ctrl","q")
    deadline=time.monotonic()+35
    while time.monotonic()<deadline:
        if guest(vm["GREETER_HEALTH"],optional=True) and not guest("pgrep -xu tandem tandem-os",optional=True):
            break
        time.sleep(.5)
    else:
        raise SystemExit("FAIL logout did not return to the Wayland greeter")
    fresh=sign_in("b")
    require(all(old!=new for old,new in zip(original.split(),fresh.split())),
            "expected a fresh login, compositor and desktop after logout")
    guest("grep -Fxq 'appearance=dark' /home/tandem/.config/tandem/desktop.ini")
    save("15-returned",frame())
    print("PASS logout, second interactive login and persisted desktop preference",flush=True)
del fixture
PY
