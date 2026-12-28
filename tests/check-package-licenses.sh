#!/bin/bash
# Package real Qt 6 ELF probes and shaders offline. Never install or run a package.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
unset TANDEM_LOCK_DIR TANDEM_QT_RUNTIME
export SOURCE_DATE_EPOCH=1700000000
mkdir -p "$tmp/src" "$tmp/notices"
# Copy only packaging inputs, never reuse or replace a developer's binaries.
git ls-files -z -- scripts/package*.sh scripts/check-reproducible.sh apps/desktop/{assets,qml,tools,*.md,run*.sh} \
    docs platform/{boot,session,systemd} services/{aci/sdk/python,wish-gateway/LICENSE-Go} \
    workers/{semantic/bge_zh.py,wish-model} | tar -cf - --null -T - | tar -xf - -C "$tmp/src"
for file in LICENSE services/aci/LICENSE workers/wish-model/LICENSE-tandem; do
    install -Dm644 "$file" "$tmp/src/$file"
done
cd "$tmp/src"
chmod +x scripts/package*.sh platform/session/stage.sh apps/desktop/tools/qt-runtime.sh apps/desktop/run.sh apps/desktop/tools/{tandem-agent,window-demo,local-assistant}
for bin in tandem-wish-gateway tandem-windows tandem-tasks aci-manager aci-cli aci-mcp; do
    install -m755 /usr/bin/true "apps/desktop/$bin"
