#!/bin/bash
# Build a synthetic broker and login1 fixture in a private, disposable profile.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
index=../../services/indexd
moc=${QT_MOC:-}
if [ -z "$moc" ]; then
    if [ -x /usr/lib/qt6/libexec/moc ]; then moc=/usr/lib/qt6/libexec/moc
    else moc=$(command -v moc-qt6 || command -v moc || true)
    fi
fi
for h in SystemServices TaskSession VolumeSession IndexClient "$index/FileIndex"; do
    "$moc" "$h.h" -o "$tmp/moc_${h##*/}.cpp"
done
read -ra libs <<<"$(pkg-config --cflags --libs Qt6Quick Qt6Core Qt6DBus Qt6Network sqlite3)"
cxx=("${CXX:-c++}" -std=c++17 -fPIC -pthread -I. -I"$index" -DTANDEM_SYSTEM_TEST)
"${cxx[@]}" tests/window-session.cpp -o "$tmp/login" "${libs[@]}"
"${cxx[@]}" tests/task-session-test.cpp IndexClient.cpp "$index/FileIndex.cpp" "$tmp"/moc_*.cpp \
    -o "$tmp/test" "${libs[@]}"
ln -s test "$tmp/tandem-tasks"
ln -s test "$tmp/aci-manager"
cd "$tmp"
unset DBUS_SYSTEM_BUS_ADDRESS DBUS_SESSION_BUS_ADDRESS DISPLAY WAYLAND_DISPLAY TANDEM_TEST_TOOLS
export HOME="$tmp/home" XDG_RUNTIME_DIR="$tmp/run" XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache"
mkdir -m 700 "$HOME" "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME"
export TANDEM_WINDOW_TEST=isolated TANDEM_TEST_ROOT="$tmp" TANDEM_INDEX_MODE=service
dbus-run-session -- bash -ec '
    export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
    ./login & child=$!
    trap "kill $child 2>/dev/null || :; wait $child || :" EXIT
    ./test
'
