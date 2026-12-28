#!/bin/bash
set -euo pipefail
[[ $# == 0 || ( $# == 1 && $1 == --live ) ]] || { echo "usage: tests/weather.sh [--live]" >&2; exit 2; }
cd "$(dirname "$0")/.."
umask 077
tmp=$(mktemp -d /dev/shm/tandem-weather.XXXXXXXX)
trap 'rm -rf -- "$tmp"' EXIT
export TMPDIR="$tmp"
cp qml/{WeatherStore.qml,WidgetData.js} tests/weather-test.qml "$tmp/"
moc=${QT_MOC:-}
if [ -z "$moc" ]; then
    if [ -x /usr/lib/qt6/libexec/moc ]; then moc=/usr/lib/qt6/libexec/moc
    else moc=$(command -v moc-qt6 || command -v moc || true)
    fi
fi
"$moc" WeatherNetwork.h -o "$tmp/moc_weather.cpp"
if pkg-config --exists Qt6Quick Qt6Qml Qt6Gui Qt6Network; then
    read -ra libs <<<"$(pkg-config --cflags --libs Qt6Quick Qt6Qml Qt6Gui Qt6Network)"
else
    base=${QT_BASE_INCLUDE:?Install qt6-base-dev}
    decl=${QT_DECL_INCLUDE:?Install qt6-declarative-dev}
    libs=(-I"$base" -I"$base/QtCore" -I"$base/QtGui" -I"$base/QtNetwork" -I"$decl" -I"$decl/QtQml"
          -l:libQt6Quick.so.6 -l:libQt6Qml.so.6 -l:libQt6Gui.so.6 -l:libQt6Network.so.6 -l:libQt6Core.so.6)
fi
"${CXX:-c++}" -std=c++17 -fPIC -Wall -Wextra -I. -I"$tmp" tests/weather-test.cpp -o "$tmp/test" "${libs[@]}"
runtime=()
if [[ -n ${TANDEM_QT_RUNTIME:-} ]]; then
    runtime=(LD_LIBRARY_PATH="$TANDEM_QT_RUNTIME/lib" QT_PLUGIN_PATH="$TANDEM_QT_RUNTIME/plugins"
             QML_IMPORT_PATH="$TANDEM_QT_RUNTIME/qml")
fi
if [[ ${1:-} == --live ]]; then
    proxy=${https_proxy:-${HTTPS_PROXY:-${all_proxy:-${ALL_PROXY:-}}}}
    if [[ -n $proxy ]]; then
        # Forward only an anonymous proxy endpoint and its bypass rules.
        route='^(https?|socks5h?)://([[:alnum:].-]+|\[[[:xdigit:]:]+\])(:[0-9]+)?/?$'
        [[ $proxy =~ $route ]] || { echo "Unsupported proxy" >&2; exit 2; }
        exceptions=${no_proxy:-${NO_PROXY:-}}
        rules='^[][[:alnum:].,*:/_ -]*$'
        [[ $exceptions =~ $rules ]] || { echo "Unsupported no_proxy" >&2; exit 2; }
        runtime+=(https_proxy="$proxy" no_proxy="$exceptions")
    fi
fi
cd "$tmp"
env -i HOME="$tmp" TMPDIR="$tmp" XDG_RUNTIME_DIR="$tmp" PATH=/usr/bin:/bin LANG=C.UTF-8 TZ=UTC \
    DBUS_SESSION_BUS_ADDRESS="unix:path=$tmp/absent" DBUS_SYSTEM_BUS_ADDRESS="unix:path=$tmp/absent" \
    QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QML_DISABLE_DISK_CACHE=1 \
    "${runtime[@]}" ./test "$@"
