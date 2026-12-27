#!/bin/bash
# Each boot uses a new QCOW2 overlay. The base is immutable across tests.
set -euo pipefail
cd -- "$(dirname "$0")"
work=${TANDEM_BUILD_DIR:-/var/tmp/tandem-distro}
state=$work/run
if (( EUID != 0 )); then state=$HOME/.local/state/tandem-vm; fi
state=${TANDEM_VM_STATE_DIR:-$state}
[[ $state == /* && ! -L $state && $state != / ]] || exit 2
umask 077
mkdir -p "$state"
ctl() {
    if [[ ${TANDEM_VM_GPU:-0} == 1 && $1 == check ]]; then
        python3 vm.py "$state" check || return 1
        [[ -S $state/video.sock ]] || return 1
        python3 vm.py "$state" exec bash -ec '
            test -x /usr/local/bin/tandem-display
            test -w /dev/virtio-ports/org.tandem.display.0
            test ! -w /dev/virtio-ports/org.qemu.guest_agent.0
            gl=$(QT_QPA_PLATFORM=wayland tandem-gl-probe)
            printf "%s\n" "$gl"
            if ! grep -q "^GL_RENDERER=virgl" <<<"$gl" || grep -qi llvmpipe <<<"$gl"; then
                echo "No accelerated virgl context. Check WSL GPU support." >&2
                exit 1
            fi'
    elif [[ ${TANDEM_VM_GPU:-0} == 1 && $1 == capture ]]; then
        # QMP screenshots can miss SDL's scanout texture. Read the Wayland
        # surface as the guest's desktop user, without attaching the viewer.
        local shot
        shot=$(mktemp "$(cat "$state/path")/desktop-XXXXXXXX.png")
        python3 vm.py "$state" exec grim -t png - >"$shot" || return 1
        [[ -s $shot ]] || return 1
        printf '%s\n' "$shot"
    else
        python3 vm.py "$state" "$@"
    fi
}
running() { [[ -s $state/qemu.pid ]] && ctl ping >/dev/null 2>&1; }
boot() {
    if running; then echo "A Tandem VM is already running." >&2; return 2; fi
    local base out accel display card
    local -a extra=()
    if [[ ${2:-} == resume ]]; then
        out=$(cat "$state/path")
        [[ -f $out/session.qcow2 ]] || exit 2
    else
        base=$(realpath -e "${TANDEM_IMAGE:-$work/current/tandem.qcow2}")
        out=$(mktemp -d "$(dirname "$base")/run-$(date +%Y%m%d-%H%M%S)-XXXXXX")
        qemu-img create -q -f qcow2 -F qcow2 -b "$base" "$out/session.qcow2"
    fi
    display=$1
    card=virtio-vga
    accel=(-accel kvm -cpu host)
    if [[ ! -w /dev/kvm || ${TANDEM_TCG:-0} == 1 ]]; then accel=(-accel tcg,thread=multi -cpu max); fi
    if [[ ${TANDEM_VM_GPU:-0} == 1 ]]; then
        [[ $display == none && -w /dev/kvm && ${TANDEM_TCG:-0} != 1 ]] ||
            { echo "The WSL virgl launcher requires headless KVM." >&2; return 2; }
        export SDL_VIDEODRIVER=offscreen EGL_PLATFORM=surfaceless GALLIUM_DRIVER=d3d12
        export MESA_D3D12_DEFAULT_ADAPTER_NAME=${MESA_D3D12_DEFAULT_ADAPTER_NAME:-NVIDIA}
        display=sdl,gl=on
        card=virtio-vga-gl
        extra=(-chardev "socket,id=tvideo,path=$state/video.sock,server=on,wait=off"
             -device virtserialport,id=tvideoport,chardev=tvideo,name=org.tandem.display.0)
    fi
    printf '%s\n' "$out" >"$state/path"
    qemu-system-x86_64 -name 'Tandem OS / Debian 13' -machine q35 "${accel[@]}" \
        -m "${TANDEM_VM_RAM:-4096}" -smp 4 -no-reboot -nic none \
        -drive "file=$out/session.qcow2,if=virtio,format=qcow2,cache=writeback" \
        -vga none -device "$card,xres=1440,yres=900" -display "$display" \
        -device qemu-xhci -device usb-tablet -device virtio-rng-pci \
        -serial "file:$out/serial.log" -monitor none \
        -qmp "unix:$state/qmp.sock,server=on,wait=off" -pidfile "$state/qemu.pid" \
        -chardev "socket,path=$state/qga.sock,server=on,wait=off,id=qga" \
        -device virtio-serial-pci -device virtserialport,chardev=qga,name=org.qemu.guest_agent.0 \
        "${extra[@]}" -daemonize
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
    pinyin-test)
        boot none
        trap stop EXIT
        source tests/pinyin.sh ;;
    check|capture|exec|info|logs|key|click|upgrade) ctl "$@" ;;
    *) echo "Usage: bash vm.sh {gui|start|resume|resume-headless|check|capture|exec command [args...]|logs|info|key qcode ...|click x y|upgrade package.deb|stop|smoke|task-test|pinyin-test}" >&2; exit 2 ;;
esac
