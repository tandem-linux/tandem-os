#!/bin/bash
# Dedicated SDDM experience. Never inherit the caller's active disk, display
# mode or state. Only launch.sh grants the KVM group for the VM process.
set -euo pipefail
cd -- "$(dirname -- "$0")"
edition=login
gpu=0
if [[ ${1:-} == gpu ]]; then
    edition=login-gpu
    gpu=1
    shift
fi
image=debian13-[0-9]{8}-[0-9]{6}-[A-Za-z0-9]{6}
build=
if [[ ${1:-} == build ]]; then
    build=${2:-}
    (export LC_ALL=C; [[ $build =~ ^$image$ ]]) || { echo 'Invalid login build ID.' >&2; exit 2; }
    edition=$edition-$build
    shift 2
fi
[[ $EUID == 0 && $# == 1 ]] || exit 2
case $1 in
    open-online) [[ -n $build ]] || { echo 'open-online requires an explicit build ID.' >&2; exit 2; } ;;
    open|view|start|info|check|logs|wake|stop) ;;
    *) echo 'Usage: bash login.sh [gpu] [build ID] {open|view|start|info|check|logs|wake|stop} or bash login.sh [gpu] build ID open-online' >&2; exit 2 ;;
esac
uid=${TANDEM_DEV_UID:-1000}
[[ $uid =~ ^[1-9][0-9]*$ ]]
home=$(getent passwd "$uid" | cut -d: -f6)
[[ $home == /* && -d $home ]]
export TANDEM_BUILD_DIR=/var/tmp/tandem-login-build
export TANDEM_VM_DIR=/mnt/h/tandem-linux/vm-login
export TANDEM_VM_STATE_DIR="$home/.local/state/tandem-vm-$edition"
export TANDEM_VM_LOGIN=sddm
export TANDEM_VM_GPU=$gpu TANDEM_VM_NETWORK=none TANDEM_VM_AUDIO=auto TANDEM_VM_RAM=3072
unset TANDEM_IMAGE
state=$TANDEM_VM_STATE_DIR
die() { echo "$1" >&2; exit 1; }
if [[ -n $build ]]; then
    # Linux sockaddr_un.sun_path includes a trailing NUL. Never truncate IDs.
    (( $(printf %s "$state/video.sock" | wc -c) < 108 )) || die 'Login VM socket path is too long.'
fi
[[ ! -L $state && ! -L $state/qmp.sock && ! -L $state/qga.sock && ! -L $state/path &&
   ! -L $state/video.sock && ! -L $state/pause.sock && ! -L $state/pause.json && ! -L $state/viewer.lock ]] ||
    die 'Unexpected login VM state links.'
if [[ -e $state ]]; then
    [[ -d $state && $(stat -c %u:%a "$state") == "$uid:700" &&
       $(realpath -e "$state") == "$state" ]] || die 'Expected a private login VM state directory.'
fi
read_session() {
    [[ -f $state/path && ! -L $state/path && $(stat -c %u "$state/path") == "$uid" ]] ||
        die 'Invalid login session marker.'
    folder=$(cat "$state/path")
    [[ $folder =~ ^$TANDEM_VM_DIR/$image/run-[0-9]{8}-[0-9]{6}-[A-Za-z0-9]{6}$ &&
       ( -z $build || ${folder%/*} == "$TANDEM_VM_DIR/$build" ) ]] ||
        die 'Login session belongs to a different build. Refusing to replace it.'
}
if [[ -S $state/qmp.sock && ( -n $build || $1 == wake || $1 == stop ) ]]; then read_session; fi
case $1 in
    info|check|logs|wake|stop|view)
        [[ -S $state/qmp.sock ]] || die 'No login VM monitor. Use open to launch it.'
        action=$1
        if [[ $action == view ]]; then action=info; fi
        exec bash launch.sh "$uid" "$action" ;;
esac
# Serialize the initial path decision too. vm.sh takes its own per-VM lock.
umask 077
exec 8>>"/run/tandem-vm-$edition-$uid.lock"
flock -n 8 || die 'Another login VM launch is in progress.'
launch() { bash launch.sh "$uid" "$@" 8<&-; }
if [[ -S $state/qmp.sock ]]; then
    [[ $1 == open ]] || die 'VM already running. Use view, or stop it before changing network mode.'
    launch info --require-none
    exit
fi
mountpoint -q /mnt/h || die 'Mount the H drive before starting the login VM.'
[[ $(realpath -e "$TANDEM_VM_DIR") == "$TANDEM_VM_DIR" ]] || die 'Invalid login VM disk directory.'
folder=
if [[ -e $state/path || -L $state/path ]]; then
    [[ $1 == open || $1 == open-online ]] || die 'A login session already exists. Use open to resume it.'
    read_session
    [[ -f $folder/session.qcow2 && $(realpath -e "$folder/session.qcow2") == "$folder/session.qcow2" ]] ||
        die 'Invalid login session disk. Refusing to replace it.'
fi
if [[ -z $folder || -n $build ]]; then
    [[ -d $TANDEM_BUILD_DIR && ! -L $TANDEM_BUILD_DIR &&
       $(stat -c %u:%a "$TANDEM_BUILD_DIR") == 0:700 ]] || die 'Missing private login image build.'
fi
if [[ -n $build ]]; then
    # Never follow "current" for an explicit build. The H-drive manifest
    # cannot establish trust by itself, even for an existing write layer.
    unlock=$TANDEM_BUILD_DIR/$build.unlock
    [[ -f $unlock && -s $unlock && ! -L $unlock && $(stat -c %u:%a "$unlock") == 0:600 ]] ||
        die 'Missing private login credentials for this build.'
    record=$TANDEM_BUILD_DIR/$build.sha256
    [[ -f $record && ! -L $record && $(stat -c %u:%a "$record") == 0:600 ]] ||
        die 'No trusted local record for this login image.'
    IFS= read -r digest <"$record" || die 'Invalid local login build record.'
    [[ $digest =~ ^[0-9a-f]{64}'  tandem.qcow2'$ ]] &&
        cmp -s "$record" <(printf '%s\n' "$digest") || die 'Invalid local login build record.'
    TANDEM_IMAGE=$TANDEM_VM_DIR/$build/tandem.qcow2
    # Read user-writable metadata and inspect qcow2 headers without privilege.
    setpriv --reuid "$uid" --regid "$(id -g "$uid")" --clear-groups --no-new-privs \
        python3 -IB - "$TANDEM_IMAGE" "$digest" "$folder" "$gpu" <<'PY'
import json
from pathlib import Path
import re
import subprocess
import sys

base, trusted, session, gpu = sys.argv[1:]
directory = Path(base).parent
files = ["tandem.qcow2", "SHA256SUMS", "login.sha256"]
if gpu == "1":
    files.append("login-gpu.sha256")
for name in files:
    path = directory / name
    if not path.is_file() or path.resolve() != path or not path.stat().st_size:
        sys.exit("Missing or invalid login image file: " + name)
with (directory / "SHA256SUMS").open("rb") as sums:
    manifest = sums.read(512)
if not re.fullmatch(re.escape(trusted.encode()) + rb"\n[0-9a-f]{64}  tandem-desktop-vm\.deb\n", manifest):
    sys.exit("Login image manifest does not match the local build.")
if session:
    overlay = Path(session) / "session.qcow2"
    data = json.loads(subprocess.check_output(["qemu-img", "info", "-f", "qcow2", "--output=json", overlay]))
    if data.get("backing-filename") != base or data.get("backing-filename-format") != "qcow2":
        sys.exit("Login write layer belongs to another image.")
if subprocess.run(["sha256sum", "--check", "--status", "-"], cwd=directory,
                  input=(trusted + "\n").encode()).returncode:
    sys.exit("Login image SHA-256 verification failed.")
PY
elif [[ -z $folder ]]; then
    TANDEM_IMAGE=$(realpath -e "$TANDEM_BUILD_DIR/current/tandem.qcow2")
    [[ $TANDEM_IMAGE =~ ^$TANDEM_VM_DIR/$image/tandem\.qcow2$ && -f $TANDEM_IMAGE ]] ||
        die 'Expected an independent login image on the H drive.'
    if (( gpu )); then
        manifest=${TANDEM_IMAGE%/*}/login-gpu.sha256
        [[ -f $manifest && -s $manifest && ! -L $manifest ]] ||
            die 'This login image lacks the GPU login display. Build a GPU-capable login image first.'
    fi
fi
if [[ -n $folder ]]; then
    action=resume-headless
else
    export TANDEM_IMAGE
    action=start
fi
# Never export an online mode or save it with the overlay. launch.sh passes
# the explicit target through to vm.sh after dropping privileges.
if [[ $1 == open-online ]]; then
    echo '本次启动允许虚拟机访问局域网和互联网。未设置端口转发。关闭查看器不会断网，请用 stop 关机。' >&2
    launch "$action" --login-online "$build" "$folder"
    launch info --require-user-ipv4 || die '未能核验联网模式。虚拟机可能仍在运行，请用同一构建 ID 执行 stop。'
else
    launch "$action"
    launch info --require-none
fi
