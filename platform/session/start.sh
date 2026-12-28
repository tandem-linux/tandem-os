#!/bin/bash
# The display manager runs this as the logged-in user. Do not source a user's
# Sway configuration or export session settings into the systemd user manager.
set -eu
die() { printf 'tandem session: %s\n' "$*" >&2; exit 1; }
(( EUID != 0 )) || die "do not run the desktop as root"
[[ -n ${XDG_RUNTIME_DIR:-} && -d $XDG_RUNTIME_DIR && -O $XDG_RUNTIME_DIR && -w $XDG_RUNTIME_DIR ]] ||
    die "log in through a local display manager or a PAM-enabled TTY first"
[[ -z ${SWAYSOCK:-} && -z ${WAYLAND_DISPLAY:-} && -z ${DISPLAY:-} ]] ||
    die "this entry requires a fresh login, use run.sh in an existing desktop"
session_dir=$(cd -- "$(dirname -- "$0")" && pwd -P)
for part in desktop.sh lock.sh ../run.sh ../tandem-os; do
    [[ -x $session_dir/$part ]] || die "missing executable: $part"
done
for tool in sway swaymsg swayidle swaylock; do
    command -v "$tool" >/dev/null || die "missing executable: $tool"
done
export TANDEM_SESSION_DIR="$session_dir" TANDEM_LOCKER=swaylock
export XDG_CURRENT_DESKTOP=tandem:sway XDG_SESSION_DESKTOP=tandem XDG_SESSION_TYPE=wayland
unset TANDEM_SDDM_SESSION
if [[ $(loginctl show-session "${XDG_SESSION_ID:-self}" -p Service --value 2>/dev/null || :) == sddm ]]; then
    export TANDEM_SDDM_SESSION=1
fi
if [[ -z ${DBUS_SESSION_BUS_ADDRESS:-} ]]; then
    if [[ -S $XDG_RUNTIME_DIR/bus ]]; then
        export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/bus"
    else
        exec dbus-run-session -- sway -c "$session_dir/sway.conf"
    fi
fi
exec sway -c "$session_dir/sway.conf"
