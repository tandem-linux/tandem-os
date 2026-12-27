#!/bin/bash
# Use a private Wayland output only. Does not capture the user's display.
set -euo pipefail
umask 077
repo="$(realpath "$(dirname "$0")/../apps/desktop")"
if [[ ( $# != 2 && $# != 3 ) || ( $1 != light && $1 != dark ) ]]; then
    echo "usage: scripts/review-wayland.sh light|dark OUTPUT_DIRECTORY [QWEN_RUNTIME]" >&2
    exit 2
fi
mkdir -p "$2"
dest="$(realpath "$2")"
runtime=""
if [[ $# == 3 ]]; then runtime=$(realpath -e "$3"); fi
cd "$repo"
movie=windows
if [[ -n $runtime ]];then movie=qwen; fi
[[ ! -e "$dest/$movie-$1.mp4" ]] || { echo 'Recording exists. Choose a new directory.' >&2; exit 1; }
root=$(mktemp -d /tmp/td-review.XXXXXXXX)
trap 'rm -rf -- "$root"' EXIT
mkdir "$root"/{home,run,config,cache,data}
export HOME="$root/home" XDG_RUNTIME_DIR="$root/run" XDG_CONFIG_HOME="$root/config"
export XDG_CACHE_HOME="$root/cache" XDG_DATA_HOME="$root/data"
unset DISPLAY SWAYSOCK I3SOCK WAYLAND_DISPLAY WAYLAND_SOCKET DBUS_SYSTEM_BUS_ADDRESS DBUS_SESSION_BUS_ADDRESS
unset TANDEM_WISH_URL TANDEM_SEMANTIC_DIR QT_QUICK_BACKEND
export WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS=1 WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman
export QT_SCALE_FACTOR=1 QT_AUTO_SCREEN_SCALE_FACTOR=0 XDG_SESSION_TYPE=wayland QT_QPA_PLATFORM=wayland
export TANDEM_INDEX_MODE=embedded GIO_USE_VFS=local LIBGL_ALWAYS_SOFTWARE=1
cat > "$root/sway.conf" <<'CONF'
output * mode 1440x810
xwayland disable
default_border none
focus_follows_mouse no
seat seat0 hide_cursor 1200
CONF
dbus-run-session -- bash -eu -c '
    export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
    sway -c "$1/sway.conf" > "$1/sway.log" 2>&1 & compositor=$!
    trap "kill $compositor 2>/dev/null || true; wait || true" EXIT
    for i in {1..120}; do
        for name in "$XDG_RUNTIME_DIR"/wayland-*; do
            if [[ -S $name ]]; then export WAYLAND_DISPLAY=${name##*/}; break 2; fi
        done
        sleep .05
    done
    test -n "${WAYLAND_DISPLAY:-}" || { tail "$1/sway.log"; exit 1; }
    if [[ -n "$4" ]]; then
        timeout 150 python3 -IB ../../workers/wish-model/replay.py --runtime "$4" --theme "$2" --movie "$3/qwen-$2.mp4"
    else
        timeout 150 python3 -B tests/record-frame.py "$2" "$3"
    fi
' review "$root" "$1" "$dest" "$runtime"
