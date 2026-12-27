#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
if pkg-config --exists Qt5Core Qt5Gui; then
    read -ra qt <<<"$(pkg-config --cflags --libs Qt5Core Qt5Gui)"
else
    base=${QT_BASE_INCLUDE:?Install qtbase5-dev}
    qt=(-I"$base" -I"$base/QtCore" -I"$base/QtGui" -l:libQt5Gui.so.5 -l:libQt5Core.so.5)
fi
c++ -std=c++17 -O2 -fPIC -Wall -Wextra -I. tests/album-grant.cpp -o "$tmp/test" "${qt[@]}"
"$tmp/test"
