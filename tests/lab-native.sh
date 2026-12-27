#!/bin/bash
# Build an isolated native payload. Do not create an image or a current link.
set -euo pipefail
cd -- "$(dirname "$0")/.."
[[ $EUID == 0 ]] || { echo 'Run from Ubuntu WSL as root.' >&2; exit 2; }
mountpoint -q /mnt/h
base=/var/tmp/tandem-distro-dev/root
case ${1:-inbox} in
    inbox) export TANDEM_BUILD_DIR=/var/tmp/tandem-lab-build ;;
    rename) export TANDEM_BUILD_DIR=/var/tmp/tandem-rename-build ;;
    preview) export TANDEM_BUILD_DIR=/var/tmp/tandem-preview-build ;;
    login) export TANDEM_BUILD_DIR=/var/tmp/tandem-login-build ;;
    *) echo 'Usage: bash tests/lab-native.sh [inbox|rename|preview|login]' >&2; exit 2 ;;
esac
export TANDEM_SOURCE
TANDEM_SOURCE=$(realpath -e ../tandem-os)
work=$TANDEM_BUILD_DIR
[[ ! -L $work && ! -L $work/root && ! -L $base ]]
install -d -m700 "$work"
exec 8>"$work/.native.lock"
flock -n 8 || exit 2
if [[ ! -e $work/root ]]; then
    grep -q '^13\.' "$base/etc/debian_version"
    if findmnt --raw --noheadings --output TARGET | grep -F "$base/" >/dev/null; then
        echo 'Unexpected mount in source chroot.' >&2
        exit 2
    fi
    staging=$(mktemp -d "$work/clone-XXXXXXXX")
    cp -a --reflink=auto --one-file-system "$base/." "$staging/"
    [[ ! $base/etc/passwd -ef $staging/etc/passwd ]]
    mv -T "$staging" "$work/root"
fi
grep -q '^13\.' "$work/root/etc/debian_version"
nice -n 10 bash build.sh native
app=$work/root/build/tandem-os/apps/desktop
[[ -f $app/InboxSession.h ]]
if [[ ${1:-inbox} != inbox ]]; then test -f "$app/RenameSession.h"; fi
lab=/mnt/h/tandem-linux/vm-tests
mkdir -p "$lab"
[[ $(realpath -e "$lab") == "$lab" ]]
out=$(mktemp -d "$lab/native-$(date +%Y%m%d-%H%M%S)-XXXXXXXX")
install -m755 "$app"/{tandem-os,tandem-indexd} "$out/"
(cd "$app" && sha256sum tandem-os tandem-indexd) >"$out/bin.sha256"
(cd "$out" && sha256sum -c bin.sha256)
(cd "$work/root/build/tandem-os" &&
    find apps/desktop services/indexd -type f \( -name '*.cpp' -o -name '*.h' -o -name build.sh \) -print0 |
    sort -z | xargs -0 sha256sum) >"$out/source.sha256"
printf 'TANDEM_LAB_NATIVE=%s\n' "$out"
