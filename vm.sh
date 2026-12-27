#!/bin/bash
# Each boot uses a new QCOW2 overlay. The base is immutable across tests.
set -euo pipefail
cd -- "$(dirname "$0")"
work=${TANDEM_BUILD_DIR:-/var/tmp/tandem-distro}
state=$work/run
if (( EUID != 0 )); then state=$HOME/.local/state/tandem-vm; fi
umask 077
mkdir -p "$state"
ctl() { python3 vm.py "$state" "$@"; }
running() { [[ -s $state/qemu.pid ]] && ctl ping >/dev/null 2>&1; }
boot() {
    if running; then echo "A Tandem VM is already running." >&2; return 2; fi
    local base out accel display
    if [[ ${2:-} == resume ]]; then
        out=$(cat "$state/path")
        [[ -f $out/session.qcow2 ]] || exit 2
    else
        base=$(realpath -e "${TANDEM_IMAGE:-$work/current/tandem.qcow2}")
        out=$(mktemp -d "$(dirname "$base")/run-$(date +%Y%m%d-%H%M%S)-XXXXXX")
        qemu-img create -q -f qcow2 -F qcow2 -b "$base" "$out/session.qcow2"
    fi
    display=$1
    accel=(-accel kvm -cpu host)
    if [[ ! -w /dev/kvm || ${TANDEM_TCG:-0} == 1 ]]; then accel=(-accel tcg,thread=multi -cpu max); fi
    printf '%s\n' "$out" >"$state/path"
    qemu-system-x86_64 -name 'Tandem OS / Debian 13' -machine q35 "${accel[@]}" \
        -m "${TANDEM_VM_RAM:-4096}" -smp 4 -no-reboot -nic none \
        -drive "file=$out/session.qcow2,if=virtio,format=qcow2,cache=writeback" \
        -vga none -device virtio-vga,xres=1440,yres=900 -display "$display" \
        -device qemu-xhci -device usb-tablet -device virtio-rng-pci \
        -serial "file:$out/serial.log" -monitor none \
        -qmp "unix:$state/qmp.sock,server=on,wait=off" -pidfile "$state/qemu.pid" \
        -chardev "socket,path=$state/qga.sock,server=on,wait=off,id=qga" \
        -device virtio-serial-pci -device virtserialport,chardev=qga,name=org.qemu.guest_agent.0 \
        -daemonize
    echo "VM files: $out"
}
stop() {
    running || return 0
    ctl stop
    for _ in {1..45}; do
        if ! running; then return 0; fi
        sleep 1
    done
    echo "Guest is still shutting down. See $(cat "$state/path")/serial.log" >&2
    return 1
}
case ${1:-help} in
    start) boot none ;;
    gui) boot gtk,gl=off ;;
    resume) boot gtk,gl=off resume ;;
    resume-headless) boot none resume ;;
    stop) stop ;;
    smoke)
        boot none
        trap stop EXIT
        ctl check
        ctl capture ;;
    task-test)
        boot none
        trap stop EXIT
        source tests/task-cycle.sh ;;
    check|capture|exec|info|logs|key|click|upgrade) ctl "$@" ;;
    *) echo "Usage: bash vm.sh {gui|start|resume|resume-headless|check|capture|exec command [args...]|logs|info|key qcode ...|click x y|upgrade package.deb|stop|smoke|task-test}" >&2; exit 2 ;;
esac
