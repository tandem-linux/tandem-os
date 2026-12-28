#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
unset DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS
export HOME="$tmp/home" XDG_RUNTIME_DIR="$tmp" XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data"
export DBUS_SYSTEM_BUS_ADDRESS="unix:path=$tmp/no-system" QML_DISABLE_DISK_CACHE=1
mkdir -m 700 "$HOME"
moc=${QT_MOC:-}
if [ -z "$moc" ]; then
    if [ -x /usr/lib/qt6/libexec/moc ]; then moc=/usr/lib/qt6/libexec/moc
    else moc=$(command -v moc-qt6 || command -v moc || true)
    fi
fi
"$moc" FileManagerService.h -o "$tmp/moc_filemanager.cpp"
if pkg-config --exists Qt6Core Qt6DBus Qt6Qml; then
    set -- $(pkg-config --cflags --libs Qt6Core Qt6DBus Qt6Qml)
else
    base=${QT_BASE_INCLUDE:?Install qt6-base-dev}
    decl=${QT_DECL_INCLUDE:?Install qt6-declarative-dev}
    set -- -I"$base" -I"$base/QtCore" -I"$base/QtDBus" -I"$decl" -I"$decl/QtQml" \
        -l:libQt6Core.so.6 -l:libQt6DBus.so.6 -l:libQt6Qml.so.6
fi
"${CXX:-c++}" -std=c++17 -fPIC -pthread -Wall -Wextra -I. tests/file-manager-test.cpp \
    "$tmp/moc_filemanager.cpp" -o "$tmp/file-manager-test" "$@"
if [ -n "${TANDEM_QT_RUNTIME:-}" ]; then
    export LD_LIBRARY_PATH="$TANDEM_QT_RUNTIME/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi
dbus-run-session -- sh -c 'export TANDEM_TEST_BUS="$DBUS_SESSION_BUS_ADDRESS"; exec "$1"' isolated "$tmp/file-manager-test"
