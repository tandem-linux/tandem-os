#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
mode=${1:-}
case "$mode" in
    --build-devices)
        test "$#" = 2
        target=$2
        root=${target%/*}
        case "$root" in /tmp/td-devices.????????) ;; *) exit 2 ;; esac
        case "${root#/tmp/td-devices.}" in *[!a-zA-Z0-9]*) exit 2 ;; esac
        test ! -L "$root" && test -d "$root" || exit 2
        test "$(stat -c %u:%a -- "$root")" = "$(id -u):700"
        tmp=$(mktemp -d "$root/build.XXXXXXXX")
        ;;
    ''|--devices) test "$#" -le 1; tmp=$(mktemp -d) ;;
    *) echo "Usage: tests/system.sh [--devices | --build-devices FILE]" >&2; exit 2 ;;
esac
cleanup() {
    if test -n "${child:-}"; then
        kill "$child" 2>/dev/null || :
        wait "$child" 2>/dev/null || :
    fi
    rm -f "$tmp/moc_system.cpp" "$tmp/system-test"
    rmdir "$tmp"
}
trap cleanup EXIT
: "${QT_MOC:=moc}"
"$QT_MOC" SystemServices.h -o "$tmp/moc_system.cpp"
if pkg-config --exists Qt5DBus Qt5Core; then
    set -- $(pkg-config --cflags --libs Qt5DBus Qt5Core)
else
    base=${QT_BASE_INCLUDE:?Install qtbase5-dev}
    set -- -I"$base" -I"$base/QtDBus" -I"$base/QtCore" -l:libQt5DBus.so.5 -l:libQt5Core.so.5
fi
c++ -std=c++17 -DTANDEM_SYSTEM_TEST -fPIC -Wall -Wextra -I. -I"$tmp" tests/system-test.cpp -o "$tmp/system-test" "$@"
if test "$mode" = --build-devices; then
    # Link only into an unused name. The caller owns the temporary test root.
    ln -T -- "$tmp/system-test" "$target"
    exit 0
fi
if test "$mode" = --devices; then
    trap 'exit 1' HUP INT TERM
    "$tmp/system-test" --devices & child=$!
    wait "$child"
    child=
    exit 0
fi
dbus-run-session -- sh -c 'export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"; exec "$1"' isolated "$tmp/system-test"
