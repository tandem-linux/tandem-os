#!/bin/bash
# Always use fresh Wayland, login1, D-Bus and user directories. No X server.
set -euo pipefail
cd "$(dirname "$0")/.."
export TANDEM_DESKTOP_DIR="${TANDEM_DESKTOP_DIR:-$PWD}"
export ACI_BIN_DIR="${ACI_BIN_DIR:-$TANDEM_DESKTOP_DIR}"
for bin in "$TANDEM_DESKTOP_DIR"/{tandem-os,tandem-windows} "$ACI_BIN_DIR"/{aci-manager,aci-mcp,aci-cli};do
    [[ -x "$bin" ]] || { echo "Missing executable $bin" >&2; exit 1; }
done
umask 077
root=$(mktemp -d /tmp/td-win.XXXXXXXX)
trap 'rm -rf -- "$root"' EXIT
if pkg-config --exists Qt6DBus Qt6Core;then
  read -ra libs <<<"$(pkg-config --cflags --libs Qt6DBus Qt6Core)"
else
  base=${QT_BASE_INCLUDE:?Install qt6-base-dev}
  libs=(-I"$base" -I"$base/QtCore" -I"$base/QtDBus" -l:libQt6DBus.so.6 -l:libQt6Core.so.6)
fi
c++ -std=c++17 -fPIC tests/window-session.cpp -o "$root/login" "${libs[@]}"
cat >"$root/sway.conf" <<CONF
output * mode 1440x810
xwayland disable
default_border none
focus_follows_mouse no
seat seat0 hide_cursor 1000
CONF
export HOME="$root/home" XDG_RUNTIME_DIR="$root/run" XDG_CONFIG_HOME="$root/config" XDG_CACHE_HOME="$root/cache"
mkdir "$HOME" "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME"
unset DISPLAY SWAYSOCK WAYLAND_DISPLAY WAYLAND_SOCKET DBUS_SESSION_BUS_ADDRESS DBUS_SYSTEM_BUS_ADDRESS QML_IMPORT_PATH
export TANDEM_WINDOW_TEST=isolated WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1
export XDG_SESSION_TYPE=wayland QT_QUICK_BACKEND=software QT_AUTO_SCREEN_SCALE_FACTOR=0 QT_SCALE_FACTOR=1
if [[ ${1:-light} == render-budget || ${1:-light} == album && -n ${ALBUM_MOVIE:-} || ${1:-light} == sdk && -n ${SDK_MOVIE:-} || ${1:-light} == local && -n ${LOCAL_MOVIE:-} || ${1:-light} == layout-restart && ${TANDEM_RESTART_GL:-0} == 1 ]]; then
    unset QT_QUICK_BACKEND
    export LIBGL_ALWAYS_SOFTWARE=1
fi
export TANDEM_LOCKER=swaylock
dbus-run-session -- bash -eu -c '
    export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
    "$1/login" & login=$!
    sway -c "$1/sway.conf" >"$1/sway.log" 2>&1 & compositor=$!
    stop_test(){
        # An assertion can fail just as headless Sway installs its signal
        # handlers. Bound shutdown to the two children created above.
        kill "$login" "$compositor" 2>/dev/null || true
        for attempt in {1..40}; do
            if ! kill -0 "$login" 2>/dev/null && ! kill -0 "$compositor" 2>/dev/null; then break; fi
            sleep .05
        done
        for child in $(jobs -pr); do
            if [[ "$child" == "$login" || "$child" == "$compositor" ]]; then
                kill -KILL "$child" 2>/dev/null || true
            fi
        done
        wait || true
    }
    trap stop_test EXIT
    for i in {1..150};do
        for s in "$XDG_RUNTIME_DIR"/wayland-*;do
            if test -S "$s";then export WAYLAND_DISPLAY="${s##*/}";break 2;fi
        done
        sleep .05
    done
    if [[ -z ${WAYLAND_DISPLAY:-} ]];then tail -12 "$1/sway.log";exit 1;fi
    if [[ "$2" == tasks ]];then
        unset QT_QUICK_BACKEND
        export QT_QPA_PLATFORM=wayland LIBGL_ALWAYS_SOFTWARE=1
        extra=()
        if [[ -n ${TANDEM_TASK_CAPTURES:-} ]]; then extra+=(--output "$TANDEM_TASK_CAPTURES"); fi
        timeout 210 python3 -B tests/task-center.py "${extra[@]}"
        timeout 210 python3 -B tests/task-center.py --theme dark --service "${extra[@]}"
    elif [[ "$2" == launcher ]];then python3 -B tests/agent-session.py
    elif [[ "$2" == studio ]];then
        TANDEM_TEST_CANCEL_FIRST=1 python3 -B tests/wish-replay.py --studio --theme "${TANDEM_TEST_THEME:-light}"
    elif [[ "$2" == studio-faults ]];then
        python3 -IB tests/studio-faults.py
    elif [[ "$2" == render-budget ]];then
        timeout 80 python3 -IB tests/render-budget.py "${TANDEM_TEST_THEME:-light}" --seconds "${TANDEM_TEST_DURATION:-6}"
    elif [[ "$2" == local-stale ]];then python3 -B tests/local-stale.py
    elif [[ "$2" == layout-restart ]];then python3 -B tests/layout-restart.py
    elif [[ "$2" == local-contention ]];then python3 -B tests/local-contention.py
    elif [[ "$2" == wishes ]];then
        python3 -B tests/wish-replay.py --theme "${TANDEM_TEST_THEME:-light}"
    elif [[ "$2" == live || "$2" == album || "$2" == sdk || "$2" == local || "$2" == lock-shortcut || "$2" == display ]];then python3 -B tests/live-agent.py "$2"
    else python3 -B tests/window-actions.py "$2";fi
' tandem "$root" "${1:-light}"
