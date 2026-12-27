#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -f "$tmp/moc_widgets.cpp" "$tmp/widgets-test"; rmdir "$tmp"' EXIT
: "${QT_MOC:=moc}"
"$QT_MOC" WidgetsBackend.h -o "$tmp/moc_widgets.cpp"
if pkg-config --exists Qt5Widgets Qt5Network; then
    set -- $(pkg-config --cflags --libs Qt5Widgets Qt5Network)
else
    base=${QT_BASE_INCLUDE:?Install qtbase5-dev}
    set -- -I"$base" -I"$base/QtWidgets" -I"$base/QtGui" -I"$base/QtCore" -I"$base/QtNetwork" \
        -l:libQt5Widgets.so.5 -l:libQt5Gui.so.5 -l:libQt5Core.so.5 -l:libQt5Network.so.5
fi
c++ -std=c++17 -fPIC -Wall -Wextra -I. -I"$tmp" tests/widgets-test.cpp -o "$tmp/widgets-test" "$@"
if [ -n "${TANDEM_QT_RUNTIME:-}" ]; then
    export LD_LIBRARY_PATH="$TANDEM_QT_RUNTIME/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    export QT_PLUGIN_PATH="$TANDEM_QT_RUNTIME/plugins"
fi
QT_QPA_PLATFORM=offscreen "$tmp/widgets-test"
