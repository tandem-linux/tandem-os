#!/bin/bash
# Run both Qt themes on a new headless Wayland seat with a private bus.
# Usage: ocr-search.sh --ocr-search FIXTURES --bundle APP --output OUT
set -euo pipefail
umask 077
testdir=$(cd -- "$(dirname -- "$0")" && pwd)
if [[ " $* " == *" --index-grant "* ]]; then
    unset TANDEM_SEMANTIC_DIR TANDEM_SEMANTIC_WORKER
else
    : "${TANDEM_SEMANTIC_DIR:?Set a trusted text model directory}"
    [[ " $* " == *" --ocr-search "* ]] || { echo 'Expected --ocr-search DIR or --index-grant' >&2; exit 1; }
fi
root=$(mktemp -d /tmp/td-review.XXXXXXXX)
trap 'rm -rf -- "$root"' EXIT
export HOME="$root/home" XDG_RUNTIME_DIR="$root/run" XDG_CONFIG_HOME="$root/config"
export XDG_CACHE_HOME="$root/cache" XDG_DATA_HOME="$root/data" XDG_STATE_HOME="$root/state"
mkdir "$HOME" "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME" "$XDG_DATA_HOME" "$XDG_STATE_HOME"
unset SWAYSOCK DISPLAY WAYLAND_SOCKET WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS DBUS_SYSTEM_BUS_ADDRESS
unset QML_IMPORT_PATH QT_QUICK_BACKEND QML2_IMPORT_PATH QT_PLUGIN_PATH TANDEM_WISH_URL TANDEM_MODEL_URL
export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1
export LIBGL_ALWAYS_SOFTWARE=1 MESA_SHADER_CACHE_DISABLE=true QML_DISABLE_DISK_CACHE=1
export QT_AUTO_SCREEN_SCALE_FACTOR=0 QT_SCALE_FACTOR=1 QT_QPA_PLATFORM=wayland XDG_SESSION_TYPE=wayland
# Index policy excludes /dev and hidden paths, so keep the fixture HOME in /tmp.
export TMPDIR=/tmp
cat >"$root/sway.conf" <<CONF
output * mode 1440x810
xwayland disable
default_border none
focus_follows_mouse no
CONF
dbus-run-session -- bash -eu -c '
    export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
    root=$1
    testdir=$2
    shift 2
    sway -c "$root/sway.conf" >"$root/sway.log" 2>&1 & compositor=$!
    stop_sway(){
        kill "$compositor" 2>/dev/null || true
        for i in {1..50}; do
            kill -0 "$compositor" 2>/dev/null || break
            sleep .04
        done
        if [[ $(jobs -pr) == "$compositor" ]]; then kill -KILL "$compositor" 2>/dev/null || true; fi
        wait "$compositor" 2>/dev/null || true
    }
    trap stop_sway EXIT
    for i in {1..150}; do
        for name in "$XDG_RUNTIME_DIR"/wayland-*; do
            if [[ -S "$name" ]]; then export WAYLAND_DISPLAY=${name##*/};break 2;fi
        done
        sleep .05
    done
    [[ -n "${WAYLAND_DISPLAY:-}" ]] || { tail -n 10 "$root/sway.log"; exit 1; }
    sleep .4
    mode=(--service)
    if [[ ${1:-} == --embedded && ${2:-} == --index-grant ]]; then mode=();shift;fi
    for theme in light dark; do
        timeout -k 10 150 python3 -B "$testdir/files.py" "$theme" "${mode[@]}" "$@"
    done
' ocr-search "$root" "$testdir" "$@"
