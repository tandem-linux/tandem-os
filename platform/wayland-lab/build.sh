#!/bin/bash
set -eu
cd "$(dirname "$0")"
if pkg-config --exists Qt5Quick Qt5Qml Qt5Gui; then
    read -ra qt <<<"$(pkg-config --cflags --libs Qt5Quick Qt5Qml Qt5Gui)"
else
    base=${QT_BASE_INCLUDE:?Install qtbase5-dev}
    decl=${QT_DECL_INCLUDE:?Install qtdeclarative5-dev}
    qt=(-I"$base" -I"$base/QtGui" -I"$base/QtCore" -I"$base/QtNetwork" -I"$decl" -I"$decl/QtQuick" -I"$decl/QtQml"
        -l:libQt5Quick.so.5 -l:libQt5Qml.so.5 -l:libQt5Gui.so.5 -l:libQt5Core.so.5)
fi
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
if [[ ${2:-} == --title-blur ]]; then
    scanner=${TANDEM_BLUR_SCANNER:-wayland-scanner}
    xml=${TANDEM_BLUR_XML:-/usr/share/wayland-protocols/staging/ext-background-effect/ext-background-effect-v1.xml}
    qpa=${TANDEM_BLUR_QPA:-}
    if [[ -z $qpa ]]; then
        qpa="$(pkg-config --variable=includedir Qt5Gui)/QtGui/$(pkg-config --modversion Qt5Gui)/QtGui"
    fi
    headers=${TANDEM_BLUR_INCLUDE:-/usr/include}
    "$scanner" client-header "$xml" "$tmp/blur-client.h"
    "$scanner" private-code "$xml" "$tmp/blur-client.c"
    "${CC:-cc}" -std=c11 -fPIC -I"$headers" -c "$tmp/blur-client.c" -o "$tmp/blur.o"
    qt+=(-DTANDEM_TITLE_BLUR -I"$qpa" -I"$headers" -I"$tmp" "$tmp/blur.o" -l:libwayland-client.so.0)
fi
"${QT_MOC:-moc}" ../../apps/desktop/NativeTask.h -o "$tmp/moc_task.cpp"
"${CXX:-c++}" -fPIC -std=c++17 -O2 client.cpp "$tmp/moc_task.cpp" -o "$1" "${qt[@]}"
if [[ ${2:-} == --focus ]]; then
    "${CXX:-c++}" -fPIC -std=c++17 -O2 -Wall -Wextra -Werror focus-observer.cpp -o "$1-focus" "${qt[@]}"
fi
