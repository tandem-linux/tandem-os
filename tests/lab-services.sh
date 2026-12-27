#!/bin/bash
# Only a new Debian test overlay. Tones are restricted to the private WAV backend.
set -euo pipefail
umask 077
ulimit -c 0
cd -- "$(dirname -- "$0")/.."
if [[ $# -lt 2 || $# -gt 3 || ! $1 =~ ^/mnt/h/tandem-linux/vm-preview/debian13-[[:alnum:]_-]+/tandem\.qcow2$ ||
      ! $2 =~ ^[[:xdigit:]]{64}$ || ! ${3:-none} =~ ^(none|isolated|wslg)$ ]]; then
    echo 'Usage: bash tests/lab-services.sh /mnt/h/tandem-linux/vm-preview/debian13-.../tandem.qcow2 SHA256 [isolated|none|wslg]' >&2
    exit 2
fi
if (( EUID == 0 )); then
    uid=${TANDEM_DEV_UID:-1000}
    [[ $uid =~ ^[1-9][0-9]*$ && -c /dev/kvm ]]
    IFS=: read -r login _ _ gid _ home _ < <(getent passwd "$uid")
    [[ $home == /* && -d $home ]]
    exec setpriv --reuid "$uid" --regid "$gid" --groups "$gid,$(stat -c %g /dev/kvm)" --no-new-privs \
        env HOME="$home" USER="$login" LOGNAME="$login" XDG_RUNTIME_DIR="/run/user/$uid" \
        bash tests/lab-services.sh "$@"
fi
image=$1 expected=${2,,} mode=${3:-none}
network=$mode
mountpoint -q /mnt/h
[[ -w /dev/kvm && -f $image && $(realpath -e "$image") == "$image" ]]
if [[ $mode == wslg ]]; then
    network=none
    export PULSE_SERVER=unix:/mnt/wslg/PulseServer PULSE_NO_AUTOSPAWN=1
    pactl=${TANDEM_TEST_PACTL:-$(command -v pactl || true)}
    [[ -S /mnt/wslg/PulseServer && $pactl == /* && -x $pactl ]] ||
        { echo 'WSLg and host pactl with JSON support required' >&2; exit 2; }
    manifest=$(dirname "$image")/packages.tsv
    [[ -f $manifest && ! -L $manifest ]]
fi
export TANDEM_VM_NETWORK="$network"
verify() { local hash; hash=$(sha256sum < "$image"); [[ ${hash%% *} == "$expected" ]]; }
verify || { echo 'Factory SHA-256 mismatch' >&2; exit 1; }
qemu-img info --output=json -f qcow2 "$image" | python3 -IB -c '
import json, sys
i=json.load(sys.stdin)
assert i["format"]=="qcow2" and "backing-filename" not in i and "data-file" not in i["format-specific"]["data"]'

lab=/mnt/h/tandem-linux/vm-tests
mkdir -p "$lab"
[[ $(realpath -e "$lab") == "$lab" ]]
evidence=$(mktemp -d "$lab/services-$mode-$(date +%Y%m%d-%H%M%S)-XXXXXXXX")
exec > >(tee "$evidence/lab.log") 2>&1
printf 'Evidence: %s\nNetwork: %s\n' "$evidence" "$network"
printf '%s  %s\n' "$expected" "$image" | tee "$evidence/verified-image.txt"
state=$(mktemp -d /tmp/tandem-qa-services-XXXXXXXX)
run=$state/run wav=$state/guest-output.wav
mkdir "$run"
printf '%s\n' "$run" >"$state/path"
export TANDEM_VM_STATE_DIR="$state" TANDEM_BUILD_DIR="$state" TANDEM_VM_DIR="$run" TANDEM_IMAGE="$image"
export TANDEM_VM_GPU=0 TANDEM_TCG=0 TANDEM_VM_RAM=3072 TANDEM_BOOT_TIMEOUT=150 TANDEM_EXEC_TIMEOUT=50
export TANDEM_VM_AUDIO=wav PYTHONDONTWRITEBYTECODE=1
ctl() {
    [[ $state == /tmp/tandem-qa-services-???????? && -O $state && ! -L $state &&
       $TANDEM_VM_STATE_DIR == "$state" && $(cat "$state/path") == "$run" ]] || return 2
    bash vm.sh "$@"
}
cleanup() {
    local rc=$?
    trap - EXIT
    trap '' INT TERM HUP
    if [[ -e $state/qemu.pid || -S $state/qmp.sock || -S $state/qga.sock ]]; then ctl stop || exit 1; fi
    [[ ! -e $state/qemu.pid && ! -e $state/qmp.sock && ! -e $state/qga.sock ]] || exit 1
    for f in "$run"/desktop-*.png "$wav" "$run/session.qcow2" "$run/serial.log" "$state/path" "$state/packages.tsv"; do
        if [[ -f $f && ! -L $f ]]; then unlink "$f"; fi
    done
    rmdir "$run" "$state"
    verify || { echo 'Factory SHA-256 changed' >&2; exit 1; }
    echo 'PASS disposable files removed, factory SHA-256 unchanged'
    if (( rc == 0 )); then
        local files=(verified-image.txt overlay.json)
        if [[ $mode != wslg ]]; then files+=(pcm.tsv); fi
        (cd "$evidence" && sha256sum *.png "${files[@]}" > SHA256SUMS)
        echo "PASS $mode service checks. Evidence: $evidence"
    else
        echo "FAIL service checks (exit $rc). Partial evidence: $evidence" >&2
    fi
    exit "$rc"
}
trap cleanup EXIT
trap 'exit 130' INT TERM HUP
qemu-img create -q -f qcow2 -F qcow2 -b "$image" "$run/session.qcow2"
qemu-img info --output=json -f qcow2 "$run/session.qcow2" >"$evidence/overlay.json"
if [[ $mode == wslg ]]; then
    # Reproduce the preview launcher layout, without using its writable layer.
    install -m600 "$manifest" "$state/packages.tsv"
    export TANDEM_VM_AUDIO=auto TANDEM_VM_GPU=1 TANDEM_VM_RAM=2560
fi
ctl resume-headless
ctl check
python3 -IB - "$state" "$network" "$mode" <<'PY'
from pathlib import Path
import sys
state=Path(sys.argv[1])
pid=int((state/"qemu.pid").read_text())
args=Path(f"/proc/{pid}/cmdline").read_bytes().decode().split("\0")
def flags(flag):
    return [v for k,v in zip(args,args[1:]) if k==flag]
assert flags("-accel")==["kvm"] and flags("-drive")[0].startswith(f"file={state}/run/session.qcow2,")
audio=flags("-audiodev")
if sys.argv[3]=="wslg":
    assert audio==["pa,id=tdsound,server=unix:/mnt/wslg/PulseServer"]
else:
    assert len(audio)==1 and audio[0].startswith("wav,") and f"path={state}/guest-output.wav" in audio[0].split(",")
cards=[d.split(",")[0] for d in flags("-device")]
assert "hda-output" in cards and ("intel-hda" in cards or "ich9-intel-hda" in cards)
assert not {"hda-duplex","hda-micro"} & set(cards)
network=flags("-nic")+flags("-netdev")
assert network==["none"] if sys.argv[2]=="none" else (
    len(network)==1 and network[0].startswith("user,") and "restrict=on" in network[0].split(","))
print("PASS private KVM, HDA output only, backend:",audio[0].split(",")[0],"network:",sys.argv[2])
PY

echo 'Checking guest services and offline network state'
ctl exec bash -euc '
    export LC_ALL=C
    echo "NetworkManager version"
    busctl --system get-property org.freedesktop.NetworkManager /org/freedesktop/NetworkManager org.freedesktop.NetworkManager Version
    nmcli -t -f DEVICE,TYPE,STATE device status
    if [[ $1 == isolated ]]; then
        for _ in {1..20}; do
            dev=$(nmcli -t -f DEVICE,TYPE,STATE device status | sed -n "s/:ethernet:connected$//p" | head -1)
            [[ -z $dev ]] || break
            sleep .5
        done
        echo "Guest ethernet: $dev"
        [[ -n $dev && $(nmcli -g GENERAL.TYPE device show "$dev") == ethernet ]]
        nmcli -g GENERAL.STATE device show "$dev" | grep "^100"
        nmcli -g DHCP4.OPTION device show "$dev" | tr "|" "\n" | grep dhcp_server_identifier
        ip -4 addr show dev "$dev" scope global | grep "inet "
        echo "PASS active Ethernet DHCP lease"
    else
        ! compgen -G "/sys/class/net/*/device" >/dev/null || exit 1
        echo "PASS no physical or virtual NIC"
    fi
    ip -4 route
    v4=$(ip -4 route show default)
    v6=$(ip -6 route show default)
    [[ -z $v4 && -z $v6 ]] || { echo "Unexpected default route" >&2; exit 1; }
    echo "PASS no IPv4 or IPv6 default route"
    for pkg in bluez systemd-timesyncd rtkit wpasupplicant wireless-regdb; do
        [[ $(dpkg-query -W -f "\${Status}" "$pkg") == "install ok installed" ]]
        dpkg-query -W "$pkg"
    done
    systemctl is-active --quiet bluetooth
    systemctl is-active --quiet wpa_supplicant
    busctl --system call org.bluez / org.freedesktop.DBus.ObjectManager GetManagedObjects >/dev/null
    echo "PASS BlueZ ObjectManager and wpa_supplicant service"
    echo "UPower version, battery power"
    busctl --system get-property org.freedesktop.UPower /org/freedesktop/UPower org.freedesktop.UPower DaemonVersion OnBattery
    echo "timedate1 time zone, CanNTP, NTP, NTPSynchronized"
    busctl --system get-property org.freedesktop.timedate1 /org/freedesktop/timedate1 org.freedesktop.timedate1 Timezone CanNTP NTP NTPSynchronized
    for _ in {1..20}; do
        [[ $(pactl get-default-sink 2>/dev/null || true) == alsa_output.* ]] && break
        sleep .5
    done
' -- "$network"

# The live host path only receives digital zeros. Query streams for this VM
# during playback, without recording or changing host levels.
if [[ $mode == wslg ]]; then
    ctl verify-desktop
    ctl exec bash -ec 'pactl get-default-sink | grep "^alsa_output\."; wpctl get-volume @DEFAULT_AUDIO_SINK@'
    pic=$(ctl capture)
    [[ $pic == "$run"/desktop-*.png && -s $pic && ! -L $pic ]]
    install -m600 "$pic" "$evidence/00-desktop.png"
    ctl exec bash -ec 'head -c 768000 /dev/zero | paplay --raw --rate=48000 --format=s16le --channels=2' &
    sender=$!
    python3 -IB - "$(cat "$state/qemu.pid")" "$pactl" <<'PY'
import json, subprocess, sys, time
def streams(which):
    raw=subprocess.check_output([sys.argv[2],"-f","json","list",which],timeout=3)
    return [s for s in json.loads(raw) if s.get("properties",{}).get("application.process.id")==sys.argv[1]]
time.sleep(.6)
for _ in range(12):
    assert not streams("source-outputs"), "Unexpected QEMU capture stream"
    if any(s.get("corked") is False for s in streams("sink-inputs")):
        break
    time.sleep(.2)
else:
    sys.exit("No active QEMU playback stream")
print("PASS WSLg playback stream for this QEMU PID, no microphone capture")
PY
    wait "$sender"
    echo 'PASS guest digital silence through WSLg'
    exit 0
fi

[[ $TANDEM_VM_AUDIO == wav && -f $wav && ! -L $wav && -O $wav ]]
# One identical, faded 997 Hz diagnostic tone per phase. Raw PCM stays in memory.
probe=$(cat <<'PY'
import array,math,re,subprocess as sp,sys,time
def read(*args):
    return sp.check_output(args,text=True,timeout=5).strip()
volume,mute=map(int,sys.argv[1:])
sink=read("pactl","get-default-sink")
assert sink.startswith("alsa_output.") and "PipeWire" in read("pactl","info"),sink
read("wpctl","set-volume","@DEFAULT_AUDIO_SINK@",f"{volume}%")
read("pactl","set-sink-mute",sink,str(mute))
for _ in range(20):
    time.sleep(.1)
    wp=read("wpctl","get-volume","@DEFAULT_AUDIO_SINK@")
    levels=re.findall(r"(\d+)%",read("pactl","get-sink-volume",sink))
    pa=read("pactl","get-sink-mute",sink)
    if (levels and all(abs(int(v)-volume)<=1 for v in levels)
            and abs(float(wp.split()[1])*100-volume)<=1 and ("MUTED" in wp)==bool(mute)
            and pa==("Mute: yes" if mute else "Mute: no")):
        break
else:
    sys.exit(f"Volume did not settle: {wp}, {levels}, {pa}")
print(sink,wp,levels,pa)
n=86400
pcm=array.array("h",(int(15000*min(1,i/960,(n-i)/960)*math.sin(math.tau*997*i/48000))
                     for i in range(n) for _ in range(2)))
sp.run(["paplay","--raw","--format=s16le","--rate=48000","--channels=2","--device="+sink],
       input=pcm.tobytes(),check=True,timeout=12)
PY
)
echo 'Measuring 50% output, muted output and 85% output through PipeWire'
cuts=("$(stat -c %s "$wav")")
for phase in "50 0" "50 1" "85 0"; do
    ctl exec env LC_ALL=C python3 -IB -c "$probe" $phase
    sleep .65
    cuts+=("$(stat -c %s "$wav")")
done
# All four byte offsets are fixed before the first UI action. Ignore any
# later sounds in the file, whose header QEMU finalizes only at shutdown.
printf 'PCM byte boundaries: %s\n' "${cuts[*]}"
ctl exec bash -ec 'for unit in pipewire pipewire-pulse wireplumber; do systemctl --user is-active --quiet "$unit"; done'
ctl exec systemctl is-active rtkit-daemon
ctl exec busctl --system get-property org.freedesktop.RealtimeKit1 /org/freedesktop/RealtimeKit1 org.freedesktop.RealtimeKit1 MaxRealtimePriority
echo 'PASS PipeWire, WirePlumber and RealtimeKit services active'

shot() {
    local pic
    sleep .6
    pic=$(ctl capture)
    [[ $pic == "$run"/desktop-*.png && -s $pic && ! -L $pic ]]
    python3 -IB -c 'import struct,sys; assert struct.unpack(">II",open(sys.argv[1],"rb").read(24)[16:])==(1440,900)' "$pic"
    install -m600 "$pic" "$evidence/$1.png"
    unlink "$pic"
    echo "Captured $1.png"
}
volume() { ctl exec wpctl get-volume @DEFAULT_AUDIO_SINK@; }
ctl exec wpctl inspect @DEFAULT_AUDIO_SINK@ | grep -E '(^id |node.name|node.description|object.serial|media.class)'
ctl exec wpctl set-volume @DEFAULT_AUDIO_SINK@ 61%
ctl exec wpctl set-mute @DEFAULT_AUDIO_SINK@ 0
sleep 2
shot 00-desktop
ctl click 1327 19
sleep 2
shot 01-control
[[ $(volume) == "Volume: 0.61" ]]
ctl click 1222 307
sleep 1.2
shot 02-slider
result=$(volume)
echo "Control center slider readback: $result"
[[ $result =~ ^Volume:\ 0\.(3[5-9]|4[01])$ ]]
ctl click 1067 307
sleep 1
shot 03-mute
muted=$(volume)
echo "Mute readback: $muted"
[[ $muted == "$result [MUTED]" ]]
ctl click 1067 307
sleep 1
[[ $(volume) == "$result" ]]
shot 03b-unmute
ctl exec wpctl set-volume @DEFAULT_AUDIO_SINK@ 72%
sleep 2.7
shot 04-external
[[ $(volume) == "Volume: 0.72" ]]
ctl key esc
sleep .5
ctl click 740 830
shot 05-devices
python3 -IB - "$state" <<'PY'
import runpy,sys,time
sys.argv=["vm.py",sys.argv[1],"qa-controls"]
qmp=runpy.run_path("vm.py")["Channel"]("qmp")
qmp.call("input-send-event",events=[
    {"type":"abs","data":{"axis":"x","value":round(718*32767/1439)}},
    {"type":"abs","data":{"axis":"y","value":round(505*32767/899)}}])
time.sleep(.2)
for _ in range(5):
    qmp.call("input-send-event",events=[
        {"type":"btn","data":{"button":"wheel-down","down":down}} for down in (True,False)])
    time.sleep(.13)
PY
sleep .8
shot 06-audio-power
echo 'PASS control-center slider, mute, unmute, external volume and settings'

ctl stop
python3 -IB - "$wav" "$evidence/pcm.tsv" "${cuts[@]}" <<'PY'
import array,math,os,sys,wave
path=sys.argv[1]
with wave.open(path,"rb") as w:
    rate,ch=w.getframerate(),w.getnchannels()
    assert w.getsampwidth()==2 and ch in (1,2) and 32000<=rate<=96000
    raw=w.readframes(w.getnframes())
header=os.path.getsize(path)-len(raw)
cuts=[max(0,(int(p)-header)//(ch*2)) for p in sys.argv[3:]]
print(f"WAV: {rate} Hz, {ch} channels, signed 16-bit PCM")
report=open(sys.argv[2],"x",encoding="utf-8")
print("phase","rate","channels","start_frame","end_frame","peak","max_rms","tone_blocks",sep="\t",file=report)
pcm=array.array("h",raw)
peaks=[]
for mode,start,end in zip(("50%","muted","85%"),cuts,cuts[1:]):
    assert end-start>rate*1.25 and end*ch<=len(pcm),mode+" missing measured audio"
    measured=pcm[(start+rate//8)*ch:(end-rate//8)*ch]
    samples=measured[::ch]
    size=rate//10
    blocks=[samples[i:i+size] for i in range(0,len(samples)-size+1,size)]
    rms=[math.sqrt(sum(x*x for x in b)/size) for b in blocks]
    tones=sum(v>100 and 190<=sum(a<0<=b or b<0<=a for a,b in zip(buf,buf[1:]))<=208
              for v,buf in zip(rms,blocks))
    print(f"{mode}: {len(samples)/rate:.2f}s, max 100ms RMS {max(rms):.1f}, 997Hz blocks {tones}")
    print(mode,rate,ch,start,end,max(map(abs,measured)),f"{max(rms):.2f}",tones,sep="\t",file=report)
    assert (max(rms)<8 and max(map(abs,measured))<80) if mode=="muted" else tones>=8
    peaks.append(max(rms))
report.close()
assert peaks[2]>peaks[0]*1.1,"higher volume did not increase output"
print("PASS PipeWire to HDA to WAV: audible signal, measured silence, louder signal")
PY
