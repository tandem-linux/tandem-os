#!/bin/bash
# Produce a local VM payload for offline in-guest upgrade and rollback tests.
set -euo pipefail
[[ $# == 3 ]] || { echo "Usage: package.sh APP_DIR VERSION NEW_OUTPUT.deb" >&2; exit 2; }
here=$(cd -- "$(dirname "$0")" && pwd)
src=${TANDEM_SOURCE:-$here/../tandem-os}
app=$(realpath -e "$1")
version=$2
deb=$3
[[ -x $app/tandem-os && -d $app/qml && -d $app/session && ! -e $deb ]]
dpkg --validate-version "$version"
pkg=$(mktemp -d)
trap 'rm -rf -- "$pkg"' EXIT
install -d -m755 "$pkg"/{DEBIAN,opt/tandem}
chmod 755 "$pkg"
rsync -a "$app/" "$pkg/opt/tandem/"
# Keep each notice with its component. Check staged extras against the
# matching sources and fill in missing notices in older QA payloads only
# inside this private package tree. The regular md5sums cover all four.
licenses=$pkg/opt/tandem/licenses
notice() {
    local file=$1 dest=$licenses/$2
    if [[ ! -s $file || ! -f $file || -L $file || -L $licenses || -L ${dest%/*} || -L $dest ]]; then
        echo "Missing or invalid license: $file (refresh the build sources if needed)" >&2
        exit 1
    fi
    if [[ -e $dest ]] && { [[ ! -f $dest ]] || ! cmp -s "$file" "$dest"; }; then
        echo "Staged license differs from $file. Check the payload source." >&2
        exit 1
    fi
    install -Dm644 -T "$file" "$dest"
}
notice "$here/LICENSE" tandem-distro/LICENSE
notice "$src/LICENSE" tandem-os/LICENSE
notice "$src/services/aci/LICENSE" aci/LICENSE
notice "$src/services/wish-gateway/LICENSE-Go" LICENSE-Go
cat >"$pkg/DEBIAN/control" <<EOF
Package: tandem-desktop-vm
Version: $version
Architecture: amd64
Section: misc
Priority: optional
Maintainer: Tandem VM <local@tandem.invalid>
Conflicts: tandem-os
Depends: libc6 (>= 2.41), libqt5quick5, qtwayland5, libqt5widgets5t64, libqt5svg5, qml-module-qtquick2, qml-module-qtquick-window2, qml-module-qtquick-layouts, qml-module-qtgraphicaleffects, qml-module-qtquick-controls2, qml-module-qtquick-templates2, libsqlite3-0, sway, swayidle, swaylock, libpam-systemd, dbus-user-session, python3, nodejs
Description: Tandem desktop payload for the offline Debian 13 test VM
 Installs the VM desktop files to /opt/tandem. Requires the matching local VM.
EOF
(cd "$pkg" && find opt -type f -print0 | sort -z | xargs -0 md5sum >DEBIAN/md5sums)
dpkg-deb -Zzstd -z5 --root-owner-group --build "$pkg" "$deb"
