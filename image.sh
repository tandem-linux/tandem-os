#!/bin/bash
# Called under a private mount namespace by build.sh image.
set -euo pipefail
: "${root:?run build.sh image}" "${work:?}" "${here:?}"
[[ $root == "$work/root" && -x $root/build/tandem-os/apps/desktop/tandem-os ]] || exit 2
umask 022
dest=${TANDEM_VM_DIR:-$work/images}
if [[ -z ${TANDEM_VM_DIR:-} ]] && mountpoint -q /mnt/h; then dest=/mnt/h/tandem-linux/vm; fi
mkdir -p "$dest"
dest=$(realpath -e "$dest")
out=$(mktemp -d "$dest/debian13-$(date +%Y%m%d-%H%M%S)-XXXXXX")
image=$out/tandem.qcow2
raw=$(mktemp "$work/disk-XXXXXX.raw")
mnt=$(mktemp -d "$work/mnt-XXXXXX")
loop=
cleanup() {
    if mountpoint -q "$mnt"; then umount "$mnt" || return; fi
    if [[ -n $loop ]]; then losetup -d "$loop" || return; fi
    unlink "$raw"
    rmdir "$mnt"
}
trap cleanup EXIT
truncate -s 8G "$raw"
echo 'start=2048,type=83,bootable' | sfdisk --quiet "$raw"
dd if=/usr/lib/EXTLINUX/mbr.bin of="$raw" bs=440 count=1 conv=notrunc status=none
loop=$(losetup --find --show --partscan "$raw")
part=${loop}p1
for _ in {1..20}; do [[ -b $part ]] && break; sleep .2; done
[[ -b $part && $(losetup -n -O BACK-FILE "$loop") == "$raw" ]]
# EXTLINUX's BIOS driver needs classic ext4 features.
mkfs.ext4 -q -F -L TANDEMROOT -O ^64bit,^metadata_csum,^orphan_file "$part"
mount "$part" "$mnt"
rsync -aHAXx --numeric-ids --exclude='/build' --exclude='/var/cache/apt/archives/*' \
    --exclude='/var/lib/apt/lists/*' --exclude='/tmp/*' --exclude='/var/tmp/*' \
    --exclude='/var/log/*' --exclude='/usr/sbin/policy-rc.d' --exclude='/run/*' \
    --exclude='/etc/resolv.conf' --exclude='/var/lib/systemd/random-seed' "$root/" "$mnt/"
app=$mnt/opt/tandem
src=$root/build/tandem-os
install -d "$app"/{session,tools} "$mnt/etc/systemd/system/graphical.target.wants"
install -m755 "$src/apps/desktop"/{tandem-os,tandem-indexd,run.sh,run-indexd.sh} "$app/"
cp -r "$src/apps/desktop"/{assets,qml} "$app/"
install -m755 "$src/platform/session"/{start.sh,desktop.sh,lock.sh} "$app/session/"
install -m644 "$src/platform/session/sway.conf" "$app/session/"
if [[ -n ${TANDEM_LOCK_DIR:-} ]]; then
    locker=$(realpath -e "$TANDEM_LOCK_DIR")
    (cd "$src/platform/session/locker" && sha256sum prepare.py tandem-face.h build.sh) | cmp - "$locker/source.sha256"
    (cd "$locker" && sha256sum tandem-lock swaylock.LICENSE) | cmp - "$locker/binary.sha256"
    install -m755 "$locker/tandem-lock" "$app/session/"
    install -m644 "$locker/swaylock.LICENSE" "$app/session/"
    test -f "$mnt/etc/pam.d/swaylock"
    chroot "$mnt" ldd /opt/tandem/session/tandem-lock >"$mnt/tmp/lock-libraries"
    if grep -q 'not found' "$mnt/tmp/lock-libraries"; then cat "$mnt/tmp/lock-libraries"; exit 1; fi
    unlink "$mnt/tmp/lock-libraries"
fi
install -d "$app/tools/wish-model"
install -m644 "$root"/build/wish-model/{frames.mjs,planner.mjs} "$app/tools/wish-model/"
printf '\n# Terminal for the local development VM only.\nbindsym Mod4+Return exec foot\n' >>"$app/session/sway.conf"
if [[ ${TANDEM_PINYIN:-0} == 1 ]]; then
    # Sway starts the input method only on a fresh Wayland login.
    [[ -x $mnt/usr/bin/fcitx5 && -x $mnt/usr/bin/fcitx5-remote ]]
    printf 'exec /usr/bin/fcitx5\n' >>"$app/session/sway.conf"
