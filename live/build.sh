#!/bin/bash
# Build from a disposable copy. No loop device, host bootloader or disk access.
set -euo pipefail
source "$(dirname "$0")/common.sh"
[[ $# == 4 ]] || fail 'Usage: build.sh PREPARED_ROOT DESKTOP.deb SHA256 NEW_OUTPUT_DIR'
prepared=$(realpath -e "$1")
deb=$(realpath -e "$2")
hash=$3
out=$(realpath -m -s "$4")
clean_root "$prepared"
[[ -f $prepared/.tandem-live-base && -f $deb && $hash =~ ^[0-9a-f]{64}$ &&
   $out != "$prepared"/* && ! -e $out && ! -L $out && $(realpath -m "$out") == "$out" ]] ||
    fail 'Use a prepared build root, an independently checked package digest and a new output directory.'
src=$(realpath -e "${TANDEM_SOURCE:-$here/../../tandem-os}/platform/session")
tmp=$(mktemp -d "$(dirname "$prepared")/live-build-XXXXXXXX")
trap 'rm -rf --one-file-system -- "$tmp"' EXIT
export TMPDIR=$tmp
root=$tmp/root
cp -a --one-file-system --reflink=auto "$prepared" "$root"
chmod 755 "$root"
install -m644 "$deb" "$root/tmp/desktop.deb"
(cd "$root/tmp"; printf '%s  desktop.deb\n' "$hash" | sha256sum -c -)
[[ $(dpkg-deb -f "$root/tmp/desktop.deb" Package) == tandem-desktop-vm &&
   $(dpkg-deb -f "$root/tmp/desktop.deb" Architecture) == amd64 ]] || fail 'Unexpected package.'
inside dpkg -i /tmp/desktop.deb
inside dpkg --verify tandem-desktop-vm >"$tmp/verify"
inside dpkg --audit >>"$tmp/verify"
[[ ! -s $tmp/verify && -x $root/opt/tandem/session/start.sh &&
   -x $root/opt/tandem/session/tandem-lock &&
   -x $root/usr/bin/fcitx5 ]] || fail 'Incomplete desktop package or custom lock screen.'
inside ldd /opt/tandem/tandem-os >"$tmp/desktop-libs"
grep -Fq 'libQt6Core.so.6' "$tmp/desktop-libs" || fail 'Expected Qt 6.'
! grep -Fq 'not found' "$tmp/desktop-libs" || fail 'Missing runtime libraries.'
printf '{"action":"quit"}\n' | inside timeout 40 env HOME=/tmp QT_QPA_PLATFORM=offscreen \
    QT_QUICK_BACKEND=software /opt/tandem/run.sh --windowed --fresh --offline --inspect >"$tmp/probe"
inside dpkg-query -W -f='${binary:Package}\t${Version}\t${db:Status-Status}\n' >"$tmp/packages.tsv"
# Only the checked desktop is shipped. Keep all the third-party notices.
[[ ! -e $root/opt/tandem-ai && ! -e $root/etc/tandem-ai.env &&
   ! -e $root/etc/systemd/system/tandem-vm.service && ! -e $root/usr/sbin/qemu-ga ]] || fail 'VM state found.'
if find "$root/opt" -type f \( -name '*.gguf' -o -name '*.onnx' -o -name '*.safetensors' \) -print -quit | grep -q .; then
    fail 'Model weights are not supported in this profile.'
fi

# Use the same SDDM theme and seat as the login image, without any VM ports,
# auto-login, stored password or persistent homes. /etc/shadow stays locked.
inside usermod --password '!' root
inside useradd --create-home --uid 1000 --user-group --shell /bin/bash --password '!' tandem
[[ $(inside id -g tandem) == 1000 ]] || fail 'Unexpected primary group.'
inside passwd -Sa | awk '$2!="L" {exit 1}' || fail 'An account is already unlocked.'
chmod 700 "$root/home/tandem"
install -dm700 -o 1000 -g 1000 "$root"/home/tandem/{Desktop,Documents,Downloads,Pictures,.config,.config/fcitx5}
install -m600 -o 1000 -g 1000 "$here/../guest/fcitx5-profile" "$root/home/tandem/.config/fcitx5/profile"
install -Dm755 "$here/setup.sh" "$root/usr/local/libexec/tandem-live-setup"
for role in greeter session; do
    install -m755 "$here/seat.sh" "$root/usr/local/libexec/tandem-live-$role"
done
system=$root/etc/systemd/system
install -m644 "$here/setup.service" "$system/tandem-live-setup.service"
install -d "$system/sddm.service.d"
printf '[Unit]\nRequires=tandem-live-setup.service\nAfter=tandem-live-setup.service\n' \
    >"$system/sddm.service.d/10-live.conf"
ln -sfnT /usr/lib/systemd/system/sddm.service "$system/display-manager.service"
ln -sfnT /usr/lib/systemd/system/graphical.target "$system/default.target"
for unit in getty@tty1.service NetworkManager.service NetworkManager-wait-online.service \
    systemd-networkd.{service,socket} systemd-timesyncd.service wpa_supplicant.service \
    bluetooth.service udisks2.service ssh.{socket,service} sleep.target suspend.target \
    hibernate.target hybrid-sleep.target suspend-then-hibernate.target; do
    ln -sfnT /dev/null "$system/$unit"
done
sed 's/tandem-vm-greeter/tandem-live-greeter/' "$here/../guest/sddm.conf" >"$root/etc/sddm.conf"
install -m644 "$here/../guest/greeter.sway" "$root/etc/tandem-greeter.sway"
theme=$root/usr/share/sddm/themes/tandem
install -d "$theme" "$root/usr/local/share/"{wayland-sessions,xsessions}
install -m644 "$src/sddm/"{Main.qml,metadata.desktop,theme.conf,wallpaper-light.jpg,wallpaper-dark.jpg} "$theme/"
printf '\nPowerMode=session-only\n' >>"$theme/theme.conf"
entry=$root/usr/local/share/wayland-sessions/tandem.desktop
sed 's|=/opt/tandem/session/start.sh$|=/usr/local/libexec/tandem-live-session|' "$src/tandem.desktop" >"$entry"
grep -qx 'Exec=/usr/local/libexec/tandem-live-session' "$entry"
[[ -x $root/etc/sddm/wayland-session && -x $root/usr/bin/sddm-greeter-qt6 ]]
inside systemd-analyze --man=no verify tandem-live-setup.service sddm.service

printf 'tandem-live\n' >"$root/etc/hostname"
printf '127.0.0.1 localhost\n127.0.1.1 tandem-live\n::1 localhost ip6-localhost\n' >"$root/etc/hosts"
printf 'deb https://deb.debian.org/debian trixie main\n' >"$root/etc/apt/sources.list"
for file in machine-id fstab resolv.conf; do : >"$root/etc/$file"; done
ln -sfnT /etc/machine-id "$root/var/lib/dbus/machine-id"
rm -f "$root"/{.tandem-live-base,usr/sbin/policy-rc.d,etc/{passwd,group,shadow,gshadow,subuid,subgid}-,var/lib/systemd/random-seed}
stage=$root/tmp/iso
install -d "$stage"/{boot/grub,live}
install -m644 "$here/grub.cfg" "$stage/boot/grub/grub.cfg"
inside grub-script-check /tmp/iso/boot/grub/grub.cfg
kernel=$(basename "$(readlink "$root/vmlinuz")")
[[ $kernel =~ ^vmlinuz-[0-9][a-z0-9.+~-]+-amd64$ && -f $root/boot/$kernel ]] || fail 'Expected Debian amd64 kernel.'
install -m644 "$root/boot/$kernel" "$stage/live/vmlinuz"
rm -f "$root"/{vmlinuz,initrd.img}{,.old}
modules=(loop squashfs overlay isofs sr_mod ahci virtio_gpu)
printf '\n%s\n' "${modules[@]}" >>"$root/etc/initramfs-tools/modules"
inside mkinitramfs -c zstd -l 3 -o /tmp/iso/live/initrd.img "${kernel#vmlinuz-}"
inside lsinitramfs /tmp/iso/live/initrd.img >"$tmp/initramfs.txt"
grep -qx 'scripts/live' "$tmp/initramfs.txt"
for module in "${modules[@]}"; do
    grep -Eq "/$module\.ko([.]|$)" "$tmp/initramfs.txt" ||
        grep -Eq "/${module//_/-}\.ko([.]|$)" "$tmp/initramfs.txt" || fail "Missing module $module"
done
# The scratch ISO tree, all host build paths and temporary files stay out of
# the live root. Keep empty standard directories, including /tmp and /boot.
mksquashfs "$root" "$stage/live/filesystem.squashfs" -noappend -no-progress -comp zstd \
    -Xcompression-level 6 -processors 2 -mem 256M -wildcards -e \
    {tmp,boot,root,run,var/tmp,var/log,var/backups,var/lib/apt/lists,var/cache/apt,var/lib/sddm}/{'*','.*'}
unsquashfs -ls "$stage/live/filesystem.squashfs" >"$tmp/files.txt"
if grep -Eq '^squashfs-root/(tmp|root|var/log|boot|run|build|var/tmp)/' "$tmp/files.txt"; then
    fail 'Temporary build files in Live filesystem.'
fi
(cd "$stage/live"; sha256sum vmlinuz initrd.img filesystem.squashfs >SHA256SUMS)
inside grub-mkrescue -o /tmp/tandem-live.iso /tmp/iso -volid TANDEMLIVE
inside xorriso -indev /tmp/tandem-live.iso -report_el_torito plain >"$tmp/boot.txt"
for platform in BIOS UEFI; do
    grep -Eq "boot img.*$platform +y " "$tmp/boot.txt" || fail "Missing $platform boot entry."
done
# Independently extract the public payload from the final ISO for comparison.
inside xorriso -osirrox on -indev /tmp/tandem-live.iso -extract /live /tmp/check
(cd "$root/tmp/check"; cmp SHA256SUMS "$stage/live/SHA256SUMS"; sha256sum -c SHA256SUMS)
mkdir "$out"
printf '%s  tandem-desktop-vm.deb\n' "$hash" >"$tmp/input.sha256"
(cd "$root/tmp"; sha256sum tandem-live.iso >"$tmp/SHA256SUMS")
install -m644 "$tmp"/{boot.txt,input.sha256,packages.tsv,SHA256SUMS} "$root/tmp/tandem-live.iso" "$out/"
(cd "$out"; sha256sum -c SHA256SUMS)
echo "Created $out/tandem-live.iso"
