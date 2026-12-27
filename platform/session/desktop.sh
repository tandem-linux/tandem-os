#!/bin/bash
# Invoked once by this compositor. Only the recorded children and the private
# Sway IPC socket belong to this login.
set -eu
here=$(cd -- "$(dirname -- "$0")" && pwd -P)
[[ ${TANDEM_SESSION_DIR:-} == "$here" && -n ${WAYLAND_DISPLAY:-} && -S ${SWAYSOCK:-} ]] ||
    { echo 'tandem: use session/start.sh from a fresh login' >&2; exit 1; }

desktop=
idle=
on_exit() {
    trap - EXIT HUP INT TERM
    if [[ -n $desktop ]]; then kill -TERM "$desktop" 2>/dev/null || :; fi
    if [[ -n $idle ]]; then kill -TERM "$idle" 2>/dev/null || :; fi
    swaymsg -s "$SWAYSOCK" -q exit >/dev/null 2>&1 || :
    wait || :
}
trap on_exit EXIT
trap 'exit 1' HUP INT TERM

# -w retains logind's delay inhibitor while swaylock -f obtains the lock.
# Both idle and explicit logind lock notifications use the same helper.
lock='"$TANDEM_SESSION_DIR/lock.sh"'
export TANDEM_LOCK_SECONDS=300
preference="$HOME/.config/tandem/idle-seconds"
if [[ ${TANDEM_SDDM_SESSION:-} == 1 && -f $preference && -O $preference && ! -L $preference ]]; then
    # A malformed preference must never disable idle locking or enter a command.
    if IFS= read -r -n 5 value < "$preference"; then
        case $value in
            60|300|900) TANDEM_LOCK_SECONDS=$value ;;
        esac
    fi
fi
swayidle -C /dev/null -w timeout "$TANDEM_LOCK_SECONDS" "$lock" before-sleep "$lock" lock "$lock" &
idle=$!
export QT_QPA_PLATFORM=wayland
"$here/../run.sh" --notifications --file-manager &
desktop=$!

status=0
wait -n -p finished "$desktop" "$idle" || status=$?
if [[ ${finished:-} == "$idle" ]]; then
    idle=
    echo 'tandem: idle monitor stopped, closing the session' >&2
    exit 1
fi
desktop=
exit "$status"
