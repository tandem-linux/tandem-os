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
# An update can also come from an extracted VM package, outside image.sh.
# Inspect it without running the staged binaries. Debian 13 ships Qt 6.8.
for name in tandem-os tandem-indexd; do
    bin=$app/$name
    [[ -f $bin && -x $bin && ! -L $bin ]] || { echo "Missing $name" >&2; exit 1; }
    header=$(LC_ALL=C readelf -hW "$bin")
    libs=$(LC_ALL=C readelf -dW "$bin")
    abi=$(LC_ALL=C readelf -VW "$bin" | sed -nE 's/.*Name: Qt_(6\.[0-9]+) .*/\1/p' | sort -V | tail -1)
    if [[ $header != *ELF64* || $header != *'Advanced Micro Devices X86-64'* ||
          $libs != *'[libQt6Core.so.6]'* || $libs == *libQt5* || $abi != 6.8 ||
          $libs == *'(RPATH)'* || $libs == *'(RUNPATH)'* ]]; then
        echo "Rebuild $name with Debian 13 system Qt 6.8 before packaging" >&2
        exit 1
    fi
done
for shader in blur frame glass; do
    frag=$app/qml/shaders/$shader.frag
    [[ -s $frag && ! -L $frag && -s $frag.qsb && ! -L $frag.qsb && ! $frag -nt $frag.qsb ]] ||
        { echo "Missing or stale shader: $shader.frag.qsb" >&2; exit 1; }
done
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
# The same manifest provisions a fresh Debian root and an in-guest update.
qt_deps=$(paste -sd, "$here/qt6-runtime")
[[ $qt_deps == *libqt6quick6* && $qt_deps == *qt6-wayland* ]]
cat >"$pkg/DEBIAN/control" <<EOF
Package: tandem-desktop-vm
Version: $version
Architecture: amd64
Section: misc
Priority: optional
Maintainer: Tandem VM <local@tandem.invalid>
Conflicts: tandem-os
Depends: libc6 (>= 2.41), ${qt_deps//,/, }, libsqlite3-0, sway, swayidle, swaylock, libpam-systemd, dbus-user-session, python3, nodejs
Description: Tandem desktop payload for the offline Debian 13 test VM
 Installs the VM desktop files to /opt/tandem. Requires the matching local VM.
EOF
(cd "$pkg" && find opt -type f -print0 | sort -z | xargs -0 md5sum >DEBIAN/md5sums)
dpkg-deb -Zzstd -z5 --root-owner-group --build "$pkg" "$deb"
