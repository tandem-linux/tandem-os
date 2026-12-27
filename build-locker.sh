#!/bin/bash
# Compile the same login locker in a disposable Debian overlay. The VM build
# root never receives extra build dependencies or generated user settings.
set -euo pipefail
if [[ $EUID != 0 || $# != 1 || ! -f $1 ]]; then
    echo 'Usage: sudo bash build-locker.sh /path/to/swaylock_1.8.2.orig.tar.gz' >&2
    exit 2
fi
work=/var/tmp/tandem-login-build
here=$(cd -- "$(dirname "$0")" && pwd -P)
src=$(realpath -e -- "${TANDEM_SOURCE:-$here/../tandem-os}/platform/session/locker")
archive=$(realpath -e -- "$1")
root=$work/root
[[ $(realpath -e "$root") == "$root" && $(stat -c %u:%a "$work") == 0:700 &&
   -x $root/usr/sbin/policy-rc.d && -f $root/etc/debian_version ]]
grep -q '^13\.' "$root/etc/debian_version"
exec 9>"$work/.build.lock"
flock -n 9 || { echo 'Wait for the active image build to finish.' >&2; exit 2; }
cache=${TANDEM_LOCK_CACHE:-}
if [[ -n $cache ]];then
    cache=$(realpath -e "$cache")
    [[ -d $cache ]]
fi
temp=$(mktemp -d "$work/.lock-build-XXXXXXXX")
cleanup() {
    rmdir "$temp"
    if [[ -n ${result:-} ]]; then rmdir --ignore-fail-on-non-empty "$result"; fi
}
result=
trap cleanup EXIT
result=$(mktemp -d "$work/locker-XXXXXXXX")
export temp root archive src result cache
unshare --mount --propagation private --fork --kill-child bash -euo pipefail <<'BUILD'
mount -t tmpfs -o size=768m,mode=700 tmpfs "$temp"
mkdir "$temp"/{layer,work,merged}
mount -t overlay overlay -o "lowerdir=$root,upperdir=$temp/layer,workdir=$temp/work" "$temp/merged"
base=$temp/merged
mount -t proc proc "$base/proc"
mount -t sysfs -o ro sysfs "$base/sys"
mount -t devpts -o newinstance,ptmxmode=0666 devpts "$base/dev/pts"
options=(-o Acquire::Retries=3 install --no-install-recommends -y)
if [[ -n $cache ]];then
    # Accept both APT archive names and mirror names without an epoch. Check
    # every cached package against the signed index before giving it to APT.
    for deb in "$cache"/*.deb; do
        [[ -f $deb && ! -L $deb ]]
        pkg=$(dpkg-deb -f "$deb" Package)
        version=$(dpkg-deb -f "$deb" Version)
        arch=$(dpkg-deb -f "$deb" Architecture)
        [[ $pkg =~ ^[a-z0-9][a-z0-9+.-]+$ && $version =~ ^[0-9][a-zA-Z0-9.+:~-]*$ && $arch =~ ^(all|amd64)$ ]]
        staged="$base/var/cache/apt/archives/${pkg}_${version/:/%3a}_$arch.deb"
        install -m644 "$deb" "$staged"
        digest=$(sha256sum < "$staged")
        chroot "$base" apt-cache show "$pkg=$version" | grep -Fx "SHA256: ${digest%% *}" >/dev/null ||
            { echo "Cache does not match Debian package index for $pkg" >&2; exit 1; }
    done
    options+=(--no-download)
fi
chroot "$base" /usr/bin/env -i PATH=/usr/sbin:/usr/bin:/sbin:/bin LANG=C.UTF-8 \
    DEBIAN_FRONTEND=noninteractive apt-get "${options[@]}" \
    gcc make pkg-config meson ninja-build libpam0g-dev libaudit-dev libgdk-pixbuf-2.0-dev \
    libpango1.0-dev libcairo2-dev libxkbcommon-dev libwayland-dev wayland-protocols python3
job=$(mktemp -d "$base/tmp/locker-XXXXXXXX")
chmod 755 "$job"
install -m644 "$archive" "$job/source.tar.gz"
install -m644 "$src"/{prepare.py,tandem-face.h,build.sh} "$job/"
install -d -m700 -o 65534 -g 65534 "$job/work"
rel=/tmp/${job##*/}
# The upstream source digest is checked by the desktop build script before extraction.
unshare --net chroot --userspec=65534:65534 "$base" /usr/bin/env -i \
    PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$rel/work" TMPDIR="$rel/work" USER=builder \
    CC=gcc PYTHONDONTWRITEBYTECODE=1 /bin/bash -ec 'cd "$HOME"; bash ../build.sh ../source.tar.gz output'
cd "$job/work/output"
for f in tandem-lock swaylock.LICENSE source.sha256 binary.sha256; do
    [[ -f $f && ! -L $f ]]
done
sha256sum -c binary.sha256
install -m755 tandem-lock "$result/"
install -m644 swaylock.LICENSE source.sha256 binary.sha256 "$result/"
BUILD
printf 'TANDEM_LOCK_DIR=%s\n' "$result"
