#!/bin/bash
# Run with a private headless Sway, without ACI or a display manager.
set -euo pipefail
(( EUID != 0 )) || { echo 'Use an ordinary account.' >&2; exit 1; }
here=$(cd "$(dirname "$0")" && pwd -P)
app=$(realpath -e -- "${TANDEM_DESKTOP_DIR:-$here/..}")
[[ -x "$app/tandem-os" ]] || { echo 'Build the Qt desktop first.' >&2; exit 1; }
umask 077
root=$(mktemp -d /tmp/td-budget.XXXXXXXX)
trap 'rm -rf -- "$root"' EXIT
cat >"$root/sway.conf" <<'CONF'
xwayland disable
output HEADLESS-1 mode 1440x810
default_border none
focus_follows_mouse no
CONF
env -i PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$root" XDG_RUNTIME_DIR="$root" \
    WLR_HEADLESS_OUTPUTS=1 WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
    LIBGL_ALWAYS_SOFTWARE=1 LP_NUM_THREADS=2 TANDEM_WINDOW_TEST=isolated TANDEM_DESKTOP_DIR="$app" \
    DBUS_SESSION_BUS_ADDRESS="unix:path=$root/no-bus" DBUS_SYSTEM_BUS_ADDRESS="unix:path=$root/no-bus" \
    bash -eu -c '
        sway -c "$HOME/sway.conf" >"$HOME/sway.log" 2>&1 & compositor=$!
        finish(){ kill "$compositor" 2>/dev/null || :; wait "$compositor" || :; }
        trap finish EXIT
        for i in {1..150}; do
            for socket in "$HOME"/wayland-*; do
                if [[ -S "$socket" && ! -L "$socket" ]]; then
                    export WAYLAND_DISPLAY="${socket##*/}"
                    timeout 90 python3 -IB "$@"
                    exit
                fi
            done
            sleep .05
        done
        tail -10 "$HOME/sway.log" >&2
        exit 1
    ' bash "$here/render-budget.py" "$@"
