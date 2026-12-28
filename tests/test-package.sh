#!/bin/bash
# Exercise both three-argument package paths without an installed package or VM.
set -euo pipefail
here=$(cd -- "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
cd "$tmp"
mkdir -p distro tandem-os/services/{aci,wish-gateway} app/{qml,session}
cp "$here/package.sh" distro/
echo distro > distro/LICENSE
echo desktop > tandem-os/LICENSE
echo aci > tandem-os/services/aci/LICENSE
echo go > tandem-os/services/wish-gateway/LICENSE-Go
echo locker > app/session/swaylock.LICENSE
echo fixture > app/tandem-os
chmod 755 app/tandem-os

check_package() {
    local name=$1 licenses=$1/opt/tandem/licenses src=${TANDEM_SOURCE:-tandem-os}
    bash distro/package.sh app 1.0 "$name.deb"
    dpkg-deb --raw-extract "$name.deb" "$name"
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
