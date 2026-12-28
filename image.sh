#!/bin/bash
# Called under a private mount namespace by build.sh image.
set -euo pipefail
: "${root:?run build.sh image}" "${work:?}" "${here:?}"
[[ $root == "$work/root" && -x $root/build/tandem-os/apps/desktop/tandem-os ]] || exit 2
login_mode=${TANDEM_VM_LOGIN:-auto}
if [[ ${TANDEM_BROWSER:-0} == 1 ]]; then
    [[ $login_mode == sddm && -x $root/usr/bin/firefox-esr ]] ||
        { echo 'Install Firefox ESR in a login build first.' >&2; exit 2; }
fi
if [[ ${TANDEM_WIFI_AGENT:-0} == 1 ]]; then
    [[ $login_mode == sddm && ${TANDEM_DESKTOP_SERVICES:-0} == 1 && -x $root/usr/bin/nm-applet ]] ||
        { echo 'Install the Wi-Fi dialog in an SDDM desktop build first.' >&2; exit 2; }
fi
case $login_mode in
    sddm) test -x "$root/usr/bin/sddm-greeter-qt6" && test -x "$root/usr/bin/sddm" ||
        { echo 'Run build.sh extras with TANDEM_VM_LOGIN=sddm first.' >&2; exit 2; } ;;
    auto) if [[ -L $root/etc/systemd/system/display-manager.service || -e $root/etc/systemd/system/display-manager.service ]]; then
        echo 'Use a separate build root for automatic login without a display manager.' >&2; exit 2
    fi ;;
    *) echo 'TANDEM_VM_LOGIN must be auto or sddm' >&2; exit 2 ;;
esac
case ${TANDEM_VM_INDEX_MODE:-embedded} in
    embedded|service) ;;
    *) echo 'TANDEM_VM_INDEX_MODE must be embedded or service' >&2; exit 2 ;;
esac
case ${TANDEM_KEEP_CURRENT:-0} in
    0|1) ;;
    *) echo 'TANDEM_KEEP_CURRENT must be 0 or 1' >&2; exit 2 ;;
esac
# Reject a stale native build or a missing Qt 6 shader before allocating a disk.
desktop="$root/build/tandem-os/apps/desktop"
for bin in tandem-os tandem-indexd; do
    deps=$(chroot "$root" ldd "/build/tandem-os/apps/desktop/$bin")
    [[ $deps == *libQt6Core.so.6* && $deps != *libQt5* && $deps != *'not found'* ]] ||
        { echo "$bin requires a complete Qt 6 native build" >&2; exit 1; }
