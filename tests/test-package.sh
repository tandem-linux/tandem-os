#!/bin/bash
# Exercise both three-argument package paths without an installed package or VM.
set -euo pipefail
here=$(cd -- "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
cd "$tmp"
mkdir -p distro tandem-os/services/{aci,wish-gateway} app/{qml,session}
cp "$here"/{package.sh,qt6-runtime} distro/
echo distro > distro/LICENSE
echo desktop > tandem-os/LICENSE
echo aci > tandem-os/services/aci/LICENSE
echo go > tandem-os/services/wish-gateway/LICENSE-Go
echo locker > app/session/swaylock.LICENSE
# Tiny linked probes keep this test independent of a host Qt installation.
# They never run. Only the ELF soname and symbol version are relevant.
probe() {
    local version=$1 lib=$2 name=$3
    echo "Qt_$version { global: qt_version_tag; };" > map
    echo 'int qt_version_tag(void) { return 0; }' |
        cc -x c - -fPIC -shared -Wl,-soname,"$lib",--version-script=map -o stub.so
    echo 'extern int qt_version_tag(void); int main(void) { return qt_version_tag(); }' |
        cc -x c - -x none ./stub.so -o "$name"
}
mkdir -p app/qml/shaders
for shader in blur frame glass; do
    echo 'test fixture' >"app/qml/shaders/$shader.frag"
    echo 'test fixture' >"app/qml/shaders/$shader.frag.qsb"
done
probe 6.8 libQt6Core.so.6 app/tandem-os
for pair in "5.15 libQt5Core.so.5" "6.10 libQt6Core.so.6"; do
    probe "${pair% *}" "${pair#* }" app/tandem-indexd
    if bash distro/package.sh app 1.0 invalid.deb 2>error; then exit 1; fi
    grep -q 'Rebuild tandem-indexd' error
    [[ ! -e invalid.deb ]]
done
cp app/tandem-os app/tandem-indexd
touch -d 2000-01-01 app/qml/shaders/blur.frag.qsb
if bash distro/package.sh app 1.0 invalid.deb 2>error; then exit 1; fi
grep -q 'Missing or stale shader' error
[[ ! -e invalid.deb ]]
touch app/qml/shaders/blur.frag.qsb

check_package() {
    local name=$1 licenses=$1/opt/tandem/licenses src=${TANDEM_SOURCE:-tandem-os}
    bash distro/package.sh app 1.0 "$name.deb"
    dpkg-deb --raw-extract "$name.deb" "$name"
    local deps
    deps=$(dpkg-deb -f "$name.deb" Depends)
    [[ $deps != *qt5* && $deps != *qtwayland5* && $deps != *qml-module-* ]]
    while read -r pkg; do [[ ", $deps, " == *", $pkg, "* ]]; done <distro/qt6-runtime
    cmp distro/LICENSE "$licenses/tandem-distro/LICENSE"
    cmp "$src/LICENSE" "$licenses/tandem-os/LICENSE"
    cmp "$src/services/aci/LICENSE" "$licenses/aci/LICENSE"
    cmp "$src/services/wish-gateway/LICENSE-Go" "$licenses/LICENSE-Go"
    cmp app/session/swaylock.LICENSE "$name/opt/tandem/session/swaylock.LICENSE"
    (cd "$name" && md5sum -c --quiet DEBIAN/md5sums)
    [[ $(grep -c '  opt/tandem/licenses/' "$name/DEBIAN/md5sums") == 4 ]]
}

# A previously extracted desktop without staged notices must stay untouched.
unset TANDEM_SOURCE
check_package legacy
[[ ! -e app/licenses ]]

# The image builder passes an explicit snapshot. Use distinct component texts
# so a fallback to the adjacent checkout or standalone ACI tree would fail.
export TANDEM_SOURCE="$tmp/build snapshot"
cp -r tandem-os "$TANDEM_SOURCE"
echo snapshot > "$TANDEM_SOURCE/LICENSE"
echo embedded > "$TANDEM_SOURCE/services/aci/LICENSE"
install -Dm644 "$TANDEM_SOURCE/services/aci/LICENSE" app/licenses/aci/LICENSE
install -Dm644 "$TANDEM_SOURCE/services/wish-gateway/LICENSE-Go" app/licenses/LICENSE-Go
check_package staged
echo different > app/licenses/aci/LICENSE
if bash distro/package.sh app 1.0 mixed.deb 2>error; then exit 1; fi
grep -q 'Staged license differs' error
[[ ! -e mixed.deb ]]
echo 'PASS separate distro, desktop, ACI and Go notices, staged source checks and package integrity'
