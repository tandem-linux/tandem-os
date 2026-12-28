#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
tmp=$(mktemp -d /dev/shm/tandem-rss.XXXXXXXX)
trap 'rm -rf -- "$tmp"' EXIT
export TMPDIR="$tmp"
moc=${QT_MOC:-}
if [ -z "$moc" ]; then
    if [ -x /usr/lib/qt6/libexec/moc ]; then moc=/usr/lib/qt6/libexec/moc
    else moc=$(command -v moc-qt6 || command -v moc || true)
    fi
fi
"$moc" WidgetsBackend.h -o "$tmp/moc_widgets.cpp"
if pkg-config --exists Qt6Widgets Qt6Network; then
    read -ra libs <<<"$(pkg-config --cflags --libs Qt6Widgets Qt6Network)"
else
    base=${QT_BASE_INCLUDE:?Install qt6-base-dev}
    libs=(-I"$base" -I"$base/QtWidgets" -I"$base/QtGui" -I"$base/QtCore" -I"$base/QtNetwork"
          -l:libQt6Widgets.so.6 -l:libQt6Gui.so.6 -l:libQt6Network.so.6 -l:libQt6Core.so.6)
fi
"${CXX:-c++}" -std=c++17 -fPIC -Wall -Wextra -I. -I"$tmp" tests/rss-test.cpp -o "$tmp/test" "${libs[@]}"
isolate=(bwrap --unshare-all --die-with-parent --new-session --clearenv
    --ro-bind /usr /usr --symlink usr/lib /lib --symlink usr/lib64 /lib64 --symlink usr/bin /bin
    --dev /dev --proc /proc --tmpfs /tmp --setenv HOME /tmp --setenv LANG C.UTF-8
    --ro-bind "$tmp/test" /rss-test)
if [[ -n ${TANDEM_QT_RUNTIME:-} ]]; then
    isolate+=(--ro-bind "$TANDEM_QT_RUNTIME/lib" /qt --setenv LD_LIBRARY_PATH /qt)
fi
"${isolate[@]}" /rss-test --offline
"${isolate[@]}" /rss-test