done
for frag in "$desktop"/qml/shaders/*.frag; do
    [[ -s "$frag.qsb" && ! $frag -nt $frag.qsb ]] ||
        { echo "Missing or stale shader $frag.qsb. Rebuild native first." >&2; exit 1; }
done
if [[ -n ${TANDEM_BGE_ARCHIVE:-} ]]; then
    [[ ${TANDEM_VM_INDEX_MODE:-} == service && -f $TANDEM_BGE_ARCHIVE ]] ||
        { echo 'Supply a local pinned BGE archive and enable the index service' >&2; exit 2; }
fi
if [[ -n ${TANDEM_CLIP_DIR:-} ]]; then
    [[ ${TANDEM_VM_INDEX_MODE:-} == service && -d $TANDEM_CLIP_DIR ]] ||
        { echo 'Supply a Chinese-CLIP encoder directory and enable the index service' >&2; exit 2; }
fi
umask 022
dest=${TANDEM_VM_DIR:-$work/images}
if [[ -z ${TANDEM_VM_DIR:-} ]] && mountpoint -q /mnt/h; then dest=/mnt/h/tandem-linux/vm; fi
mkdir -p "$dest"
dest=$(realpath -e "$dest")
out=$(mktemp -d "$dest/debian13-$(date +%Y%m%d-%H%M%S)-XXXXXX")
image=$out/tandem.qcow2
scratch=${TANDEM_IMAGE_SCRATCH:-$work}
[[ $scratch == /* && $(realpath -e "$scratch") == "$scratch" && -d $scratch &&
   $(stat -c %u "$scratch") == 0 && $(stat -c %a "$scratch") == 700 ]] ||
    { echo 'Use a private, root-owned Linux scratch directory (0700).' >&2; exit 2; }
raw=$(mktemp "$scratch/disk-XXXXXX.raw")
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
cp -a "$src/apps/desktop"/{assets,qml} "$app/"
install -m755 "$src/platform/session"/{start.sh,desktop.sh,lock.sh,password.sh} "$app/session/"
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
install -m644 "$root"/build/wish-model/{frames.mjs,planner.mjs,compute.mjs} "$app/tools/wish-model/"
printf '\n# Terminal for the local development VM only.\nbindsym Mod4+Return exec foot\n' >>"$app/session/sway.conf"
if [[ ${TANDEM_PINYIN:-0} == 1 ]]; then
    # Sway starts the input method only on a fresh Wayland login.
    [[ -x $mnt/usr/bin/fcitx5 && -x $mnt/usr/bin/fcitx5-remote ]]
    [[ $(chroot "$mnt" dpkg-query -W -f='${db:Status-Status}' fcitx5-frontend-qt6) == installed ]] ||
        { echo 'Run build.sh extras with TANDEM_PINYIN=1 to install the Qt 6 input plugin.' >&2; exit 1; }
    printf 'exec /usr/bin/fcitx5\n' >>"$app/session/sway.conf"
fi
if [[ ${TANDEM_GL_TOOLS:-0} == 1 ]]; then
    install -m644 "$here/guest/gl-probe.cpp" "$root/build/gl-probe.cpp"
    install -d "$root/build/graphics"
    install -m644 "$here/graphics"/{build.sh,display.cpp,damage.h,wlr-screencopy-unstable-v1.xml} "$root/build/graphics/"
    chroot "$root" bash /build/graphics/build.sh
    install -m755 "$root/build/graphics/tandem-display" "$mnt/usr/local/bin/tandem-display"
    chroot "$root" bash -ec 'cd /build && c++ -fPIC -std=c++17 gl-probe.cpp -o gl-probe $(pkg-config --cflags --libs Qt6Gui Qt6Core)'
    install -m755 "$root/build/gl-probe" "$mnt/usr/local/bin/tandem-gl-probe"
    install -Dm644 "$here/guest/70-tandem-display.rules" "$mnt/etc/udev/rules.d/70-tandem-display.rules"
    install -Dm755 "$here/guest/session.sh" "$mnt/usr/local/libexec/tandem-vm-session"
    if [[ $login_mode == auto ]]; then
        install -d "$mnt/etc/systemd/system/tandem-vm.service.d"
        printf '[Service]\nExecStart=\nExecStart=/usr/local/libexec/tandem-vm-session\n' >"$mnt/etc/systemd/system/tandem-vm.service.d/20-display.conf"
    fi
fi
for tool in activity inbox_host.py calendar_file.py private_aci.py checklist_apps.py checklist_sandbox.py checklist_runtime.py rename_host.py rename_store.py intent.mjs local-assistant local_plan.py local_wish.py studio.mjs tandem-agent tandem_host.py wayland-check.sh window-demo; do
    install -m755 "$src/apps/desktop/tools/$tool" "$app/tools/"
done
if [[ -n ${TANDEM_EXTRAS:-} ]]; then
    [[ -d $TANDEM_EXTRAS && -z $(find "$TANDEM_EXTRAS" ! -type d ! -type f -print -quit) ]]
    rsync -rtp --no-owner --no-group --chmod=D755,go-w "$TANDEM_EXTRAS/" "$app/"
fi
for name in tandem-os tandem-indexd aci-manager aci-mcp aci-cli cli-normalizer tandem-windows tandem-tasks; do
    [[ -x $app/$name ]] || continue
    deps=$(chroot "$mnt" ldd "/opt/tandem/$name" 2>&1) || { echo "$deps"; exit 1; }
    if grep -qE 'not found|libQt5' <<<"$deps"; then echo "$deps"; exit 1; fi
done
# Catch a partial build or missing QML components before committing a disk.
# Cold QML reads can be slow on an external image staging volume.
echo 'Starting the offline Qt desktop probe'
printf '{"action":"quit"}\n' | timeout -k 5 90 chroot "$mnt" env -i HOME=/tmp LANG=C.UTF-8 \
    PATH=/usr/bin:/bin QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
    /opt/tandem/run.sh --windowed --fresh --offline --inspect || {
        status=$?
        echo "Offline Qt desktop probe failed (exit $status)" >&2
        exit "$status"
    }
echo 'Offline Qt desktop probe passed'
version=${TANDEM_VM_VERSION:-4.1.0~preview22+vm$(date -u +%Y%m%d%H%M%S)}
TANDEM_SOURCE="$src" bash "$here/package.sh" "$app" "$version" "$out/tandem-desktop-vm.deb"
install -m644 "$out/tandem-desktop-vm.deb" "$mnt/tmp/payload.deb"
chroot "$mnt" dpkg -i /tmp/payload.deb
unlink "$mnt/tmp/payload.deb"
if [[ ${TANDEM_TRAVEL_DEMO:-0} == 1 ]]; then
    # Register the example only in explicitly requested demo images. The
    # desktop still checks the actual contract and asks before reading a copy.
    travel="$mnt/usr/lib/tandem/checklists/net.example.Travel"
    [[ ! -e $travel && ! -L $travel && -x $app/aci-manager ]]
    install -d -m755 "$travel"
    install -m644 "$app/sdk/python/reviewable_inbox.py" "$travel/provider.py"
    printf '{"id":"net.example.Travel","name":"出行备忘","profile":"tandem.checklist.v2","sha256":"%s"}\n' \
        "$(sha256sum "$travel/provider.py" | cut -d' ' -f1)" >"$travel/app.json"
    (cd "$mnt" && sha256sum usr/lib/tandem/checklists/net.example.Travel/{app.json,provider.py}) >"$out/travel.sha256"
fi
printf 'tandem-vm\n' >"$mnt/etc/hostname"
printf 'LANG=C.UTF-8\n' >"$mnt/etc/default/locale"
if [[ ${TANDEM_DESKTOP_SERVICES:-0} == 1 ]]; then
    for command in wpctl pipewire pipewire-pulse wireplumber pactl paplay nmcli bluetoothctl upower lsblk udisksctl; do
        test -x "$mnt/usr/bin/$command" || { echo "Install desktop service packages before building: $command missing" >&2; exit 1; }
    done
    for service in NetworkManager bluetooth systemd-timesyncd upower wpa_supplicant rtkit-daemon udisks2; do
        test -f "$mnt/usr/lib/systemd/system/$service.service"
    done
    test -x "$mnt/usr/sbin/fsck.fat" && test -x "$mnt/usr/sbin/fsck.exfat" || exit 1
    # Start BlueZ even on a machine without a physical adapter. Do not pass
    # through host devices or manufacture a simulated Bluetooth controller.
    install -d "$mnt/etc/modules-load.d"
    printf 'bluetooth\n' >"$mnt/etc/modules-load.d/90-tandem-bluetooth.conf"
    display_unit=tandem-vm
    if [[ $login_mode == sddm ]]; then display_unit=sddm; fi
    install -d "$mnt/etc/systemd/system/$display_unit.service.d"
    cat >"$mnt/etc/systemd/system/$display_unit.service.d/30-devices.conf" <<'UNITS'
[Unit]
Wants=bluetooth.service NetworkManager.service udisks2.service
After=bluetooth.service NetworkManager.service udisks2.service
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
(umask 077; set -C; openssl rand -hex 8 >"$passfile")
printf 'tandem:%s\n' "$(cat "$passfile")" | chroot "$mnt" chpasswd
chroot "$mnt" runuser -u tandem -- mkdir -p /home/tandem/{Desktop,Documents,Downloads,Pictures}
# Render synthetic test cards with the project's own Qt test utility.
if [[ ${TANDEM_SAMPLES:-1} == 1 ]]; then
    chroot "$root" bash -ec 'cd /build && c++ -fPIC -std=c++17 screen-fixture.cpp -o cards $(pkg-config --cflags --libs Qt6Gui Qt6Core)'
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
if [[ $login_mode == auto ]]; then
    install -m644 "$here/guest/tandem-vm.service" "$mnt/etc/systemd/system/"
fi
if [[ ${TANDEM_VM_INDEX_MODE:-embedded} == service ]]; then
    # Enable only the VM user's socket. systemd passes the listening FD to
    # the indexer at first use. No folder or content extraction is pre-approved.
    test -x "$app/tandem-indexd" && test -x "$app/run-indexd.sh" || exit 1
    units=/usr/lib/systemd/user
    install -d "$mnt$units"
    install -m644 "$src"/platform/systemd/tandem-indexd.{socket,service} "$mnt$units/"
    wants=/home/tandem/.config/systemd/user/sockets.target.wants
    chroot "$mnt" runuser -u tandem -- mkdir -pm700 "$wants"
    chroot "$mnt" runuser -u tandem -- ln -s "$units/tandem-indexd.socket" "$wants/"
    if [[ $login_mode == auto ]]; then
        install -d "$mnt/etc/systemd/system/tandem-vm.service.d"
        printf '[Service]\nEnvironment=TANDEM_INDEX_MODE=service\n' >"$mnt/etc/systemd/system/tandem-vm.service.d/40-index.conf"
    fi
    (cd "$mnt$units" && sha256sum tandem-indexd.{socket,service}) >"$out/index-units.sha256"
fi
if [[ ${TANDEM_PINYIN:-0} == 1 ]]; then
    install -d -m700 -o 1000 -g 1000 "$mnt/home/tandem/.config"{,/fcitx5}
    install -m600 -o 1000 -g 1000 "$here/guest/fcitx5-profile" "$mnt/home/tandem/.config/fcitx5/profile"
    if [[ $login_mode == auto ]]; then
        install -d "$mnt/etc/systemd/system/tandem-vm.service.d"
        printf '[Service]\nEnvironment=QT_IM_MODULE=fcitx\n' >"$mnt/etc/systemd/system/tandem-vm.service.d/10-pinyin.conf"
    fi
fi
if [[ -n ${TANDEM_AI_DIR:-} ]]; then
    [[ -x $app/aci-manager && -x $app/aci-mcp && -x $app/tandem-windows ]]
    bash "$here/model/install.sh" "$TANDEM_AI_DIR" "$mnt"
    install -m644 "$here/guest/tandem-ai.env" "$mnt/etc/tandem-ai.env"
fi
if [[ -n ${TANDEM_BGE_ARCHIVE:-}${TANDEM_CLIP_DIR:-} ]]; then
    # Keep the optional encoder, model and service settings in the base image.
    # The desktop package also upgrades older guests without ONNX Runtime.
    semantic=/opt/tandem-ai/semantic
    install -d -m755 "$mnt$semantic"
    if [[ -n ${TANDEM_BGE_ARCHIVE:-} ]]; then
        python3 -IB "$root/build/semantic/bge_zh.py" --archive "$TANDEM_BGE_ARCHIVE" "$mnt$semantic"
        chmod 755 "$mnt$semantic/text"
        chmod 644 "$mnt$semantic/text/"*
    fi
    if [[ -n ${TANDEM_CLIP_DIR:-} ]]; then
        install -d -m755 "$mnt$semantic/image"
        install -m644 "$TANDEM_CLIP_DIR"/{text.onnx,vision.onnx,vocab.txt,SOURCE.txt} "$mnt$semantic/image/"
        (cd "$mnt$semantic/image"; sha256sum --strict -c -) <<'DIGESTS'
f8d1a136215f8d36c38d944f48f4f7a7a195e9e9a00609c5b64ffe9d90cab072  text.onnx
d8d6eb8144cc51ea5c0189c1077e33e86e0447c5d27e019ff3b5bf9fae3851ad  vision.onnx
45bbac6b341c319adc98a532532882e91a9cefc0329aa57bac9ae761c27b291c  vocab.txt
21c2b05911a4c39bb83aceed92b4305e4dd4ee068d0bbf38b935063e263c4087  SOURCE.txt
DIGESTS
    fi
    chroot "$root" sh /build/semantic/semantic-build.sh /build/semantic/semantic-worker
    install -m755 "$root/build/semantic/semantic-worker" "$mnt$semantic/"
    install -d "$mnt/etc/systemd/user/tandem-indexd.service.d"
    printf '[Service]\nEnvironment=TANDEM_SEMANTIC_DIR=%s TANDEM_SEMANTIC_WORKER=%s/semantic-worker\n' \
        "$semantic" "$semantic" >"$mnt/etc/systemd/user/tandem-indexd.service.d/20-semantic.conf"
    (cd "$mnt$semantic" && sha256sum semantic-worker */*) >"$out/semantic.sha256"
    # Provide CPU information only for this probe. Keep ONNX registration
    # diagnostics separately so the build log still shows actionable errors.
    python3 -IB "$here/model/check-encoder.py" requests "$mnt$semantic" | \
        timeout 40 unshare --mount --pid --fork --propagation private --mount-proc="$mnt/proc" \
        chroot "$mnt" runuser -u tandem -- env OMP_NUM_THREADS=1 "$semantic/semantic-worker" "$semantic" \
        2>"$out/semantic-probe.log" | \
        python3 -IB "$here/model/check-encoder.py" responses "$mnt$semantic"
    if [[ -s $out/semantic-probe.log ]]; then echo "Encoder diagnostics: $out/semantic-probe.log" >&2; fi
