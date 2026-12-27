#!/bin/bash
# Dedicated SDDM experience. Only launch.sh resolves the KVM group and drops
# privileges. Never inherit the caller's active disk, display mode or state.
set -euo pipefail
cd -- "$(dirname -- "$0")"
edition=login
gpu=0
if [[ ${1:-} == gpu ]]; then
    edition=login-gpu
    gpu=1
    shift
fi
[[ $EUID == 0 && $# == 1 ]] || exit 2
case $1 in
    open|view|start|info|check|logs|stop) ;;
    *) echo 'Usage: bash login.sh [gpu] {open|view|start|info|check|logs|stop}' >&2; exit 2 ;;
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
[[ ! -L $state && ! -L $state/qmp.sock && ! -L $state/qga.sock && ! -L $state/path &&
   ! -L $state/video.sock && ! -L $state/viewer.lock ]] ||
    die 'Unexpected login VM state links.'
if [[ -e $state ]]; then
    [[ -d $state && $(stat -c %u:%a "$state") == "$uid:700" &&
       $(realpath -e "$state") == "$state" ]] || die 'Expected a private login VM state directory.'
fi
case $1 in
    info|check|logs|stop|view)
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
    [[ $1 == open ]] || die 'The login VM is already running.'
    launch info
    exit
fi
mountpoint -q /mnt/h || die 'Mount the H drive before starting the login VM.'
[[ $(realpath -e "$TANDEM_VM_DIR") == "$TANDEM_VM_DIR" ]] || die 'Invalid login VM disk directory.'
image=debian13-[0-9]{8}-[0-9]{6}-[[:alnum:]]{6}
if [[ -e $state/path || -L $state/path ]]; then
    [[ $1 == open ]] || die 'A login session already exists. Use open to resume it.'
    [[ -f $state/path && ! -L $state/path && $(stat -c %u "$state/path") == "$uid" ]] ||
        die 'Invalid login session marker.'
    folder=$(cat "$state/path")
    [[ $folder =~ ^$TANDEM_VM_DIR/$image/run-[0-9]{8}-[0-9]{6}-[[:alnum:]]{6}$ &&
       -f $folder/session.qcow2 && $(realpath -e "$folder/session.qcow2") == "$folder/session.qcow2" ]] ||
        die 'Invalid login session disk. Refusing to replace it.'
    launch resume-headless
else
    [[ -d $TANDEM_BUILD_DIR && ! -L $TANDEM_BUILD_DIR &&
       $(stat -c %u:%a "$TANDEM_BUILD_DIR") == 0:700 ]] || die 'Missing private login image build.'
    TANDEM_IMAGE=$(realpath -e "$TANDEM_BUILD_DIR/current/tandem.qcow2")
    [[ $TANDEM_IMAGE =~ ^$TANDEM_VM_DIR/$image/tandem\.qcow2$ && -f $TANDEM_IMAGE ]] ||
        die 'Expected an independent login image on the H drive.'
    if (( gpu )); then
        manifest=${TANDEM_IMAGE%/*}/login-gpu.sha256
        [[ -f $manifest && -s $manifest && ! -L $manifest ]] ||
            die 'This login image lacks the GPU login display. Build a GPU-capable login image first.'
    fi
    export TANDEM_IMAGE
    launch start
fi
# The monitor can serve frames and input before PAM starts a user session.
launch info
