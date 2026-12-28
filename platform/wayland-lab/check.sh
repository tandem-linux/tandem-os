#!/bin/bash
set -euo pipefail
umask 077
cd "$(dirname "$0")"
work=$(mktemp -d /tmp/tandem-wayland.XXXXXXXX)
trap 'rm -rf -- "$work"' EXIT
build=()
for arg in "$@"; do
    if [[ $arg == --focus ]]; then build=(--focus); fi
done
bash build.sh "$work/client" "${build[@]}"
mkdir "$work"/{home,run,config,data,cache}
export HOME=$work/home XDG_RUNTIME_DIR=$work/run XDG_CONFIG_HOME=$work/config
export XDG_DATA_HOME=$work/data XDG_CACHE_HOME=$work/cache
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET SWAYSOCK I3SOCK DBUS_SESSION_BUS_ADDRESS DBUS_SYSTEM_BUS_ADDRESS
unset QT_WAYLAND_DISABLE_WINDOWDECORATION QT_PLUGIN_PATH QML_IMPORT_PATH QML2_IMPORT_PATH
export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_HEADLESS_OUTPUTS=2 WLR_LIBINPUT_NO_DEVICES=1
export NO_AT_BRIDGE=1 GDK_BACKEND=wayland QT_QPA_PLATFORM=wayland QT_WAYLAND_SHELL_INTEGRATION=xdg-shell
export QT_QUICK_BACKEND=software QT_SCALE_FACTOR=1 QT_AUTO_SCREEN_SCALE_FACTOR=1
export XDG_SESSION_TYPE=wayland TANDEM_PRIVATE_LAB=1
dbus-run-session -- /usr/bin/python3 -B probe.py "$work" "$@"
