#!/bin/bash
# swaylock daemonizes only after the compositor confirms the lock. The
# foreground parent is waited for by swayidle before sleep.
set -eu
here=$(cd -- "$(dirname -- "$0")" && pwd -P)
[[ ${TANDEM_SESSION_DIR:-} == "$here" && -n ${WAYLAND_DISPLAY:-} && -S ${SWAYSOCK:-} ]] ||
    { echo 'tandem: lock helper requires a tandem Sway session' >&2; exit 1; }
wall="$here/../assets/wallpaper-light.jpg"
config="${XDG_CONFIG_HOME:-$HOME/.config}/tandem/desktop.ini"
if [[ -r $config ]] && grep -Fxq 'appearance=dark' "$config"; then
    wall="$here/../assets/wallpaper-dark.jpg"
fi
args=(--config /dev/null --daemonize --color 141b28)
if [[ -r $wall ]]; then args+=(--image ":$wall" --scaling fill); fi
if [[ -x $here/tandem-lock ]]; then exec "$here/tandem-lock" "${args[@]}"; fi
exec swaylock "${args[@]}"