fi
if [[ ${TANDEM_GL_TOOLS:-0} == 1 ]]; then
    install -m644 "$here/guest/gl-probe.cpp" "$root/build/gl-probe.cpp"
    install -d "$root/build/graphics"
    install -m644 "$here/graphics"/{build.sh,display.cpp,damage.h,wlr-screencopy-unstable-v1.xml} "$root/build/graphics/"
    chroot "$root" bash /build/graphics/build.sh
    install -m755 "$root/build/graphics/tandem-display" "$mnt/usr/local/bin/tandem-display"
    chroot "$root" bash -ec 'cd /build && c++ -fPIC -std=c++17 gl-probe.cpp -o gl-probe $(pkg-config --cflags --libs Qt5Gui Qt5Core)'
    install -m755 "$root/build/gl-probe" "$mnt/usr/local/bin/tandem-gl-probe"
    install -Dm644 "$here/guest/70-tandem-display.rules" "$mnt/etc/udev/rules.d/70-tandem-display.rules"
    install -Dm755 "$here/guest/session.sh" "$mnt/usr/local/libexec/tandem-vm-session"
    install -d "$mnt/etc/systemd/system/tandem-vm.service.d"
    printf '[Service]\nExecStart=\nExecStart=/usr/local/libexec/tandem-vm-session\n' >"$mnt/etc/systemd/system/tandem-vm.service.d/20-display.conf"
fi
for tool in activity inbox_host.py private_aci.py checklist_apps.py rename_host.py rename_store.py intent.mjs local-assistant local_plan.py local_wish.py studio.mjs tandem-agent tandem_host.py wayland-check.sh window-demo; do
    install -m755 "$src/apps/desktop/tools/$tool" "$app/tools/"
done
if [[ -n ${TANDEM_EXTRAS:-} ]]; then
    [[ -d $TANDEM_EXTRAS && -z $(find "$TANDEM_EXTRAS" ! -type d ! -type f -print -quit) ]]
    rsync -rtp --no-owner --no-group --chmod=D755,go-w "$TANDEM_EXTRAS/" "$app/"
fi
for name in tandem-os tandem-indexd aci-manager aci-mcp aci-cli cli-normalizer tandem-windows tandem-tasks; do
    [[ -x $app/$name ]] || continue
    deps=$(chroot "$mnt" ldd "/opt/tandem/$name" 2>&1) || { echo "$deps"; exit 1; }
    if grep -q 'not found' <<<"$deps"; then echo "$deps"; exit 1; fi
done
# Catch a partial build or missing QML components before committing a disk.
printf '{"action":"quit"}\n' | timeout 20 chroot "$mnt" env -i HOME=/tmp LANG=C.UTF-8 \
    PATH=/usr/bin:/bin QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
    /opt/tandem/run.sh --windowed --fresh --offline --inspect
version=${TANDEM_VM_VERSION:-4.1.0~preview21+vm$(date -u +%Y%m%d%H%M%S)}
bash "$here/package.sh" "$app" "$version" "$out/tandem-desktop-vm.deb"
install -m644 "$out/tandem-desktop-vm.deb" "$mnt/tmp/payload.deb"
chroot "$mnt" dpkg -i /tmp/payload.deb
unlink "$mnt/tmp/payload.deb"
printf 'tandem-vm\n' >"$mnt/etc/hostname"
printf 'LANG=C.UTF-8\n' >"$mnt/etc/default/locale"
if [[ ${TANDEM_DESKTOP_SERVICES:-0} == 1 ]]; then
    for command in wpctl pipewire pipewire-pulse wireplumber pactl paplay nmcli bluetoothctl upower; do
        test -x "$mnt/usr/bin/$command" || { echo "Install desktop service packages before building: $command missing" >&2; exit 1; }
    done
    for service in NetworkManager bluetooth systemd-timesyncd upower wpa_supplicant rtkit-daemon; do
        test -f "$mnt/usr/lib/systemd/system/$service.service"
    done
    # Start BlueZ even on a machine without a physical adapter. Do not pass
    # through host devices or manufacture a simulated Bluetooth controller.
    install -d "$mnt/etc/modules-load.d"
    printf 'bluetooth\n' >"$mnt/etc/modules-load.d/90-tandem-bluetooth.conf"
    install -d "$mnt/etc/systemd/system/tandem-vm.service.d"
    cat >"$mnt/etc/systemd/system/tandem-vm.service.d/30-devices.conf" <<'UNITS'
[Unit]
Wants=bluetooth.service NetworkManager.service
After=bluetooth.service NetworkManager.service
UNITS
    # Keep the VM offline by default. A restricted test NIC does not imply
    # Internet access and should not trigger HTTP connectivity probes.
    install -d "$mnt/etc/NetworkManager/conf.d"
    printf '[connectivity]\nenabled=false\n' >"$mnt/etc/NetworkManager/conf.d/90-tandem-vm.conf"
fi
if [[ -n ${TANDEM_VM_TIMEZONE:-} ]]; then
    zone=$TANDEM_VM_TIMEZONE
    [[ $zone =~ ^[A-Za-z0-9_+-]+(/[A-Za-z0-9_+-]+)*$ && -f $mnt/usr/share/zoneinfo/$zone ]]
    grep -aq '^TZif' "$mnt/usr/share/zoneinfo/$zone"
    ln -sfnT "/usr/share/zoneinfo/$zone" "$mnt/etc/localtime"