done
read -ra flags <<<"$(pkg-config --cflags --libs Qt6Core Qt6Qml Qt6Quick)"
c++ -std=c++17 -fPIC -x c++ - -Wl,--no-as-needed "${flags[@]}" -o apps/desktop/tandem-os <<'CPP'
#include <QtCore/qglobal.h>
int main() { return !qVersion(); }
CPP
cp apps/desktop/tandem-os apps/desktop/tandem-indexd
for shader in apps/desktop/qml/shaders/*.frag; do
    "${QT_QSB:-/usr/lib/qt6/bin/qsb}" -o "$shader.qsb" "$shader"
done
echo 'Rust notice fixture' >"$tmp/notices/fixture"
check_tree() {
    local dir=$1 variant=$2
    cmp LICENSE "$dir/LICENSE"
    cmp apps/desktop/THIRD_PARTY.md "$dir/THIRD_PARTY.md"
    [[ ! -e $dir/runtime && -s $dir/qml/shaders/glass.frag.qsb ]]
    grep -Fq "libqt6core6t64 (>= $(pkg-config --modversion Qt6Core | cut -d. -f1-2))" "$dir/QT6-DEPENDS"
    if [[ $variant != agent ]]; then cmp services/wish-gateway/LICENSE-Go "$dir/LICENSE-Go"; fi
    if [[ $variant == base ]]; then
        [[ ! -e $dir/LICENSE-ACI ]]
    else
        cmp services/aci/LICENSE "$dir/LICENSE-ACI"
        cmp LICENSE "$dir/tools/wish-model/LICENSE-tandem"
        cmp workers/wish-model/compute.mjs "$dir/tools/wish-model/compute.mjs"
        cmp apps/desktop/tools/calendar_file.py "$dir/tools/calendar_file.py"
        cmp apps/desktop/qml/CalendarFileReview.qml "$dir/qml/CalendarFileReview.qml"
        cmp docs/CALENDAR-FILES.md "$dir/CALENDAR-FILES.md"
        cmp "$tmp/notices/fixture" "$dir/third-party/fixture"
    fi
}
for variant in base full agent; do
    out=$tmp/$variant
    args=("$out" --system-qt)
    script=package.sh
    if [[ $variant != base ]]; then args+=("$tmp/notices"); fi
    if [[ $variant == agent ]]; then script=package-agent.sh; fi
    bash "scripts/$script" "${args[@]}"
    mkdir "$out/portable"
    tar -xzf "$out"/*.tar.gz --strip-components=1 -C "$out/portable"
    (cd "$out/portable" && sha256sum --strict --quiet -c SHA256SUMS)
    check_tree "$out/portable" "$variant"
    if [[ $variant != agent ]]; then
        dpkg-deb -x "$out"/*.deb "$out/deb"
        check_tree "$out/deb/opt/tandem" "$variant"
        deps=$(dpkg-deb -f "$out"/*.deb Depends)
        [[ $deps == *"$(cat "$out/portable/QT6-DEPENDS")"* && $deps == *qt6-wayland* &&
           $deps == *qt6-svg-plugins* && $deps == *qml6-module-qtquick-controls* && $deps != *qt5* ]]
        {
            printf 'tandem OS\n\n'
            cat LICENSE
            if [[ $variant == full ]]; then printf '\n\nACI\n\n'; cat services/aci/LICENSE; fi
        } >"$out/expected"
        cmp -n "$(stat -c %s "$out/expected")" "$out/expected" "$out/deb/usr/share/doc/tandem-os/copyright"
    fi
done
bash scripts/check-reproducible.sh "$tmp/full" --system-qt "$tmp/notices"
reject() {
    local reason=$1
    shift
    if "$@" >"$tmp/reject.log" 2>&1; then echo "unexpected acceptance: $reason" >&2; exit 1; fi
    grep -Fq "$reason" "$tmp/reject.log" || { cat "$tmp/reject.log" >&2; exit 1; }
    [[ ! -e $tmp/broken.deb ]]
}
stage=("$PWD/platform/session/stage.sh" "$tmp/base/portable" "$tmp/broken.deb")
base=$tmp/base/portable
mkdir -p "$tmp/qt5/lib"
install /usr/bin/true "$tmp/qt5/lib/libQt5Core.so.5"
(cd "$tmp/qt5" && sha256sum lib/libQt5Core.so.5 >SHA256SUMS)
reject 'system-qt' scripts/package.sh "$tmp/rejected" "$tmp/qt5"
reject 'system-qt' scripts/package-agent.sh "$tmp/rejected" "$tmp/qt5" "$tmp/notices"
reject 'Output exists' scripts/package.sh "$tmp/base" --system-qt
[[ ! -e $tmp/rejected ]]
mv "$tmp/qt5" "$base/runtime"
reject 'bundled Qt' "${stage[@]}"
mv "$base/runtime" "$tmp/qt5"
mv "$base/LICENSE" "$tmp/desktop-license"
reject 'missing desktop license' "${stage[@]}"
mv "$tmp/desktop-license" "$base/LICENSE"
mv "$base/tandem-indexd" "$tmp/index"
install /usr/bin/true "$base/tandem-indexd"
reject 'system Qt 6 executable' "${stage[@]}"
if pkg-config --exists Qt5Core; then
    read -ra qt5 <<<"$(pkg-config --cflags --libs Qt5Core)"
    c++ -std=c++17 -fPIC -x c++ - "${qt5[@]}" -o "$base/tandem-indexd" <<'CPP'
#include <QtCore/qglobal.h>
int main() { return !qVersion(); }
CPP
    reject 'system Qt 6 executable' "${stage[@]}"
fi
mv "$tmp/index" "$base/tandem-indexd"
mv "$base/qml/shaders/frame.frag.qsb" "$tmp/shader"
reject 'missing Qt 6 shader' "${stage[@]}"
mv "$tmp/shader" "$base/qml/shaders/frame.frag.qsb"
echo 'tampered' >>"$base/qml/Main.qml"
reject 'bundle checksum mismatch' "${stage[@]}"
echo 'unexpected' >>"$base/QT6-DEPENDS"
reject 'dependency metadata mismatch' "${stage[@]}"
mv "$tmp/full/portable/LICENSE-ACI" "$tmp/aci-license"
reject 'missing ACI license' platform/session/stage.sh "$tmp/full/portable" "$tmp/broken.deb"
echo 'PASS system Qt 6 desktop, Agent, Debian, licenses, reproducibility and rejection checks'
