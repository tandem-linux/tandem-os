#!/bin/bash
# Build the native application and the matching index service from one index implementation.
set -euo pipefail
cd "$(dirname "$0")"
index=../../services/indexd
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
moc=${QT_MOC:-}
if [[ -z $moc ]]; then
    if [[ -x /usr/lib/qt6/libexec/moc ]]; then moc=/usr/lib/qt6/libexec/moc
    else moc=$(command -v moc-qt6 || command -v moc || true)
    fi
fi
[[ -n $moc ]] || { echo 'Missing Qt 6 moc: install qt6-base-dev-tools or set QT_MOC' >&2; exit 1; }
modules=(Qt6Core Qt6Gui Qt6Network)
common=(-std=c++17 -O2 -fPIC -pthread -I. -I"$index" -I"$tmp")
if pkg-config --exists "${modules[@]}" sqlite3; then
    read -ra libs <<<"$(pkg-config --cflags --libs "${modules[@]}" sqlite3)"
    read -ra qt <<<"$(pkg-config --cflags --libs Qt6DBus Qt6Quick Qt6Qml Qt6QuickControls2 Qt6Widgets)"
else
    base=${QT_BASE_INCLUDE:?Install qt6-base-dev and libsqlite3-dev}
    decl=${QT_DECL_INCLUDE:?Install qt6-declarative-dev}
    libs=(-I"$base" -I"$base/QtGui" -I"$base/QtCore" -I"$base/QtNetwork" -l:libQt6Gui.so.6 -l:libQt6Network.so.6 -l:libQt6Core.so.6 -l:libsqlite3.so.0)
    qt=(-I"$base/QtDBus" -I"$base/QtWidgets" -I"$decl" -I"$decl/QtQuick" -I"$decl/QtQml" -I"$decl/QtQuickControls2" -l:libQt6DBus.so.6 -l:libQt6Quick.so.6 -l:libQt6Qml.so.6 -l:libQt6QuickControls2.so.6 -l:libQt6Widgets.so.6)
fi
"$moc" "$index/FileIndex.h" -o "$tmp/moc_fileindex.cpp"
cxx=${CXX:-c++}
"$cxx" "${common[@]}" -c "$index/FileIndex.cpp" -o "$tmp/index.o" "${libs[@]}"
"$cxx" "${common[@]}" "$index/main.cpp" "$tmp/moc_fileindex.cpp" "$tmp/index.o" -o "$tmp/tandem-indexd" "${libs[@]}"
if [[ ${1:-} == --service-only ]];then
    mv "$tmp/tandem-indexd" .
    exit 0
fi
qsb=${QT_QSB:-}
if [[ -z $qsb ]]; then
    if [[ -x /usr/lib/qt6/bin/qsb ]]; then qsb=/usr/lib/qt6/bin/qsb
    else qsb=$(command -v qsb || command -v qsb-qt6 || true)
    fi
fi
if [[ -n $qsb ]]; then
    for frag in qml/shaders/*.frag; do
        if [[ ! -f "$frag.qsb" || "$frag" -nt "$frag.qsb" ]]; then
            "$qsb" --glsl "100 es,120,150" --hlsl 50 --msl 12 -o "$frag.qsb" "$frag"
        fi
    done
else
    for frag in qml/shaders/*.frag; do
        [[ -f "$frag.qsb" ]] || { echo 'Missing Qt 6 shader baker (qsb): install qt6-shader-baker or set QT_QSB' >&2; exit 1; }
    done
fi
# Native wl_output also catches mode changes with unchanged Qt geometry.
# Auto-enable on development machines with the Wayland client SDK.
headers=${TANDEM_BLUR_INCLUDE:-/usr/include}
if [[ ${TANDEM_BUILD_OUTPUT_WATCH:-auto} == 1 || ( ${TANDEM_BUILD_OUTPUT_WATCH:-auto} == auto &&
      -f "$headers/wayland-client.h" ) ]]; then
    common+=(-DTANDEM_BUILD_OUTPUT_WATCH -I"$headers")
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
"$moc" CalendarFileSession.h -o "$tmp/moc_calendar_file.cpp"
"$moc" FileManagerService.h -o "$tmp/moc_filemanager.cpp"
for pair in WishStream:wish WeatherNetwork:weather SystemServices:system WidgetsBackend:widgets NotificationService:notifications FileOps:fileops FileSupport:filesupport WindowActions:windows IndexClient:indexclient; do
    "$moc" "${pair%:*}.h" -o "$tmp/moc_${pair#*:}.cpp"
done
"$cxx" "${common[@]}" main.cpp WindowActions.cpp LocalAgent.cpp IndexClient.cpp "$tmp/moc_indexclient.cpp" "$tmp/moc_filemanager.cpp" "$tmp/index.o" -o "$tmp/tandem-os" "${qt[@]}" "${libs[@]}"
mv "$tmp/tandem-indexd" "$tmp/tandem-os" .
