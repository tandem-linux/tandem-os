#!/bin/bash
# Qt Core + Network only. No model, user data, system bus or compositor.
set -euo pipefail
cd "$(dirname -- "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir "$tmp/tools"
touch "$tmp/tools/local_wish.py"
if pkg-config --exists Qt5Core Qt5Network;then
    read -ra flags <<<"$(pkg-config --cflags --libs Qt5Core Qt5Network)"
else
    base=${QT_BASE_INCLUDE:?Install qtbase5-dev}
    flags=(-I"$base" -I"$base/QtCore" -I"$base/QtNetwork" -l:libQt5Network.so.5 -l:libQt5Core.so.5)
fi
"${QT_MOC:-moc}" WishStream.h -o "$tmp/moc_wish.cpp"
"${CXX:-c++}" -std=c++17 -fPIC -O1 -Wall -Wextra -I. tests/inference-lease.cpp "$tmp/moc_wish.cpp" "${flags[@]}" -o "$tmp/test"
timeout 25 "$tmp/test"
