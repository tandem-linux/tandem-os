#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
tmp=$(mktemp -d /dev/shm/tandem-rss.XXXXXXXX)
trap 'rm -rf -- "$tmp"' EXIT
export TMPDIR="$tmp"
"${QT_MOC:-moc}" WidgetsBackend.h -o "$tmp/moc_widgets.cpp"
if pkg-config --exists Qt5Widgets Qt5Network; then
    read -ra libs <<<"$(pkg-config --cflags --libs Qt5Widgets Qt5Network)"
else
    base=${QT_BASE_INCLUDE:?Install qtbase5-dev}
    libs=(-I"$base" -I"$base/QtWidgets" -I"$base/QtGui" -I"$base/QtCore" -I"$base/QtNetwork"
          -l:libQt5Widgets.so.5 -l:libQt5Gui.so.5 -l:libQt5Network.so.5 -l:libQt5Core.so.5)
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
