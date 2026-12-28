#!/bin/bash
# Prepare a reusable clean tree, without touching the input or host packages.
set -euo pipefail
source "$(dirname "$0")/common.sh"
[[ $# == 2 || $# == 3 ]] || fail 'Usage: prepare.sh CLEAN_ROOT NEW_ROOT [TRUSTED_APT_CACHE]'
src=$(realpath -e "$1")
clean_root "$src"
root=$(realpath -m -s "$2")
[[ $root != "$src"/* && ! -e $root && ! -L $root && $(realpath -m "$root") == "$root" ]] ||
    fail 'Use a new directory outside the original tree.'
[[ -x $src/usr/sbin/policy-rc.d && -s $src/etc/apt/sources.list ]] ||
    fail 'Expected the unbooted directory produced by build.sh bootstrap.'
mkdir -m700 "$root"
rsync -aHAXx --numeric-ids --exclude='/build' --exclude='/home' --exclude='/root' \
    --exclude='/opt' --exclude='/srv' --exclude='/sys' --exclude='/tmp' --exclude='/proc' \
    --exclude='/mnt' --exclude='/media' --exclude='/run' --exclude='/var/tmp' --exclude='/var/log/*' \
    --exclude='/var/lib/systemd/random-seed' --exclude='/var/cache/apt/archives/*' --exclude='/var/backups/*' \
    --exclude='/etc/machine-id' --exclude='/var/lib/dbus/machine-id' --exclude='/etc/resolv.conf' \
    --exclude='/etc/NetworkManager/system-connections/*' --exclude='/var/lib/NetworkManager/*' \
    --exclude='/var/lib/bluetooth/*' --exclude='/var/lib/AccountsService/users/*' --exclude='/var/lib/sddm/*' \
    --exclude='/etc/ssh/ssh_host_*' --exclude='/etc/apt/auth.conf*' --exclude='/etc/ssl/private/*' \
    "$src/" "$root/"
install -d "$root"/{home,opt,srv,sys,proc,mnt,media,run,dev/pts,var/cache/apt/archives/partial,etc/apt/auth.conf.d}
install -dm700 "$root/root"
install -dm1777 "$root"/{tmp,var/tmp}
printf '#!/bin/sh\nexit 101\n' >"$root/usr/sbin/policy-rc.d"
printf 'RESUME=none\n' >"$root/etc/initramfs-tools/conf.d/resume"
printf 'COMPRESSLEVEL=3\n' >"$root/etc/initramfs-tools/conf.d/live-build"
mapfile -t qt <"$here/../qt6-runtime"
pkgs=(live-boot live-boot-initramfs-tools busybox initramfs-tools
    grub-common grub-pc-bin grub-efi-amd64-bin xorriso mtools dosfstools
    "${qt[@]}" fcitx5 fcitx5-frontend-qt6 python3 nodejs
    fcitx5-pinyin dbus-user-session sway swayidle swaylock sddm fonts-noto-cjk fonts-dejavu-core)
if [[ $# == 3 ]]; then
    # Existing, already verified archive cache matching this root's APT lists.
    [[ -d $3 ]] || fail 'Missing trusted cache.'
    rsync -rt --include='*.deb' --exclude='*' "$3/" "$root/var/cache/apt/archives/"
    inside apt-get --no-download --no-install-recommends -y install "${pkgs[@]}"
else
    install -m644 /etc/resolv.conf "$root/etc/resolv.conf"
    trap ': >"$root/etc/resolv.conf"' EXIT
    inside --online apt-get -o APT::Update::Error-Mode=any -o Acquire::Languages=none update
    inside --online apt-get -y --no-install-recommends install "${pkgs[@]}"
fi
: >"$root/etc/resolv.conf"
inside apt-get -y --no-download purge qemu-guest-agent
inside apt-get clean
inside dpkg --audit >"$root/tmp/audit"
inside dpkg --verify >>"$root/tmp/audit"
[[ ! -s $root/tmp/audit && ! -e $root/usr/sbin/qemu-ga &&
   -x $root/usr/bin/grub-mkrescue && -f $root/usr/share/initramfs-tools/scripts/live &&
   -d $root/usr/lib/grub/i386-pc && -d $root/usr/lib/grub/x86_64-efi ]] || fail 'Incomplete Live root.'
touch "$root/.tandem-live-base"
chmod 700 "$root"
echo "Prepared $root"
