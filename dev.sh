#!/bin/bash
# Development candidates only. Never use the interactive launcher or its state.
set -euo pipefail
cd -- "$(dirname "$0")"
[[ $EUID == 0 ]] || { echo "Run dev.sh as root in Ubuntu WSL." >&2; exit 2; }
export TANDEM_BUILD_DIR=/var/tmp/tandem-distro-dev
export TANDEM_VM_DIR=/mnt/h/tandem-linux/vm-dev
export TANDEM_PINYIN=${TANDEM_PINYIN:-1}
export TANDEM_GL_TOOLS=${TANDEM_GL_TOOLS:-1}
export TANDEM_INPUT_CHECKS=${TANDEM_INPUT_CHECKS:-1}
unset TANDEM_IMAGE TANDEM_VM_STATE_DIR TANDEM_VM_GPU
work=$TANDEM_BUILD_DIR
root=$work/root
case $TANDEM_PINYIN in 0|1) ;; *) exit 2;; esac
[[ ! -L $work && ! -L $root && ! -L $work/run ]] || exit 2
install -d -m700 "$work"
[[ $(realpath -e "$work") == "$work" && $(stat -c %u "$work") == 0 ]]
prepare() {
    # Copy only the chroot. No hardlinks, runtime sockets, passwords, or current link.
    local base=/var/tmp/tandem-distro/root
    [[ ! -e $root && ! -L $root ]] || { echo "Development chroot already exists." >&2; exit 2; }
    [[ -x $base/build/tandem-os/apps/desktop/tandem-os ]]
    grep -q '^13\.' "$base/etc/debian_version"
    if findmnt --raw --noheadings --output TARGET | grep -F "$base/" >/dev/null; then
        echo "Unmount temporary filesystems in the source chroot first." >&2
        exit 2
    fi
    exec 9>"$work/.build.lock"
    flock -n 9 || exit 2
    local staging
    staging=$(mktemp -d "$work/clone-XXXXXX")
    cp -a --reflink=auto --one-file-system "$base/." "$staging/"
    [[ ! $base/etc/passwd -ef $staging/etc/passwd ]]
    chroot "$staging" dpkg --audit
    mv -T "$staging" "$root"
    echo "Independent Debian $(cat "$root/etc/debian_version") chroot: $root"
}
storage() {
    mountpoint -q /mnt/h || { echo 'Mount the H drive first.' >&2; exit 2; }
    [[ ! -L $TANDEM_VM_DIR ]]
    mkdir -p "$TANDEM_VM_DIR"
    [[ $(realpath -e "$TANDEM_VM_DIR") == "$TANDEM_VM_DIR" ]]
}
case ${1:-help} in
    prepare) prepare ;;
    bootstrap|extras|native|refresh) exec bash build.sh "$1" ;;
    image)
        storage
        exec bash build.sh image ;;
    start|check|info|capture|exec|logs|key|click|stop|smoke|task-test|pinyin-test)
        storage
        uid=${TANDEM_DEV_UID:-1000}
        [[ $uid =~ ^[1-9][0-9]*$ ]]
        home=$(getent passwd "$uid" | cut -d: -f6)
        [[ $home == /* && -d $home ]]
        TANDEM_IMAGE=$(realpath -e "$work/current/tandem.qcow2")
        [[ $TANDEM_IMAGE == "$TANDEM_VM_DIR"/debian13-*/tandem.qcow2 ]]
        export TANDEM_IMAGE TANDEM_VM_STATE_DIR="$home/.local/state/tandem-vm-dev"
        [[ ! -L $TANDEM_VM_STATE_DIR ]]
        exec bash launch.sh "$uid" "$@" ;;
    *) echo 'Usage: bash dev.sh {prepare|bootstrap|extras|native|refresh|image|start|check|info|capture|exec|logs|key|click|stop|smoke|task-test|pinyin-test}' >&2; exit 2 ;;
esac
