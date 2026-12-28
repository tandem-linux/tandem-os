#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -f "$tmp/moc_ops.cpp" "$tmp/ops-test"; rmdir "$tmp/dbus-1/services" "$tmp/dbus-1" 2>/dev/null || :; rmdir "$tmp"' EXIT
moc=${QT_MOC:-}
if [ -z "$moc" ]; then
    if [ -x /usr/lib/qt6/libexec/moc ]; then moc=/usr/lib/qt6/libexec/moc
    else moc=$(command -v moc-qt6 || command -v moc || true)
    fi
fi
"$moc" FileOps.h -o "$tmp/moc_ops.cpp"
if pkg-config --exists Qt6Core Qt6Gui Qt6DBus; then
    set -- $(pkg-config --cflags --libs Qt6Gui Qt6Core Qt6DBus)
else
    base=${QT_BASE_INCLUDE:?Install qt6-base-dev}
    set -- -I"$base" -I"$base/QtCore" -I"$base/QtGui" -I"$base/QtDBus" -l:libQt6Gui.so.6 -l:libQt6Core.so.6 -l:libQt6DBus.so.6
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