fi
if [[ $login_mode == sddm ]]; then
    # A real display manager and the automatic VM unit must never share a seat.
    test ! -f "$mnt/etc/systemd/system/tandem-vm.service"
    test ! -L "$mnt/etc/systemd/system/graphical.target.wants/tandem-vm.service"
    test -f "$mnt/etc/pam.d/sddm"
    # Let the system password tool use its own translated PAM prompts.
    # Do not change the default locale of the other desktop applications.
    chroot "$mnt" localedef -i zh_CN -f UTF-8 zh_CN.UTF-8
    test -x "$mnt/etc/sddm/wayland-session"
    test -f "$mnt/usr/lib/systemd/system/sddm.service"
    ln -sfnT /usr/lib/systemd/system/sddm.service "$mnt/etc/systemd/system/display-manager.service"
    install -Dm644 "$here/guest/sddm.conf" "$mnt/etc/sddm.conf"
    install -m644 "$here/guest/greeter.sway" "$mnt/etc/tandem-greeter.sway"
    install -Dm755 "$here/guest/greeter.sh" "$mnt/usr/local/libexec/tandem-vm-greeter"
    install -m755 "$here/guest/login-session.sh" "$mnt/usr/local/libexec/tandem-vm-login"
    install -m755 "$here/guest/session.sh" "$mnt/usr/local/libexec/tandem-vm-session"
    # Retain logind and its inhibitors on the login image only. With no
    # pause channel, the override must still prevent native guest suspend.
    test -f "$mnt/usr/lib/systemd/system/systemd-suspend.service"
    install -m755 "$here/guest/vm-pause.py" "$mnt/usr/local/libexec/tandem-vm-pause"
    install -Dm644 "$here/guest/72-tandem-pause.rules" "$mnt/etc/udev/rules.d/72-tandem-pause.rules"
    install -Dm644 "$here/guest/systemd-suspend.service.d/50-tandem-vm-pause.conf" \
        "$mnt/etc/systemd/system/systemd-suspend.service.d/50-tandem-vm-pause.conf"
    (cd "$mnt" && sha256sum usr/local/libexec/tandem-vm-pause etc/udev/rules.d/72-tandem-pause.rules \
        etc/systemd/system/systemd-suspend.service.d/50-tandem-vm-pause.conf \
        usr/lib/systemd/system/systemd-suspend.service) >"$out/vm-pause.sha256"
    if [[ ${TANDEM_GL_TOOLS:-0} == 1 ]]; then
        install -m644 "$here/guest/tandem-login-display.service" "$mnt/etc/systemd/system/"
        install -m755 "$here/guest/login-display.py" "$mnt/usr/local/libexec/tandem-login-display"
        install -m644 "$here/guest/71-tandem-login.rules" "$mnt/etc/udev/rules.d/"
        (cd "$mnt" && sha256sum etc/systemd/system/tandem-login-display.service \
            etc/udev/rules.d/71-tandem-login.rules usr/local/libexec/tandem-login-display \
            usr/local/bin/tandem-{gl-probe,display}) >"$out/login-gpu.sha256"
    fi
    printf 'TANDEM_INDEX_MODE=%s\n' "${TANDEM_VM_INDEX_MODE:-embedded}" >"$mnt/etc/tandem-vm-login.conf"
    if [[ ${TANDEM_BROWSER:-0} == 1 ]]; then
        test -x "$mnt/usr/bin/firefox-esr"
        test -s "$mnt/usr/share/icons/hicolor/48x48/apps/firefox-esr.png"
        # The VM opts out of telemetry. A first-run reporting notice would
        # otherwise open a second, unreachable tab even for about:blank.
        policy="$mnt/usr/share/firefox-esr/distribution/policies.json"
        test ! -e "$policy" && test ! -L "$policy" || exit 2
        printf '%s\n' '{"policies":{"DisableTelemetry":true,"OverrideFirstRunPage":"","OverridePostUpdatePage":""}}' >"$policy"
        (cd "$mnt" && sha256sum usr/share/firefox-esr/distribution/policies.json usr/lib/firefox-esr/firefox-esr) \
            >"$out/browser.sha256"
        echo 'TANDEM_BROWSER=1' >>"$mnt/etc/tandem-vm-login.conf"
    fi
    if [[ ${TANDEM_WIFI_AGENT:-0} == 1 ]]; then
        test -x "$mnt/usr/bin/nm-applet"
        echo 'TANDEM_WIFI_AGENT=1' >>"$mnt/etc/tandem-vm-login.conf"
    fi
    if [[ ${TANDEM_PINYIN:-0} == 1 ]]; then
        echo 'QT_IM_MODULE=fcitx' >>"$mnt/etc/tandem-vm-login.conf"
    fi
    theme=/usr/share/sddm/themes/tandem
    install -d "$mnt$theme" "$mnt/usr/local/share/"{wayland-sessions,xsessions}
    install -m644 "$src/platform/session/sddm"/{Main.qml,metadata.desktop,theme.conf,wallpaper-light.jpg,wallpaper-dark.jpg} "$mnt$theme/"
    # This guest can pause only after the authenticated desktop has locked.
    printf '\nPowerMode=session-only\n' >>"$mnt$theme/theme.conf"
    sed 's|=/opt/tandem/session/start.sh$|=/usr/local/libexec/tandem-vm-login|' \
        "$src/platform/session/tandem.desktop" >"$mnt/usr/local/share/wayland-sessions/tandem.desktop"
    grep -qx 'Exec=/usr/local/libexec/tandem-vm-login' "$mnt/usr/local/share/wayland-sessions/tandem.desktop"
    (cd "$mnt" && sha256sum etc/{sddm.conf,tandem-greeter.sway,tandem-vm-login.conf} \
        usr/local/libexec/tandem-vm-{greeter,login,session} usr/local/share/wayland-sessions/tandem.desktop \
        usr/share/sddm/themes/tandem/*) >"$out/login.sha256"
else
    ln -s ../tandem-vm.service "$mnt/etc/systemd/system/graphical.target.wants/tandem-vm.service"
fi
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
    APPEND root=LABEL=TANDEMROOT ro rootwait noresume console=tty0 console=ttyS0,115200n8 quiet
CFG
extlinux --install "$mnt/boot/extlinux"
chroot "$mnt" dpkg-query -W >"$out/packages.tsv"
(cd "$app" && find . -type f -print0 | sort -z | xargs -0 sha256sum) >"$out/payload.sha256"
umount "$mnt"
losetup -d "$loop"
loop=
local_image=$(mktemp "$scratch/packed-XXXXXX.qcow2")
qemu-img convert -c -f raw -O qcow2 -o compression_type=zstd "$raw" "$local_image"
qemu-img check "$local_image"
digest=$(sha256sum "$local_image" | cut -d' ' -f1)
cp --sparse=always "$local_image" "$image"
printf '%s  tandem.qcow2\n' "$digest" >"$out/SHA256SUMS"
(cd "$out" && sha256sum tandem-desktop-vm.deb >>SHA256SUMS)
(cd "$out" && sha256sum -c SHA256SUMS)
if [[ $login_mode == sddm ]]; then
    # Keep the original digest next to the local build record, off the share.
    (umask 077; set -C; printf '%s  tandem.qcow2\n' "$digest" >"$work/${out##*/}.sha256")
fi
unlink "$local_image"
if [[ ${TANDEM_KEEP_CURRENT:-0} == 0 ]]; then ln -sfn "$out" "$work/current"; fi
printf 'Built %s\n' "$image"
