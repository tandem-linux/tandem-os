#!/bin/bash
# Persistent desktop state only. No user session, network or display required.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
if pkg-config --exists Qt5Core; then
    read -ra qt <<<"$(pkg-config --cflags --libs Qt5Core)"
else
    base=${QT_BASE_INCLUDE:?Install qtbase5-dev}
    qt=(-I"$base" -I"$base/QtCore" -l:libQt5Core.so.5)
fi
"${CXX:-c++}" -std=c++17 -O2 -fPIC -Wall -Wextra -I. tests/session-layout.cpp -o "$tmp/test" "${qt[@]}"
HOME="$tmp" TMPDIR="$tmp" XDG_CONFIG_HOME="$tmp" "$tmp/test"
