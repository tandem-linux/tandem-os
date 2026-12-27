#!/bin/bash
# Build the native application and the matching index service from one index implementation.
set -euo pipefail
cd "$(dirname "$0")"
index=../../services/indexd
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
moc=${QT_MOC:-moc}
modules=(Qt5Core Qt5Gui Qt5Network)
common=(-std=c++17 -O2 -fPIC -pthread -I. -I"$index" -I"$tmp")
if pkg-config --exists "${modules[@]}" sqlite3; then
    read -ra libs <<<"$(pkg-config --cflags --libs "${modules[@]}" sqlite3)"
    read -ra qt <<<"$(pkg-config --cflags --libs Qt5DBus Qt5Quick Qt5Qml Qt5Widgets)"
else
    base=${QT_BASE_INCLUDE:?Install qtbase5-dev and libsqlite3-dev}
    decl=${QT_DECL_INCLUDE:?Install qtdeclarative5-dev}
    libs=(-I"$base" -I"$base/QtGui" -I"$base/QtCore" -I"$base/QtNetwork" -l:libQt5Gui.so.5 -l:libQt5Network.so.5 -l:libQt5Core.so.5 -l:libsqlite3.so.0)
    qt=(-I"$base/QtDBus" -I"$base/QtWidgets" -I"$decl" -I"$decl/QtQuick" -I"$decl/QtQml" -l:libQt5DBus.so.5 -l:libQt5Quick.so.5 -l:libQt5Qml.so.5 -l:libQt5Widgets.so.5)
fi
"$moc" "$index/FileIndex.h" -o "$tmp/moc_fileindex.cpp"
cxx=${CXX:-c++}
"$cxx" "${common[@]}" -c "$index/FileIndex.cpp" -o "$tmp/index.o" "${libs[@]}"
"$cxx" "${common[@]}" "$index/main.cpp" "$tmp/moc_fileindex.cpp" "$tmp/index.o" -o "$tmp/tandem-indexd" "${libs[@]}"
if [[ ${1:-} == --service-only ]];then
    mv "$tmp/tandem-indexd" .
    exit 0
fi
# Native wl_output also catches mode changes with unchanged Qt geometry.
# Auto-enable on development machines with the Qt 5 QPA and Wayland SDKs.
qpa=${TANDEM_OUTPUT_QPA:-${TANDEM_BLUR_QPA:-}}
if [[ -z $qpa ]] && pkg-config --exists Qt5Gui; then
    qpa="$(pkg-config --variable=includedir Qt5Gui)/QtGui/$(pkg-config --modversion Qt5Gui)/QtGui"
fi
headers=${TANDEM_BLUR_INCLUDE:-/usr/include}
if [[ ${TANDEM_BUILD_OUTPUT_WATCH:-auto} == 1 || ( ${TANDEM_BUILD_OUTPUT_WATCH:-auto} == auto &&
      -f "$qpa/qpa/qplatformnativeinterface.h" && -f "$headers/wayland-client.h" ) ]]; then
    common+=(-DTANDEM_BUILD_OUTPUT_WATCH -I"$qpa" -I"$headers")
    qt+=(-l:libwayland-client.so.0)
fi
if [[ ${TANDEM_BUILD_MENU:-0} == 1 ]]; then
    scanner=${TANDEM_BLUR_SCANNER:-wayland-scanner}
    headers=${TANDEM_BLUR_INCLUDE:-/usr/include}
    layer=${TANDEM_LAYER_XML:-/usr/share/wlr-protocols/unstable/wlr-layer-shell-unstable-v1.xml}
    xdg=${TANDEM_XDG_XML:-/usr/share/wayland-protocols/stable/xdg-shell/xdg-shell.xml}
    effect=${TANDEM_BLUR_XML:-/usr/share/wayland-protocols/staging/ext-background-effect/ext-background-effect-v1.xml}
    "$scanner" client-header "$effect" "$tmp/blur-client.h"
    "$scanner" client-header "$layer" "$tmp/layer-client.h"
    # The protocol argument named namespace is a C++ keyword.
    sed -i "s/\\<namespace\\>/layer_namespace/g" "$tmp/layer-client.h"
    for xml in "$layer" "$xdg" "$effect"; do
        name=$(basename "$xml" .xml)
        "$scanner" private-code "$xml" "$tmp/$name.c"
        "${CC:-cc}" -std=c11 -fPIC -I"$headers" -c "$tmp/$name.c" -o "$tmp/$name.o"
        qt+=("$tmp/$name.o")
    done
    "$moc" MenuLayer.h -o "$tmp/moc_menu.cpp"
    common+=(-DTANDEM_BUILD_MENU -I"$headers")
    qt+=(MenuLayer.cpp "$tmp/moc_menu.cpp" -l:libwayland-client.so.0)
fi
"$moc" main.cpp -o "$tmp/main.moc"
"$moc" LoginPreferences.h -o "$tmp/moc_login.cpp"
"$moc" NativeTask.h -o "$tmp/moc_task.cpp"
"$moc" TaskSession.h -o "$tmp/moc_session.cpp"
"$moc" VolumeSession.h -o "$tmp/moc_volume.cpp"
"$moc" InboxSession.h -o "$tmp/moc_inbox.cpp"
"$moc" RenameSession.h -o "$tmp/moc_rename.cpp"
"$moc" FileManagerService.h -o "$tmp/moc_filemanager.cpp"
for pair in WishStream:wish WeatherNetwork:weather SystemServices:system WidgetsBackend:widgets NotificationService:notifications FileOps:fileops FileSupport:filesupport WindowActions:windows IndexClient:indexclient; do
    "$moc" "${pair%:*}.h" -o "$tmp/moc_${pair#*:}.cpp"
done
"$cxx" "${common[@]}" main.cpp WindowActions.cpp LocalAgent.cpp IndexClient.cpp "$tmp/moc_indexclient.cpp" "$tmp/moc_filemanager.cpp" "$tmp/index.o" -o "$tmp/tandem-os" "${qt[@]}" "${libs[@]}"
mv "$tmp/tandem-indexd" "$tmp/tandem-os" .
