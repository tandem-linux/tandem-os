#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
if pkg-config --exists Qt6Core Qt6Gui; then
    read -ra qt <<<"$(pkg-config --cflags --libs Qt6Core Qt6Gui)"
else
    base=${QT_BASE_INCLUDE:?Install qt6-base-dev}
    qt=(-I"$base" -I"$base/QtCore" -I"$base/QtGui" -l:libQt6Gui.so.6 -l:libQt6Core.so.6)
fi
c++ -std=c++17 -O2 -fPIC -Wall -Wextra -I. tests/album-grant.cpp -o "$tmp/test" "${qt[@]}"
"$tmp/test"