fi
printf '127.0.0.1 localhost\n127.0.1.1 tandem-vm\n::1 localhost ip6-localhost\n' >"$mnt/etc/hosts"
: >"$mnt/etc/resolv.conf"
: >"$mnt/etc/machine-id"
printf 'LABEL=TANDEMROOT / ext4 defaults,noatime 0 1\n' >"$mnt/etc/fstab"
echo 'deb https://deb.debian.org/debian trixie main' >"$mnt/etc/apt/sources.list"
chroot "$mnt" useradd --create-home --shell /bin/bash tandem
# A unique password allows unlocking the VM. Never store it in the image or Windows share.
passfile="$work/$(basename "$out").unlock"
(umask 077; openssl rand -hex 8 >"$passfile")
printf 'tandem:%s\n' "$(cat "$passfile")" | chroot "$mnt" chpasswd
chroot "$mnt" runuser -u tandem -- mkdir -p /home/tandem/{Desktop,Documents,Downloads,Pictures}
# Render synthetic test cards with the project's own Qt test utility.
if [[ ${TANDEM_SAMPLES:-1} == 1 ]]; then
    chroot "$root" bash -ec 'cd /build && c++ -fPIC -std=c++17 screen-fixture.cpp -o cards $(pkg-config --cflags --libs Qt5Gui Qt5Core)'
    cards=$(mktemp -d "$root/build/cards-XXXXXX")
    chroot "$root" env -i LANG=C.UTF-8 PATH=/usr/bin:/bin QT_QPA_PLATFORM=offscreen \
        XDG_RUNTIME_DIR="${cards#"$root"}" /build/cards "${cards#"$root"}" <"$here/guest/samples.txt"
    files=('差旅报销-交通凭证' '差旅报销-住宿凭证' '会议通知')
    for n in 1 2 3; do
        install -m644 -o 1000 -g 1000 "$cards/0$n.png" "$mnt/home/tandem/Pictures/${files[n-1]}.png"
        unlink "$cards/0$n.png"
    done
    rmdir "$cards"
fi
install -m644 "$here/guest/tandem-vm.service" "$mnt/etc/systemd/system/"
if [[ ${TANDEM_PINYIN:-0} == 1 ]]; then
    install -d -m700 -o 1000 -g 1000 "$mnt/home/tandem/.config"{,/fcitx5}
    install -m600 -o 1000 -g 1000 "$here/guest/fcitx5-profile" "$mnt/home/tandem/.config/fcitx5/profile"
    install -d "$mnt/etc/systemd/system/tandem-vm.service.d"
    printf '[Service]\nEnvironment=QT_IM_MODULE=fcitx\n' >"$mnt/etc/systemd/system/tandem-vm.service.d/10-pinyin.conf"
fi
if [[ -n ${TANDEM_AI_DIR:-} ]]; then
    [[ -x $app/aci-manager && -x $app/aci-mcp && -x $app/tandem-windows ]]
    bash "$here/model/install.sh" "$TANDEM_AI_DIR" "$mnt"
    install -m644 "$here/guest/tandem-ai.env" "$mnt/etc/tandem-ai.env"
fi
ln -s ../tandem-vm.service "$mnt/etc/systemd/system/graphical.target.wants/tandem-vm.service"
ln -s /dev/null "$mnt/etc/systemd/system/getty@tty1.service"
k=$(basename "$(readlink "$mnt/vmlinuz")")
i=$(basename "$(readlink "$mnt/initrd.img")")
[[ -s $mnt/boot/$k && -s $mnt/boot/$i ]]
mkdir "$mnt/boot/extlinux"
cat >"$mnt/boot/extlinux/extlinux.conf" <<CFG
SERIAL 0 115200
DEFAULT tandem
PROMPT 0
TIMEOUT 10
LABEL tandem
    LINUX /boot/$k
    INITRD /boot/$i
    APPEND root=LABEL=TANDEMROOT ro rootwait console=tty0 console=ttyS0,115200n8 quiet
CFG
extlinux --install "$mnt/boot/extlinux"
chroot "$mnt" dpkg-query -W >"$out/packages.tsv"
(cd "$app" && find . -type f -print0 | sort -z | xargs -0 sha256sum) >"$out/payload.sha256"
umount "$mnt"
losetup -d "$loop"
loop=
local_image=$(mktemp "$work/packed-XXXXXX.qcow2")
qemu-img convert -c -f raw -O qcow2 -o compression_type=zstd "$raw" "$local_image"
qemu-img check "$local_image"
digest=$(sha256sum "$local_image" | cut -d' ' -f1)
cp --sparse=always "$local_image" "$image"
printf '%s  tandem.qcow2\n' "$digest" >"$out/SHA256SUMS"
(cd "$out" && sha256sum tandem-desktop-vm.deb >>SHA256SUMS)
(cd "$out" && sha256sum -c SHA256SUMS)
unlink "$local_image"
ln -sfn "$out" "$work/current"
printf 'Built %s\n' "$image"
