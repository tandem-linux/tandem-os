#!/bin/bash
# Build locally in a private Linux work directory. Run from Linux, including WSL2.
set -euo pipefail
cd -- "$(dirname "$0")"
here=$PWD
work=${TANDEM_BUILD_DIR:-/var/tmp/tandem-distro}
src=${TANDEM_SOURCE:-$here/../tandem-os}
mirror=${DEBIAN_MIRROR:-https://deb.debian.org/debian}
[[ $(id -u) == 0 ]] || { echo 'Run this build in a disposable Linux environment as root.' >&2; exit 2; }
[[ $work == /* && $work != / && ! -L $work ]] || exit 2
install -d -m700 "$work"
work=$(realpath -e "$work")
root=$work/root
[[ ! -L $root ]] || exit 2
exec 9>"$work/.build.lock"
flock -n 9 || { echo 'Another build is in progress.' >&2; exit 2; }
export LC_ALL=C.UTF-8
in_root() {
    chroot "$root" env -i HOME=/root LANG=C.UTF-8 PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
       DEBIAN_FRONTEND=noninteractive "$@"
}
bootstrap() {
    [[ -f $root/etc/debian_version ]] || debootstrap --arch=amd64 --variant=minbase \
        --include=ca-certificates --keyring=/usr/share/keyrings/debian-archive-keyring.gpg \
        trixie "$root" "$mirror"
    grep -q '^13\.' "$root/etc/debian_version"
    install -m644 /etc/resolv.conf "$root/etc/resolv.conf"
    # Stop package postinst scripts from starting daemons during image creation.
    printf '#!/bin/sh\nexit 101\n' >"$root/usr/sbin/policy-rc.d"
    chmod 755 "$root/usr/sbin/policy-rc.d"
    mkdir -p "$root/etc/initramfs-tools"
    printf '%s\n' virtio_pci virtio_blk virtio_gpu virtio_console ext4 >"$root/etc/initramfs-tools/modules"
    echo "deb $mirror trixie main" >"$root/etc/apt/sources.list"
    in_root apt-get -o Acquire::Retries=4 -o Acquire::Languages=none update
    readarray -t pkgs < <(cat "$here/packages" "$here/qt6-runtime" | xargs -n1)
    install_packages "${pkgs[@]}"
    extras
    test -s "$root/boot/$(basename "$(readlink "$root/vmlinuz")")"
    test -s "$root/boot/$(basename "$(readlink "$root/initrd.img")")"
}
install_packages() {
    export root
    unshare --mount --propagation private bash -ec '
        mount -t proc proc "$root/proc"
        mount -t sysfs -o ro sysfs "$root/sys"
        mount -t devpts -o newinstance,ptmxmode=0666 devpts "$root/dev/pts"
        chroot "$root" env -i HOME=/root LANG=C.UTF-8 PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin DEBIAN_FRONTEND=noninteractive apt-get -o Acquire::Retries=4 install --no-install-recommends -y "$@"
    ' -- "$@"
    in_root dpkg --audit
}
extras() {
    local -a optional=()
    if [[ ${TANDEM_BROWSER:-0} == 1 ]]; then
        [[ ${TANDEM_VM_LOGIN:-} == sddm ]] ||
            { echo 'The browser launcher requires the login edition.' >&2; exit 2; }
        optional+=(firefox-esr firefox-esr-l10n-zh-cn)
    fi
    if [[ ${TANDEM_TEST_BLUEZ:-0} == 1 ]]; then
        [[ ${TANDEM_VM_LOGIN:-} == sddm && ${TANDEM_DESKTOP_SERVICES:-0} == 1 ]] ||
            { echo 'The Bluetooth fixture needs SDDM and desktop services.' >&2; exit 2; }
        optional+=(bluez-test-tools)
    fi
    if [[ ${TANDEM_WIFI_AGENT:-0} == 1 ]]; then
        [[ ${TANDEM_VM_LOGIN:-} == sddm && ${TANDEM_DESKTOP_SERVICES:-0} == 1 ]] ||
            { echo 'The Wi-Fi dialog needs SDDM and desktop services.' >&2; exit 2; }
        # Pick a small provider for the packaging dependency. The Tandem
        # session starts only nm-applet and leaves polkit policy unchanged.
        optional+=(network-manager-applet mate-polkit)
    fi
    if [[ ${TANDEM_VM_LOGIN:-} == sddm ]]; then
        optional+=(sddm locales)
    fi
    if [[ -n ${TANDEM_BGE_ARCHIVE:-}${TANDEM_CLIP_DIR:-} ]]; then
        optional+=(libonnxruntime-dev)
    fi
    if [[ ${TANDEM_DESKTOP_SERVICES:-0} == 1 ]]; then
        optional+=(pipewire-audio pipewire-bin wireplumber pulseaudio-utils alsa-utils
                   network-manager bluez systemd-timesyncd upower rtkit wpasupplicant wireless-regdb
                   udisks2 dosfstools exfatprogs
                   gvfs-backends gvfs-fuse fuse3 openssh-client)
    fi
    if [[ ${TANDEM_PINYIN:-0} == 1 ]]; then
        optional+=(fcitx5 fcitx5-pinyin fcitx5-frontend-qt6)
    fi
    if [[ ${TANDEM_INPUT_CHECKS:-0} == 1 ]]; then
        optional+=(wl-clipboard)
    fi
    if [[ ${TANDEM_GL_TOOLS:-0} == 1 ]]; then
        optional+=(mesa-utils libgl1-mesa-dri libegl-mesa0)
    fi
    if (( ${#optional[@]} )); then install_packages "${optional[@]}"; fi
}
sync_source() {
    # Never import host-generated Qt shaders. A full build bakes them with
    # Debian's qsb. A refresh keeps them only after checking the .frag sources.
    local shader_filter='H *.qsb'
    if [[ ${1:-} == refresh ]]; then shader_filter='- *.qsb'; fi
    [[ -f $src/apps/desktop/build.sh && -f $src/services/indexd/FileIndex.cpp ]]
    install -d "$root/build/tandem-os"/{apps/desktop,services/indexd,platform/session}
    # "image" may be a later invocation with a different source checkout.
    for rel in LICENSE services/aci/LICENSE services/wish-gateway/LICENSE-Go; do
        install -Dm644 "$src/$rel" "$root/build/tandem-os/$rel"
    done
    for rel in apps/desktop services/indexd platform/session; do
        rsync -rlt --delete --filter="$shader_filter" --exclude='*.o' --exclude='target/' --exclude='.git/' --exclude='runtime/' \
            --exclude='tandem-os' --exclude='tandem-indexd' --exclude='__pycache__/' \
            --chmod=D755,F644 "$src/$rel/" "$root/build/tandem-os/$rel/"
    done
    install -d "$root/build/tandem-os/platform/systemd"
    install -m644 "$src"/platform/systemd/tandem-indexd.{service,socket} \
        "$root/build/tandem-os/platform/systemd/"
    if [[ -n ${TANDEM_BGE_ARCHIVE:-}${TANDEM_CLIP_DIR:-} ]]; then
        install -d "$root/build/semantic"
        install -m644 "$src"/workers/semantic/{bge_zh.py,semantic-build.sh,semantic-worker.cpp} "$root/build/semantic/"
    fi
    install -D -m644 "$src/workers/semantic/screen-fixture.cpp" "$root/build/screen-fixture.cpp"
    install -d "$root/build/wish-model"
    install -m644 "$src"/workers/wish-model/{frames.mjs,planner.mjs,compute.mjs} "$root/build/wish-model/"
}
native() {
    # Previously provisioned developer roots may only have Qt 5 plus the
    # Qt 6 greeter. Install missing Qt 6 build/runtime packages in the chroot.
    local pkg installed
    local -a missing=()
    installed=$(in_root dpkg-query -W -f='${Package} ${db:Status-Status}\n')
    while read -r pkg; do
        if ! grep -Fxq "$pkg installed" <<<"$installed"; then
            missing+=("$pkg")
        fi
    done < <(cat "$here/qt6-runtime"; xargs -n1 <"$here/packages" | grep '^qt6-')
    if (( ${#missing[@]} )); then install_packages "${missing[@]}"; fi
    sync_source
    in_root bash -c 'cd /build/tandem-os && bash apps/desktop/build.sh'
}
refresh() {
    local diff
    for rel in apps/desktop services/indexd; do
        diff=$(rsync -rcn --delete --out-format='%n' --include='*/' --include='*.cpp' --include='*.h' \
             --include='build.sh' --include='*.frag' --exclude='*' "$src/$rel/" "$root/build/tandem-os/$rel/")
        [[ -z $diff ]] || { echo "Native or shader inputs changed. Run bash build.sh native first." >&2; exit 1; }
    done
    sync_source refresh
}
case ${1:-all} in
    all|bootstrap|extras|native|refresh|image) ;;
    *) echo "usage: bash build.sh [bootstrap|extras|native|refresh|image|all]" >&2; exit 2;;
esac
# Mount temporary kernel interfaces only inside the dedicated namespace.
if [[ ${1:-all} == all || ${1:-all} == bootstrap ]]; then bootstrap; fi
if [[ ${1:-all} == extras ]]; then extras; fi
if [[ ${1:-all} == all || ${1:-all} == native ]]; then native; fi
if [[ ${1:-all} == refresh ]]; then refresh; fi
if [[ ${1:-all} == all || ${1:-all} == image ]]; then
    export work root here
    unshare --mount --propagation private bash "$here/image.sh"
fi
