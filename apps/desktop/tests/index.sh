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
moc=${QT_MOC:-}
if [ -z "$moc" ]; then
    if [ -x /usr/lib/qt6/libexec/moc ]; then moc=/usr/lib/qt6/libexec/moc
    else moc=$(command -v moc-qt6 || command -v moc || true)
    fi
fi
index=../../services/indexd
"$moc" "$index/FileIndex.h" -o "$tmp/moc_index.cpp"
if pkg-config --exists Qt6Gui Qt6Core sqlite3; then
    set -- $(pkg-config --cflags --libs Qt6Gui Qt6Core sqlite3)
else
    base=${QT_BASE_INCLUDE:?Install qt6-base-dev and libsqlite3-dev}
    set -- -I"$base" -I"$base/QtGui" -I"$base/QtCore" -l:libQt6Gui.so.6 -l:libQt6Core.so.6 -l:libsqlite3.so.0
fi
c++ -O2 -std=c++17 -fPIC -Wall -Wextra -I. -I"$index" -I"$tmp" "$src" "$index/FileIndex.cpp" "$tmp/moc_index.cpp" -o "$tmp/index-test" "$@"
if [ -n "${TANDEM_QT_RUNTIME:-}" ];then
    export LD_LIBRARY_PATH="$TANDEM_QT_RUNTIME/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    export QT_PLUGIN_PATH="$TANDEM_QT_RUNTIME/plugins"
fi
QT_QPA_PLATFORM=offscreen "$tmp/index-test"
