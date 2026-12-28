#!/bin/bash
# Build a binary package from a trusted, already extracted Linux amd64 bundle.
# Never installs files on the build host. No maintainer scripts or postinst.
set -euo pipefail
fail() { printf 'stage: %s\n' "$*" >&2; exit 1; }
if [[ -v SOURCE_DATE_EPOCH ]];then
    [[ $SOURCE_DATE_EPOCH =~ ^(0|[1-9][0-9]{0,9})$ ]] || fail 'invalid SOURCE_DATE_EPOCH'
    export LC_ALL=C TZ=UTC
fi
(( $# == 2 || $# == 3 )) || fail "usage: $0 BUNDLE_ROOT OUTPUT.deb [VERSION]"
here=$(cd -- "$(dirname -- "$0")" && pwd -P)
root=$(cd -- "$1" && pwd -P)
outdir=$(cd -- "$(dirname -- "$2")" && pwd -P)
name=$(basename -- "$2")
out="$outdir/$name"
version=${3:-4.1.0~preview22-1}
[[ $name == *.deb && ! -e $out && ! -L $out ]] || fail 'choose a new .deb file in an existing directory'
dpkg --validate-version "$version" || fail 'invalid Debian package version'
for file in tandem-os tandem-indexd tandem-wish-gateway run-indexd.sh run.sh assets/wallpaper-light.jpg assets/wallpaper-dark.jpg qml/Main.qml; do
    [[ -f $root/$file ]] || fail "incomplete bundle: missing $file"
done
for dir in assets qml tools; do
    [[ -d $root/$dir ]] || fail "incomplete bundle: missing $dir/"
done
[[ -f $here/sddm/Main.qml && -f $here/sddm/metadata.desktop ]] || fail 'missing SDDM theme'
# ELF64, little endian, EM_X86_64. Never execute the supplied program.
check_amd64() {
    [[ $(od -An -tx1 -N6 "$1" | tr -d ' \n') == 7f454c460201 &&
       $(od -An -tx1 -j18 -N2 "$1" | tr -d ' \n') == 3e00 ]] ||
        fail "not a Linux amd64 ELF: $1"
}
check_amd64 "$root/tandem-os"
check_amd64 "$root/tandem-indexd"
check_amd64 "$root/tandem-wish-gateway"
programs=("$root/tandem-os" "$root/tandem-indexd" "$root/tandem-wish-gateway")
qtdeps=$("$here/../../apps/desktop/tools/qt-runtime.sh" --verify "$root")
umask 022
tmp=$(mktemp -d "$outdir/.tandem-package.XXXXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
pkg=$tmp/tree
app=$pkg/opt/tandem
sessions=$pkg/usr/share/wayland-sessions
greeter=$pkg/usr/share/sddm/themes/tandem
mkdir -p "$pkg/DEBIAN" "$app/session" "$sessions" "$greeter"
for entry in assets qml tools; do
    [[ $tmp != "$root/$entry/"* ]] || fail "choose an output directory outside $entry/"
    cp -a -- "$root/$entry" "$app/"
done
install -m755 "$root"/{tandem-os,tandem-indexd,tandem-wish-gateway,run-indexd.sh,run.sh} "$app/"
agentdeps=
if [[ -f "$root/tools/tandem-agent" ]]; then
    for executable in tandem-windows tandem-tasks aci-cli aci-mcp aci-manager; do
        check_amd64 "$root/$executable"
        programs+=("$root/$executable")
        install -m755 "$root/$executable" "$app/"
    done
    [[ -d "$root/third-party" ]] || fail 'missing Agent dependency notices'
    cp -a "$root/third-party" "$app/"
    if [[ -f "$root/tools/inbox_host.py" ]]; then
        install -d "$app/sdk/python"
        install -m644 "$root"/sdk/python/{tandem_aci.py,_workflow_plan.py,workflow.py,inbox.py,INBOX.md} "$app/sdk/python/"
        if [[ -f "$root/tools/checklist_apps.py" ]]; then
            install -m644 "$root"/sdk/python/{markdown_tasks.py,MARKDOWN_TASKS.md} "$app/sdk/python/"
            if [[ -f "$root/sdk/python/reviewable_inbox.py" ]]; then
                install -m644 "$root"/sdk/python/{reviewable_inbox.py,REVIEWABLE_INBOX.md} "$app/sdk/python/"
            fi
        fi
    fi
    agentdeps='python3 (>= 3.11), dbus-bin, '
fi
install -d "$pkg/usr/lib/systemd/user"
install -m644 "$here"/../systemd/tandem-*.{socket,service} "$pkg/usr/lib/systemd/user/"
for file in "$root"/*.md "$root"/LICENSE* "$root"/COPYING*; do
    if [[ -f $file ]]; then install -m644 "$file" "$app/"; fi
done
install -m644 "$root/QT6-DEPENDS" "$here/../../apps/desktop/SESSION.md" "$app/"
install -m755 "$here"/{start,desktop,lock,password}.sh "$app/session/"
if [[ -n ${TANDEM_LOCK_DIR:-} ]]; then
    locker=$(realpath -e "$TANDEM_LOCK_DIR")
    check_amd64 "$locker/tandem-lock"
    programs+=("$locker/tandem-lock")
    (cd "$here/locker" && sha256sum prepare.py tandem-face.h build.sh) | cmp - "$locker/source.sha256"
    (cd "$locker" && sha256sum tandem-lock swaylock.LICENSE) | cmp - "$locker/binary.sha256"
    install -m755 "$locker/tandem-lock" "$app/session/"
    install -m644 "$locker/swaylock.LICENSE" "$app/session/"
    agentdeps+="libpangocairo-1.0-0, libpango-1.0-0, libcairo2, libgdk-pixbuf-2.0-0, libpam0g, "
fi
install -m644 "$here/sway.conf" "$app/session/"
install -m644 "$here/tandem.desktop" "$sessions/"
cp -a -- "$here/sddm/." "$greeter/"
# Retain the bundle's exact terms alongside the desktop and in Debian's
# standard documentation location. System libraries keep their own notices.
install -d "$pkg/usr/share/doc/tandem-os"
{
    printf 'tandem OS\n\n'
    cat "$app/LICENSE"
    if [[ -f $app/LICENSE-ACI ]]; then
        printf '\n\nACI\n\n'
        cat "$app/LICENSE-ACI"
    fi
    printf '\n\nThird-party notices under /opt/tandem/\n'
    for notice in THIRD_PARTY.md LICENSE-Go third-party session/swaylock.LICENSE; do
        if [[ -e $app/$notice ]]; then printf '  %s\n' "$notice"; fi
    done
} >"$pkg/usr/share/doc/tandem-os/copyright"
# The application bundle is an allowlist, not a file tree to merge into /.
# Reject links to files outside the payload and special files before chmod.
[[ -z $(find "$pkg" ! -type f ! -type d ! -type l -print -quit) ]] || fail 'unsupported special file'
while IFS= read -r -d '' link; do
    [[ $(readlink -- "$link") != /* && $(realpath -e "$link") == "$pkg/"* ]] || fail "unsafe symlink $link"
done < <(find "$pkg" -type l -print0)
find "$pkg" -type d -exec chmod 755 {} +
find "$pkg" -type f -perm /111 -exec chmod 755 {} +
find "$pkg" -type f ! -perm /111 -exec chmod 644 {} +
# Use KiB per entry instead of device-dependent allocation from du.
size=$(find "$pkg/opt" "$pkg/usr" -printf '%y %s\n' |
    awk '$1=="d" {n++;next} {n+=int(($2+1023)/1024)} END {print n}')
# Keep the existing glibc baseline, raising it for binaries built on newer hosts.
glibc=$({ echo 2.38; LC_ALL=C readelf -VW "${programs[@]}" |
    sed -nE 's/.*Name: GLIBC_([0-9.]+) .*/\1/p'; } | sort -V | tail -1)
cat >"$pkg/DEBIAN/control" <<CONTROL
Package: tandem-os
Version: $version
Section: utils
Priority: optional
Architecture: amd64
Maintainer: tandem OS <maintainer@tandem.invalid>
Installed-Size: $size
Depends: ${agentdeps}${qtdeps}, libsqlite3-0, libglib2.0-bin, util-linux, bash (>= 5.1), sway (>= 1.9), swayidle, swaylock (>= 1.8), dbus-daemon, dbus-user-session, libpam-systemd, libc6 (>= $glibc), libstdc++6, libgcc-s1, libwayland-client0, libgl1-mesa-dri, fonts-noto-cjk
Recommends: nodejs, libicu76, poppler-utils, tesseract-ocr, tesseract-ocr-chi-sim, tesseract-ocr-eng, gvfs-backends, gvfs-fuse, udisks2, swaybg, curl, ca-certificates, python3-gi, gir1.2-glib-2.0
Suggests: bubblewrap, ddcutil, libonnxruntime1.21, sddm, foot, passwd, wireplumber, pulseaudio-utils, bluez, network-manager, python3
Description: tandem OS desktop and optional Wayland session
 Native system Qt 6 Quick desktop with an independent Sway session and a separate
 Qt 6 theme for SDDM. This package does not select a default session,
 modify display-manager settings or enable the optional user sockets.
CONTROL
compression=()
if [[ -v SOURCE_DATE_EPOCH ]];then
    # dpkg clamps newer times only. Normalize every staged entry, including
    # older resources, without following symlinks or modifying source inputs.
    find "$pkg" -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +
    compression=(--threads-max=1)
fi
dpkg-deb --root-owner-group -Zxz -z4 "${compression[@]}" --build "$pkg" "$tmp/tandem.deb"
# Link atomically to a new name. Even a concurrent build cannot be overwritten.
ln -T -- "$tmp/tandem.deb" "$out"
printf 'Built %s\n' "$out"
