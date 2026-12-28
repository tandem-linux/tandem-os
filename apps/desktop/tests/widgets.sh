#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -f "$tmp/moc_widgets.cpp" "$tmp/widgets-test"; rmdir "$tmp"' EXIT
moc=${QT_MOC:-}
if [ -z "$moc" ]; then
    if [ -x /usr/lib/qt6/libexec/moc ]; then moc=/usr/lib/qt6/libexec/moc
    else moc=$(command -v moc-qt6 || command -v moc || true)
    fi
fi
"$moc" WidgetsBackend.h -o "$tmp/moc_widgets.cpp"
if pkg-config --exists Qt6Widgets Qt6Network; then
    set -- $(pkg-config --cflags --libs Qt6Widgets Qt6Network)
else
    base=${QT_BASE_INCLUDE:?Install qt6-base-dev}
    set -- -I"$base" -I"$base/QtWidgets" -I"$base/QtGui" -I"$base/QtCore" -I"$base/QtNetwork" \
        -l:libQt6Widgets.so.6 -l:libQt6Gui.so.6 -l:libQt6Core.so.6 -l:libQt6Network.so.6
fi
c++ -std=c++17 -fPIC -Wall -Wextra -I. -I"$tmp" tests/widgets-test.cpp -o "$tmp/widgets-test" "$@"
if [ -n "${TANDEM_QT_RUNTIME:-}" ]; then
    export LD_LIBRARY_PATH="$TANDEM_QT_RUNTIME/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    export QT_PLUGIN_PATH="$TANDEM_QT_RUNTIME/plugins"
fi
QT_QPA_PLATFORM=offscreen "$tmp/widgets-test"
