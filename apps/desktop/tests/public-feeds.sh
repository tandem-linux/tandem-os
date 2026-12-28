#!/bin/bash
# Opt-in, fixed public sources, with the same curl path as the news card.
set -euo pipefail
umask 077
[[ $# == 1 && ( $1 == --niri || $1 == --debian || $1 == --pyside ) ]] ||
    { echo "Usage: bash tests/public-feeds.sh --pyside | --niri | --debian" >&2; exit 2; }
cd "$(dirname "$0")/.."
tmp=$(mktemp -d /dev/shm/tandem-public-feeds.XXXXXXXX)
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
"${CXX:-c++}" -std=c++17 -fPIC -Wall -Wextra -I. -I"$tmp" tests/public-feeds.cpp -o "$tmp/test" "${libs[@]}"
isolate=(bwrap --unshare-all --share-net --unshare-user --disable-userns
    --die-with-parent --new-session --cap-drop ALL --clearenv
    --ro-bind /usr /usr --symlink usr/lib /lib --symlink usr/lib64 /lib64 --symlink usr/bin /bin
    --dev /dev --proc /proc --tmpfs /tmp --dir /tmp/home --chdir /tmp/home
    --setenv HOME /tmp/home --setenv TMPDIR /tmp --setenv LANG C.UTF-8
    --ro-bind /etc/resolv.conf /etc/resolv.conf
    --ro-bind /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
    --ro-bind "$tmp/test" /feed-test)
if [[ -n ${TANDEM_QT_RUNTIME:-} ]]; then
    isolate+=(--ro-bind "$TANDEM_QT_RUNTIME/lib" /qt --setenv LD_LIBRARY_PATH /qt)
fi
proxy=${https_proxy:-${HTTPS_PROXY:-}}
if [[ -n $proxy ]]; then
    [[ $proxy =~ ^https?://[[:alnum:].-]+(:[0-9]+)?/?$ ]] ||
        { echo "Unsupported HTTPS proxy format" >&2; exit 2; }
    # Resolve only the configured proxy. Do not expose the host's /etc/hosts
    # or any other private aliases to the test or the curl subprocess.
    env -i ROUTE="$proxy" /usr/bin/python3 -IB - >"$tmp/proxy-hosts" <<'PY'
import ipaddress, os, socket, urllib.parse
host = urllib.parse.urlsplit(os.environ["ROUTE"]).hostname
try:
    addresses = socket.getaddrinfo(host, None, type=socket.SOCK_STREAM)
except OSError:
    raise SystemExit("Could not resolve HTTPS proxy")
for address in {entry[4][0] for entry in addresses}:
    print(ipaddress.ip_address(address), host)
PY
    isolate+=(--setenv https_proxy "$proxy" --ro-bind "$tmp/proxy-hosts" /etc/hosts)
fi
timeout 18 "${isolate[@]}" --remount-ro / -- /feed-test "$1"
