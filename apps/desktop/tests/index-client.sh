#!/bin/sh
# Uses QCoreApplication. No desktop, user bus or systemd socket required.
set -eu
cd "$(dirname "$0")/.."
umask 077
tmp=$(mktemp -d /tmp/tandem-index-client.XXXXXXXX)
trap 'rm -rf -- "$tmp"' EXIT
index=../../services/indexd
moc=${QT_MOC:-moc}
"$moc" IndexClient.h -o "$tmp/moc_client.cpp"
"$moc" "$index/FileIndex.h" -o "$tmp/moc_index.cpp"
if pkg-config --exists Qt5Core Qt5Gui Qt5Network sqlite3; then
    set -- $(pkg-config --cflags --libs Qt5Core Qt5Gui Qt5Network sqlite3)
else
    base=${QT_BASE_INCLUDE:?Install qtbase5-dev and libsqlite3-dev}
    set -- -I"$base" -I"$base/QtCore" -I"$base/QtGui" -I"$base/QtNetwork" \
        -l:libQt5Network.so.5 -l:libQt5Gui.so.5 -l:libQt5Core.so.5 -l:libsqlite3.so.0
fi
export TMPDIR="$tmp"
"${CXX:-c++}" -std=c++17 -fPIC -Wall -Wextra -I. -I"$index" \
    tests/index-client-test.cpp IndexClient.cpp "$index/FileIndex.cpp" \
    "$tmp/moc_client.cpp" "$tmp/moc_index.cpp" -o "$tmp/test" "$@"
if [ -n "${TANDEM_QT_RUNTIME:-}" ]; then
    export LD_LIBRARY_PATH="$TANDEM_QT_RUNTIME/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi
"$tmp/test"
