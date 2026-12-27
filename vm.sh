#!/bin/bash
# Each boot uses a new QCOW2 overlay. The base is immutable across tests.
set -euo pipefail
cd -- "$(dirname "$0")"
work=${TANDEM_BUILD_DIR:-/var/tmp/tandem-distro}
state=$work/run
if (( EUID != 0 )); then state=$HOME/.local/state/tandem-vm; fi
state=${TANDEM_VM_STATE_DIR:-$state}
[[ $state == /* && ! -L $state && $state != / ]] || exit 2
if [[ ${1:-} == wake ]]; then
    [[ $# == 1 && -n ${TANDEM_VM_STATE_DIR:-} && -S $state/qmp.sock && ! -L $state/qmp.sock ]] ||
        { echo "Wake requires an explicit session with a live VM monitor." >&2; exit 2; }
fi
# Only the explicit SDDM launch command can opt this boot into user networking.
# Keep the laboratory's isolated NIC separate and reject network environment overrides.
login_online=0
if [[ ( ${1:-} == start || ${1:-} == resume-headless ) && $# != 1 ]]; then
    edition=login
    if [[ ${TANDEM_VM_GPU:-} == 1 ]]; then edition=login-gpu; fi
    [[ $# == 4 && $2 == --login-online && $EUID != 0 && ${TANDEM_VM_LOGIN:-} == sddm &&
       ${TANDEM_VM_GPU:-} =~ ^[01]$ && ${TANDEM_VM_NETWORK:-} == none &&
       $3 =~ ^debian13-[0-9]{8}-[0-9]{6}-[A-Za-z0-9]{6}$ &&
       $state == "$HOME/.local/state/tandem-vm-$edition-$3" ]] ||
        { echo 'Expected an explicit SDDM build and session.' >&2; exit 2; }
    login_online=1
    login_image=/mnt/h/tandem-linux/vm-login/$3
    login_layer=$4
fi
umask 077
mkdir -p "$state"
# A directory lock survives replacement of the active session marker. Never
# leave a lock file behind in the temporary state used by tests/lab.sh.
exec 9<"$state"
case ${1:-help} in
    stage-upgrade|rollback|select-upgrade|history)
        # These commands acquire their own lock, including when invoked directly.
        exec python3 -IB updates.py "$state" "$@" 9<&- ;;
    start|gui|resume|resume-headless|open-headless|smoke|task-test|pinyin-test)
        lock_mode=-x ;;
    *) lock_mode=-s ;;
esac
flock -n "$lock_mode" 9 || { echo "The session is busy. Wait for the current operation." >&2; exit 75; }
ctl() {
    if [[ ${TANDEM_VM_GPU:-0} == 1 && $1 == check ]]; then
        python3 vm.py "$state" check || return 1
        [[ -S $state/video.sock ]] || return 1
        if [[ ${TANDEM_VM_LOGIN:-auto} == sddm ]]; then
            python3 vm.py "$state" login-renderer
            return
        fi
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
vm_devices() {
    local mode=${TANDEM_VM_AUDIO:-none} socket=/mnt/wslg/PulseServer
    case ${TANDEM_VM_NETWORK:-none} in
        none)
            network=none
            if (( login_online )); then network=user,model=virtio-net-pci,ipv6=off; fi
            ;;
        isolated) network=user,model=virtio-net-pci,restrict=on,ipv6=off ;;
        *) echo "Unknown VM network mode" >&2; return 2 ;;
    esac
    if [[ $mode == auto ]]; then
        mode=none
        if [[ -S $socket ]] && grep -qs '^pipewire-audio[[:space:]]' "$(dirname "$out")/packages.tsv"; then
            mode=wslg
        fi
    fi
    case $mode in
        none) return 0 ;;
        wslg)
            [[ -S $socket ]] || { echo "WSLg audio server unavailable" >&2; return 2; }
            extra+=(-audiodev "pa,id=tdsound,server=unix:$socket")
            ;;
        wav)
            # Only the isolated test harness may write diagnostic output.
            [[ ( $state == /tmp/tandem-qa-services-???????? ||
                 ( $state == /tmp/tandem-qa-lock-???????? && ${TANDEM_QA_DESKTOP:-} == audio ) ) &&
               -O $state && ! -L $state &&
               $state != *,* && ! -e $state/guest-output.wav && ! -L $state/guest-output.wav ]] ||
                { echo "Expected an unused private audio test path" >&2; return 2; }
            extra+=(-audiodev "wav,id=tdsound,path=$state/guest-output.wav")
            ;;
        *) echo "Unknown VM audio mode" >&2; return 2 ;;
    esac
    # hda-output has no microphone input.
    extra+=(-device intel-hda -device hda-output,audiodev=tdsound)
}
boot() {
    # A busy or slow monitor does not establish that the guest has stopped.
    local marker
    for marker in qemu.pid qmp.sock qga.sock video.sock pause.sock pause.json; do
        if [[ -e $state/$marker || -L $state/$marker ]]; then
            echo "VM not confirmed stopped. Check $state/$marker." >&2; return 2
        fi
    done
    local base out accel display card network port
    local -a extra=()
    if [[ ${2:-} == resume ]]; then
        if [[ -e $state/upgrades.json || -L $state/upgrades.json ]]; then
            [[ $(python3 -IB updates.py "$state" open-mode) == resume ]] || return 1
        fi
        out=$(cat "$state/path")
        [[ -f $out/session.qcow2 ]] || exit 2
        if (( login_online )); then
            [[ ! -L $state/path && $out == "$login_layer" && ${out%/*} == "$login_image" &&
               ${out##*/} =~ ^run-[0-9]{8}-[0-9]{6}-[A-Za-z0-9]{6}$ &&
               $(realpath -e "$out/session.qcow2") == "$out/session.qcow2" ]] ||
                { echo 'Online login session changed before launch.' >&2; return 2; }
        fi
    else
        base=$(realpath -e "${TANDEM_IMAGE:-$work/current/tandem.qcow2}")
        if (( login_online )); then
            [[ -z $login_layer && ! -e $state/path && ! -L $state/path &&
               $base == "$login_image/tandem.qcow2" ]] ||
                { echo 'Online login image changed before launch.' >&2; return 2; }
        fi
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
        port=org.tandem.display.0
        if [[ ${TANDEM_VM_LOGIN:-auto} == sddm ]]; then
            port=org.tandem.login.0
        fi
        extra=(-chardev "socket,id=tvideo,path=$state/video.sock,server=on,wait=off"
             -device "virtserialport,id=tvideoport,chardev=tvideo,name=$port")
    fi
    if [[ ${TANDEM_VM_LOGIN:-auto} == sddm ]]; then
        extra+=(-chardev "socket,id=tpause,path=$state/pause.sock,server=on,wait=off"
                -device virtserialport,chardev=tpause,name=org.tandem.pause.0)
    fi
    vm_devices
    if [[ ${2:-} != resume ]]; then
        # Record the complete path before daemonizing. A launch interrupted
        # after forking must not leave the marker pointing at a different VM.
        marker=$(mktemp "$state/path.XXXXXXXX")
        printf '%s\n' "$out" >"$marker"
        mv -T "$marker" "$state/path"
    fi
    qemu-system-x86_64 -name 'Tandem OS / Debian 13' -machine q35 "${accel[@]}" \
        -m "${TANDEM_VM_RAM:-4096}" -smp 4 -no-reboot -nic "$network" \
        -drive "file=$out/session.qcow2,if=virtio,format=qcow2,cache=writeback" \
        -vga none -device "$card,xres=1440,yres=900" -display "$display" \
        -device qemu-xhci -device usb-tablet -device virtio-rng-pci \
        -serial "file:$out/serial.log" -monitor none \
        -qmp "unix:$state/qmp.sock,server=on,wait=off" -pidfile "$state/qemu.pid" \
        -chardev "socket,path=$state/qga.sock,server=on,wait=off,id=qga" \
        -device virtio-serial-pci -device virtserialport,chardev=qga,name=org.qemu.guest_agent.0 \
        "${extra[@]}" -daemonize 9<&-
    echo "VM files: $out"
}
stop() {
    # Use one monitor connection for status, wake (if needed) and shutdown.
    # A missing reply cannot establish that the VM has stopped.
    local marker
    for marker in qemu.pid qmp.sock qga.sock video.sock pause.sock pause.json; do
        if [[ -L $state/$marker ]]; then echo "Unexpected VM marker link: $marker" >&2; return 1; fi
    done
    if [[ -s $state/qemu.pid && -S $state/qmp.sock ]]; then ctl stop || return 1; fi
    for _ in {1..45}; do
        if [[ ! -e $state/qemu.pid && ! -e $state/qmp.sock && ! -e $state/qga.sock &&
              ! -e $state/video.sock && ! -e $state/pause.sock && ! -e $state/pause.json ]]; then return 0; fi
        sleep 1
    done
    echo "Guest is still shutting down. See $(cat "$state/path")/serial.log" >&2
    return 1
}
open_session() {
    if [[ -e $state/upgrades.json || -L $state/upgrades.json ]]; then
        boot "$1" resume
    else
        boot "$1"
    fi
}
case ${1:-help} in
    start) boot none ;;
    gui) open_session gtk,gl=off ;;
    open-headless) open_session none ;;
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
    check|capture|exec|info|logs|key|click|upgrade|verify-desktop|wake) ctl "$@" ;;
    *) echo "Usage: bash vm.sh {gui|start|resume|resume-headless|check|capture|exec command [args...]|logs|info|key qcode ...|click x y|upgrade package.deb|stage-upgrade ABSOLUTE.deb SHA256|history|rollback [number]|select-upgrade NUMBER before|after|verify-desktop|wake|stop|smoke|task-test|pinyin-test}" >&2; exit 2 ;;
esac
