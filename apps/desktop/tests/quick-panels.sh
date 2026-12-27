#!/bin/bash
# Exercise the desktop only on a newly created, private Wayland seat.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
case ${1:-} in devices|assistant) mode=$1;; *) echo 'Usage: tests/quick-panels.sh devices|assistant OUTPUT [1024|1440] [light|dark]' >&2; exit 2;; esac
mkdir -p -- "${2:?choose an empty output directory}"
dest=$(realpath -- "$2")
case ${3:-1024} in 1024) width=1024; height=540;; 1440) width=1440; height=810;; *) exit 2;; esac
case ${4:-light} in light|dark) theme=${4:-light};; *) exit 2;; esac
root=$(mktemp -d /tmp/td-devices.XXXXXXXX)
trap 'rm -rf -- "$root"' EXIT
bash tests/system.sh --build-devices "$root/bin"
export TANDEM_DESKTOP_DIR="${TANDEM_DESKTOP_DIR:-$PWD}" TANDEM_WINDOW_TEST=isolated
export HOME="$root/home" XDG_RUNTIME_DIR="$root/run" XDG_CONFIG_HOME="$root/config" XDG_CACHE_HOME="$root/cache"
export XDG_STATE_HOME="$root/state" XDG_DATA_HOME="$root/data"
mkdir "$HOME" "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME" "$XDG_STATE_HOME" "$XDG_DATA_HOME"
unset DISPLAY SWAYSOCK WAYLAND_SOCKET WAYLAND_DISPLAY DBUS_SYSTEM_BUS_ADDRESS DBUS_SESSION_BUS_ADDRESS
unset TANDEM_LOCKER TANDEM_WISH_URL TANDEM_MODEL_URL TANDEM_SEMANTIC_DIR TANDEM_SEMANTIC_WORKER
unset QT_PLUGIN_PATH QML_IMPORT_PATH QML2_IMPORT_PATH QT_QUICK_BACKEND
export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1
export LIBGL_ALWAYS_SOFTWARE=1 MESA_SHADER_CACHE_DISABLE=true QML_DISABLE_DISK_CACHE=1
export QT_AUTO_SCREEN_SCALE_FACTOR=0 QT_SCALE_FACTOR=1 QT_QPA_PLATFORM=wayland XDG_SESSION_TYPE=wayland
export TANDEM_INDEX_MODE=embedded TMPDIR=/tmp
cat > "$root/sway.conf" <<CONF
output * mode ${width}x${height}
xwayland disable
default_border none
focus_follows_mouse no
seat seat0 hide_cursor 1000
CONF
dbus-run-session -- bash -eu -c '
    export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
    root=$1 mode=$2
    shift 2
    sway -c "$root/sway.conf" >"$root/sway.log" 2>&1 & compositor=$!
    cleanup(){
        if [[ -n ${server:-} ]]; then kill "$server" 2>/dev/null || true;fi
        kill "$compositor" 2>/dev/null || true
        wait || true
    }
    trap cleanup EXIT
    for i in {1..160}; do
        for name in "$XDG_RUNTIME_DIR"/wayland-*; do
            if [[ -S $name ]];then export WAYLAND_DISPLAY=${name##*/};break 2;fi
        done
        sleep .05
    done
    [[ -n ${WAYLAND_DISPLAY:-} ]] || { tail -n 10 "$root/sway.log";exit 1; }
    "$root/bin" --devices & server=$!
    for i in {1..60}; do
        if dbus-send --session --print-reply=literal --dest=org.tandem.Test.Devices /test org.tandem.Test.Devices.State >/dev/null 2>&1;then break;fi
        kill -0 "$server";sleep .1
    done
    dbus-send --session --print-reply=literal --dest=org.tandem.Test.Devices /test org.tandem.Test.Devices.State >/dev/null
    if [[ $mode == devices ]];then
        script=tests/control-devices.py
    else
        script=tests/compact-assistant.py
    fi
    timeout -k 6 105 python3 -B "$script" "$@"
' quick-panels "$root" "$mode" --width "$width" --height "$height" --theme "$theme" --output "$dest"
