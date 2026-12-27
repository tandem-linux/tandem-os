#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -f "$tmp/moc_ops.cpp" "$tmp/ops-test"; rmdir "$tmp/dbus-1/services" "$tmp/dbus-1" 2>/dev/null || :; rmdir "$tmp"' EXIT
: "${QT_MOC:=moc}"
"$QT_MOC" FileOps.h -o "$tmp/moc_ops.cpp"
if pkg-config --exists Qt5Core Qt5Gui Qt5DBus; then
    set -- $(pkg-config --cflags --libs Qt5Gui Qt5Core Qt5DBus)
else
    base=${QT_BASE_INCLUDE:?Install qtbase5-dev}
    set -- -I"$base" -I"$base/QtCore" -I"$base/QtGui" -I"$base/QtDBus" -l:libQt5Gui.so.5 -l:libQt5Core.so.5 -l:libQt5DBus.so.5
fi
c++ -std=c++17 -fPIC -pthread -Wall -Wextra -I. -I"$tmp" tests/ops-test.cpp -o "$tmp/ops-test" "$@"
if [ -n "${TANDEM_QT_RUNTIME:-}" ]; then
    export LD_LIBRARY_PATH="$TANDEM_QT_RUNTIME/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    export QT_PLUGIN_PATH="$TANDEM_QT_RUNTIME/plugins"
fi
export QT_QPA_PLATFORM=offscreen
unset DISPLAY WAYLAND_DISPLAY
export XDG_RUNTIME_DIR="$tmp" DBUS_SYSTEM_BUS_ADDRESS="unix:path=$tmp/no-system" GIO_USE_VFS=local
unset DBUS_SESSION_BUS_ADDRESS
dbus-run-session -- sh -c 'export TANDEM_TEST_BUS="$DBUS_SESSION_BUS_ADDRESS"; exec "$1"' isolated "$tmp/ops-test"
