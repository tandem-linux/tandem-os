#!/bin/bash
set -eu
cd "$(dirname "$0")"
if pkg-config --exists Qt6Quick Qt6Qml Qt6QuickControls2 Qt6Gui; then
    read -ra qt <<<"$(pkg-config --cflags --libs Qt6Quick Qt6Qml Qt6QuickControls2 Qt6Gui)"
else
    base=${QT_BASE_INCLUDE:?Install qt6-base-dev}
    decl=${QT_DECL_INCLUDE:?Install qt6-declarative-dev}
    qt=(-I"$base" -I"$base/QtGui" -I"$base/QtCore" -I"$base/QtNetwork" -I"$decl" -I"$decl/QtQuick" -I"$decl/QtQml" -I"$decl/QtQuickControls2"
        -l:libQt6Quick.so.6 -l:libQt6Qml.so.6 -l:libQt6QuickControls2.so.6 -l:libQt6Gui.so.6 -l:libQt6Core.so.6)
fi
moc=${QT_MOC:-}
if [[ -z $moc ]]; then
    if [[ -x /usr/lib/qt6/libexec/moc ]]; then moc=/usr/lib/qt6/libexec/moc
    else moc=$(command -v moc-qt6 || command -v moc || true)
    fi
fi
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
if [[ ${2:-} == --title-blur ]]; then
    scanner=${TANDEM_BLUR_SCANNER:-wayland-scanner}
    xml=${TANDEM_BLUR_XML:-/usr/share/wayland-protocols/staging/ext-background-effect/ext-background-effect-v1.xml}
    qpa=${TANDEM_BLUR_QPA:-}
    if [[ -z $qpa ]]; then
        qpa="$(pkg-config --variable=includedir Qt6Gui)/QtGui/$(pkg-config --modversion Qt6Gui)/QtGui"
    fi
    headers=${TANDEM_BLUR_INCLUDE:-/usr/include}
    "$scanner" client-header "$xml" "$tmp/blur-client.h"
    "$scanner" private-code "$xml" "$tmp/blur-client.c"
    "${CC:-cc}" -std=c11 -fPIC -I"$headers" -c "$tmp/blur-client.c" -o "$tmp/blur.o"
    qt+=(-DTANDEM_TITLE_BLUR -I"$qpa" -I"$headers" -I"$tmp" "$tmp/blur.o" -l:libwayland-client.so.0)
fi
"$moc" ../../apps/desktop/NativeTask.h -o "$tmp/moc_task.cpp"
"${CXX:-c++}" -fPIC -std=c++17 -O2 client.cpp "$tmp/moc_task.cpp" -o "$1" "${qt[@]}"
if [[ ${2:-} == --focus ]]; then
    "${CXX:-c++}" -fPIC -std=c++17 -O2 -Wall -Wextra -Werror focus-observer.cpp -o "$1-focus" "${qt[@]}"
fi
