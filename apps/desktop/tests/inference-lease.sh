#!/bin/bash
# Qt Core + Network only. No model, user data, system bus or compositor.
set -euo pipefail
cd "$(dirname -- "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir "$tmp/tools"
touch "$tmp/tools/local_wish.py"
if pkg-config --exists Qt6Core Qt6Network;then
    read -ra flags <<<"$(pkg-config --cflags --libs Qt6Core Qt6Network)"
else
    base=${QT_BASE_INCLUDE:?Install qt6-base-dev}
    flags=(-I"$base" -I"$base/QtCore" -I"$base/QtNetwork" -l:libQt6Network.so.6 -l:libQt6Core.so.6)
fi
moc=${QT_MOC:-}
if [ -z "$moc" ]; then
    if [ -x /usr/lib/qt6/libexec/moc ]; then moc=/usr/lib/qt6/libexec/moc
    else moc=$(command -v moc-qt6 || command -v moc || true)
    fi
fi
"$moc" WishStream.h -o "$tmp/moc_wish.cpp"
"${CXX:-c++}" -std=c++17 -fPIC -O1 -Wall -Wextra -I. tests/inference-lease.cpp "$tmp/moc_wish.cpp" "${flags[@]}" -o "$tmp/test"
timeout 25 "$tmp/test"
