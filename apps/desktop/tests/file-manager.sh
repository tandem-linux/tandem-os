#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
unset DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS
export HOME="$tmp/home" XDG_RUNTIME_DIR="$tmp" XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data"
export DBUS_SYSTEM_BUS_ADDRESS="unix:path=$tmp/no-system" QML_DISABLE_DISK_CACHE=1
mkdir -m 700 "$HOME"
"${QT_MOC:-moc}" FileManagerService.h -o "$tmp/moc_filemanager.cpp"
if pkg-config --exists Qt5Core Qt5DBus Qt5Qml; then
    set -- $(pkg-config --cflags --libs Qt5Core Qt5DBus Qt5Qml)
else
    base=${QT_BASE_INCLUDE:?Install qtbase5-dev}
    decl=${QT_DECL_INCLUDE:?Install qtdeclarative5-dev}
    set -- -I"$base" -I"$base/QtCore" -I"$base/QtDBus" -I"$decl" -I"$decl/QtQml" \
        -l:libQt5Core.so.5 -l:libQt5DBus.so.5 -l:libQt5Qml.so.5
fi
"${CXX:-c++}" -std=c++17 -fPIC -pthread -Wall -Wextra -I. tests/file-manager-test.cpp \
    "$tmp/moc_filemanager.cpp" -o "$tmp/file-manager-test" "$@"
if [ -n "${TANDEM_QT_RUNTIME:-}" ]; then
    export LD_LIBRARY_PATH="$TANDEM_QT_RUNTIME/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi
dbus-run-session -- sh -c 'export TANDEM_TEST_BUS="$DBUS_SESSION_BUS_ADDRESS"; exec "$1"' isolated "$tmp/file-manager-test"
