#!/bin/bash
# Persistent desktop state only. No user session, network or display required.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
if pkg-config --exists Qt6Core; then
    read -ra qt <<<"$(pkg-config --cflags --libs Qt6Core)"
else
    base=${QT_BASE_INCLUDE:?Install qt6-base-dev}
    qt=(-I"$base" -I"$base/QtCore" -l:libQt6Core.so.6)
fi
"${CXX:-c++}" -std=c++17 -O2 -fPIC -Wall -Wextra -I. tests/session-layout.cpp -o "$tmp/test" "${qt[@]}"
HOME="$tmp" TMPDIR="$tmp" XDG_CONFIG_HOME="$tmp" "$tmp/test"
