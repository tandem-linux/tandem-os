#!/bin/bash
# This launcher has its own sockets and overlays, independent of vm.sh and dev.sh.
set -euo pipefail
cd -- "$(dirname "$0")"
[[ $EUID == 0 ]] || { echo "Run gpu.sh as root in Ubuntu WSL." >&2; exit 2; }
case ${1:-help} in
    start-isolated|resume-isolated)
        # Explicit per-boot local DHCP. Resuming normally returns to no NIC.
        [[ $# == 1 && ${TANDEM_GPU_EDITION:-} =~ ^(preview|demo)$ ]] || exit 2
        export TANDEM_VM_NETWORK=isolated
        if [[ $1 == start-isolated ]]; then set -- start; else set -- resume-headless; fi
        ;;
    start|open-headless|resume-headless|info|stop|check|capture|exec|logs|key|click|pinyin-test|task-test|stage-upgrade|rollback|select-upgrade|history|verify-desktop) ;;
    resume) shift; set -- resume-headless "$@" ;;
    renderer) set -- exec env QT_QPA_PLATFORM=wayland tandem-gl-probe ;;
    *) echo 'Usage: bash gpu.sh {start|start-isolated|resume|resume-isolated|info|stop|check|renderer|capture|exec|logs|key|click|pinyin-test|task-test|stage-upgrade ABSOLUTE.deb SHA256|rollback [number]|select-upgrade NUMBER before|after|history|verify-desktop}' >&2; exit 2 ;;
esac
uid=${TANDEM_DEV_UID:-1000}
[[ $uid =~ ^[1-9][0-9]*$ ]]
home=$(getent passwd "$uid" | cut -d: -f6)
[[ $home == /* && -d $home ]]
case ${TANDEM_GPU_EDITION:-dev} in
    dev)
        export TANDEM_BUILD_DIR=/var/tmp/tandem-distro-dev
        export TANDEM_VM_DIR=/mnt/h/tandem-linux/vm-dev
        export TANDEM_VM_STATE_DIR="$home/.local/state/tandem-vm-gpu"
        ;;
    inbox)
        export TANDEM_BUILD_DIR=/var/tmp/tandem-lab-build
        export TANDEM_VM_DIR=/mnt/h/tandem-linux/vm-inbox
        export TANDEM_VM_STATE_DIR="$home/.local/state/tandem-vm-inbox"
        ;;
    demo)
        # Current preview image, separate session. Never replace the regular
        # preview's overlay or its upgrade history when showing a new build.
        export TANDEM_BUILD_DIR=/var/tmp/tandem-preview-build
        export TANDEM_VM_DIR=/mnt/h/tandem-linux/vm-preview
        export TANDEM_VM_STATE_DIR="$home/.local/state/tandem-vm-demo"
        export TANDEM_VM_RAM=2560
        ;;
    rename|preview)
        export TANDEM_BUILD_DIR="/var/tmp/tandem-$TANDEM_GPU_EDITION-build"
        export TANDEM_VM_DIR="/mnt/h/tandem-linux/vm-$TANDEM_GPU_EDITION"
        export TANDEM_VM_STATE_DIR="$home/.local/state/tandem-vm-$TANDEM_GPU_EDITION"
        ;;
    *) echo 'Unknown GPU image edition.' >&2; exit 2 ;;
esac
export TANDEM_VM_GPU=1
case ${TANDEM_GPU_EDITION:-dev} in
    preview|demo) export TANDEM_VM_AUDIO=${TANDEM_VM_AUDIO:-auto} ;;
esac
mountpoint -q /mnt/h
[[ ! -L $TANDEM_VM_STATE_DIR && ! -L $TANDEM_BUILD_DIR ]]
if [[ $1 == info && ! -S $TANDEM_VM_STATE_DIR/qmp.sock ]]; then
    echo "No GPU VM is running." >&2
    exit 1
fi
if [[ $1 == start || $1 == pinyin-test || $1 == task-test ||
      ( $1 == open-headless && ! -e $TANDEM_VM_STATE_DIR/upgrades.json ) ]]; then
    TANDEM_IMAGE=$(realpath -e "$TANDEM_BUILD_DIR/current/tandem.qcow2")
    [[ $TANDEM_IMAGE == "$TANDEM_VM_DIR"/debian13-*/tandem.qcow2 ]]
    export TANDEM_IMAGE
fi
exec bash launch.sh "$uid" "$@"
