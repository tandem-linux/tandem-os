#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
case "${1:-}" in
    --stress) src=tests/index-stress.cpp ;;
    "") src=tests/index-test.cpp ;;
    *) echo 'usage: tests/index.sh [--stress]' >&2;exit 2 ;;
esac
tmp=$(mktemp -d)
trap 'rm -f "$tmp/moc_index.cpp" "$tmp/index-test"; rmdir "$tmp"' EXIT
: "${QT_MOC:=moc}"
index=../../services/indexd
"$QT_MOC" "$index/FileIndex.h" -o "$tmp/moc_index.cpp"
if pkg-config --exists Qt5Gui Qt5Core sqlite3; then
    set -- $(pkg-config --cflags --libs Qt5Gui Qt5Core sqlite3)
else
    base=${QT_BASE_INCLUDE:?Install qtbase5-dev and libsqlite3-dev}
    set -- -I"$base" -I"$base/QtGui" -I"$base/QtCore" -l:libQt5Gui.so.5 -l:libQt5Core.so.5 -l:libsqlite3.so.0
fi
c++ -O2 -std=c++17 -fPIC -Wall -Wextra -I. -I"$index" -I"$tmp" "$src" "$index/FileIndex.cpp" "$tmp/moc_index.cpp" -o "$tmp/index-test" "$@"
if [ -n "${TANDEM_QT_RUNTIME:-}" ];then
    export LD_LIBRARY_PATH="$TANDEM_QT_RUNTIME/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    export QT_PLUGIN_PATH="$TANDEM_QT_RUNTIME/plugins"
fi
QT_QPA_PLATFORM=offscreen "$tmp/index-test"
