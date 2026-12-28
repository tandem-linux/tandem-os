#!/bin/bash
# Build in a Debian 13 development environment. No installation or downloads.
set -euo pipefail
[[ $# == 2 ]] || { echo 'usage: build.sh swaylock_1.8.2.orig.tar.gz NEW_OUTPUT_DIR' >&2; exit 2; }
archive=$(realpath -e -- "$1")
here=$(cd -- "$(dirname -- "$0")" && pwd -P)
out=$2
[[ -f $archive && ! -e $out && ! -L $out ]]
expected=a7ea1ad1e3689697e628d37ccffb2ac6bedb70fe51ddad27e4fb7e6849924686
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
cp -- "$archive" "$tmp/upstream.tar.gz"
(cd "$tmp" && echo "$expected  upstream.tar.gz" | sha256sum -c -)
mkdir "$tmp/src"
tar -xzf "$tmp/upstream.tar.gz" --no-same-owner --strip-components=1 -C "$tmp/src"
python3 -B "$here/prepare.py" "$tmp/src"
meson setup "$tmp/obj" "$tmp/src" --prefix=/usr --sysconfdir=/etc --buildtype=release \
    --wrap-mode=nodownload -Dpam=enabled -Dgdk-pixbuf=enabled -Dman-pages=disabled
meson compile -C "$tmp/obj" -j 2
readelf -Wd "$tmp/obj/swaylock" >"$tmp/links"
for dep in libpam.so.0 libgdk_pixbuf-2.0.so.0 libpangocairo-1.0.so.0; do
    grep -Fq "[$dep]" "$tmp/links"
done
mkdir -m755 -- "$out"
install -m755 "$tmp/obj/swaylock" "$out/tandem-lock"
install -m644 "$tmp/src/LICENSE" "$out/swaylock.LICENSE"
(cd "$here" && sha256sum prepare.py tandem-face.h build.sh) >"$out/source.sha256"
(cd "$out" && sha256sum tandem-lock swaylock.LICENSE) >"$out/binary.sha256"
