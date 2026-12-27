#!/bin/bash
set -euo pipefail
umask 077
[[ $# == 1 ]] || { echo 'Usage: screen-fixture.sh NEW_DIRECTORY' >&2; exit 1; }
dest=$(realpath -m "$1")
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -f -- "$tmp/render"; rmdir "$tmp"' EXIT
if pkg-config --exists Qt5Gui Qt5Core; then
    read -ra libs <<<"$(pkg-config --cflags --libs Qt5Gui Qt5Core)"
else
    base=${QT_BASE_INCLUDE:?Install qtbase5-dev}
    libs=(-I"$base" -I"$base/QtGui" -I"$base/QtCore" -l:libQt5Gui.so.5 -l:libQt5Core.so.5)
fi
c++ -std=c++17 -O2 -fPIC -Wall -Wextra screen-fixture.cpp -o "$tmp/render" "${libs[@]}"
if [[ -n ${TANDEM_QT_RUNTIME:-} ]]; then
    export LD_LIBRARY_PATH="$TANDEM_QT_RUNTIME/lib" QT_PLUGIN_PATH="$TANDEM_QT_RUNTIME/plugins"
fi
mkdir -m700 "$dest"
python3 -IB -c 'import json; print("\n".join(row[0] for row in json.load(open("screen-cases.json"))))' |
    XDG_RUNTIME_DIR="$tmp" QT_QPA_PLATFORM=offscreen "$tmp/render" "$dest"
