#!/bin/bash
# Boot the real user-mode NIC in a new, loopback-only network namespace.
# No host route, forwarded port, user overlay or login credential is used.
set -euo pipefail
umask 077
ulimit -c 0
cd -- "$(dirname "$0")/.."
[[ $# == 2 && $1 =~ ^/mnt/h/tandem-linux/vm-login/debian13-[0-9]{8}-[0-9]{6}-[A-Za-z0-9]{6}/tandem\.qcow2$ &&
   $2 =~ ^[A-Fa-f0-9]{64}$ ]] || { echo 'Usage: sudo bash tests/lab-network.sh DISK SHA256' >&2; exit 2; }
if [[ $EUID == 0 ]];then
    uid=${TANDEM_DEV_UID:-1000}
    [[ $uid =~ ^[1-9][0-9]*$ && -c /dev/kvm ]]
    gid=$(id -g "$uid")
    # Only the optional public card fixture passes private, connected Unix
    # descriptors. The normal two-boot check never opens an external socket.
    channels=${TANDEM_CARD_CHANNELS:-}
    [[ -z $channels || $channels =~ ^[3-9],[3-9]$ ]] || exit 2
    exec unshare --net bash -ec '
        [[ $(readlink /proc/self/ns/net) != "$(readlink /proc/1/ns/net)" ]]
        [[ $(ip -o link show | cut -d: -f2) == " lo" ]]
        ip link set dev lo up
        exec setpriv --reuid "$1" --regid "$2" --groups "$2,$(stat -c %g /dev/kvm)" --no-new-privs \
            env -i PATH=/usr/sbin:/usr/bin:/sbin:/bin PYTHONDONTWRITEBYTECODE=1 TANDEM_CARD_CHANNELS="$5" \
            bash tests/lab-network.sh "$3" "$4"
    ' -- "$uid" "$gid" "$1" "$2" "$channels"
fi
[[ -w /dev/kvm && $(ip -o link show | cut -d: -f2) == " lo" && -z $(ip route show) &&
   -z $(ip -6 route show default) && $(realpath -e "$1") == "$1" ]]
mountpoint -q /mnt/h
export TANDEM_VM_LOGIN=sddm TANDEM_VM_GPU=0 TANDEM_VM_NETWORK=none TANDEM_VM_AUDIO=none
export TANDEM_VM_RAM=3072 TANDEM_IMAGE=$1 TANDEM_EXEC_TIMEOUT=35
digest=${2,,}
verify(){ printf '%s  %s\n' "$digest" "$TANDEM_IMAGE" | sha256sum --check --status; }
verify
qemu-img info -f qcow2 --output=json "$1" | python3 -IB -c '
import sys,json
disk=json.load(sys.stdin)
if disk["format"]!="qcow2" or "backing-filename" in disk: raise SystemExit("Expected a standalone base")
'
folder=${1%/*}
build=${folder##*/}
home=$(mktemp -d /tmp/td-nic-XXXXXXXX)
export HOME=$home
state=$HOME/.local/state/tandem-vm-login-$build
export TANDEM_VM_STATE_DIR=$state
ctl(){ bash vm.sh "$@"; }
finish(){
    local status=$? run
    trap - EXIT
    trap '' INT TERM HUP
    [[ $home =~ ^/tmp/td-nic-[A-Za-z0-9]{8}$ && $(stat -c %u:%a "$home") == "$EUID:700" ]] || exit 1
    if [[ ! -e $state/path && ! -L $state/path ]];then
        for d in "$state" "$home/.local/state" "$home/.local" "$home"; do
            if [[ -d $d && $(realpath -e "$d") == "$d" ]];then
                rmdir -- "$d" || { echo "Incomplete launch, retained $d" >&2; exit 1; }
            fi
        done
        echo "Launch did not publish a run path in $folder" >&2
        exit 1
    fi
    [[ $(realpath -e "$state") == "$state" && -f $state/path && ! -L $state/path ]] || exit 1
    run=$(cat "$state/path")
    [[ ${run%/*} == "$folder" && ${run##*/} =~ ^run-[0-9]{8}-[0-9]{6}-[A-Za-z0-9]{6}$ &&
       $(realpath -e "$run") == "$run" ]] || exit 1
    ctl stop || { echo "Shutdown incomplete, private state retained at $state" >&2; exit 1; }
    for f in "$run/session.qcow2" "$run/serial.log" "$state/path" "$state/viewer.lock"; do
        if [[ -f $f && ! -L $f ]]; then unlink "$f"; fi
    done
    rmdir "$run" "$state" "$home/.local/state" "$home/.local" "$home"
    verify
    echo 'PASS private overlay removed, factory SHA-256 unchanged'
    exit "$status"
}
trap finish EXIT
trap 'exit 130' INT TERM HUP
ctl start --login-online "$build" ""
ctl info --require-user-ipv4
ctl check
python3 -IB - "$state" qa-private-network <<'PY'
import runpy, socket, threading
from http.server import BaseHTTPRequestHandler, HTTPServer
execute=runpy.run_path("vm.py")["execute"]
assert [name for _,name in socket.if_nameindex()]==["lo"]
class Page(BaseHTTPRequestHandler):
    timeout=3
    def log_message(self,*args):
        pass
    def do_GET(self):
        if self.path!="/maple" or self.client_address[0]!="127.0.0.1":
            return
        self.send_response_only(200)
        self.send_header("Content-Length","5")
        self.end_headers()
        self.wfile.write(b"MAPLE")
        self.server.seen=True
with HTTPServer(("127.0.0.1",0),Page) as httpd:
    httpd.seen=False
    worker=threading.Thread(target=httpd.serve_forever,daemon=True)
    worker.start()
    result=execute(["/bin/bash","-ec",r"""
        test "$(hostname)" = tandem-vm
        systemctl is-active --quiet NetworkManager.service
        for i in {1..60}; do
            ip -4 route show default |grep -q '^default via 10\.0\.2\.2 ' && break
            sleep .2
        done
        ip -4 route show default |grep -q '^default via 10\.0\.2\.2 '
        ip -4 -o addr | grep -q ' inet 10\.0\.2\..*/24 .*dynamic'
        test "$(curl -q -fsS --noproxy '*' --max-time 5 "http://10.0.2.2:$1/maple")" = MAPLE
    ""","guest",str(httpd.server_port)],user=False)
    httpd.shutdown()
    worker.join(3)
    if result[0] or not httpd.seen:
        raise SystemExit("Guest DHCP, default route or local-only test page failed")
print("PASS isolated IPv4 DHCP, network manager, route and synthetic HTTP response")
PY
cards_status=0
if [[ -n ${TANDEM_CARD_CHANNELS:-} ]];then
    python3 -IB tests/lab-public-cards.py --guest "$state" || cards_status=$?
fi
ctl stop
ctl resume-headless
ctl info --require-none
ctl check
python3 -IB - "$state" qa-private-network <<'PY'
import runpy
execute=runpy.run_path("vm.py")["execute"]
code,_,_=execute(["/bin/bash","-ec",'test "$(ls /sys/class/net)" = lo && test -z "$(ip route show default)"'],user=False)
if code: raise SystemExit("Network persisted on ordinary reboot")
print("PASS ordinary resume has loopback only")
PY
exit "$cards_status"
