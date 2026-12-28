#!/bin/bash
# Inspect a newly assembled archive without running any of its binaries.
# System Qt comes from the target distribution, never a user-provided wheel.
set -euo pipefail
export LC_ALL=C
fail() { printf 'qt-runtime: %s\n' "$*" >&2; exit 1; }
[[ $# == 2 && ( $1 == --desktop || $1 == --agent || $1 == --verify ) ]] ||
    fail 'usage: qt-runtime.sh --desktop|--agent|--verify BUNDLE_DIR (system Qt 6 only)'
mode=$1
cd -- "$2"
[[ ! -e runtime && ! -L runtime ]] || fail 'bundled Qt runtimes are not supported; use system Qt 6'
[[ -z $(find . \( -name '*.so' -o -name '*.so.*' \) -print -quit) ]] ||
    fail 'unexpected shared library in system Qt bundle'
[[ -s LICENSE && -s THIRD_PARTY.md ]] || fail 'missing desktop license or third-party notices'
if [[ $mode != --agent && ! -s LICENSE-Go ]]; then fail 'missing Go license'; fi
if [[ $mode == --agent || -f tools/tandem-agent ]]; then
    [[ -s LICENSE-ACI ]] || fail 'missing ACI license'
    [[ -s tools/wish-model/LICENSE-tandem ]] || fail 'missing model tools license'
    [[ -d third-party && -n $(find third-party -type f -size +0c -print -quit) ]] ||
        fail 'missing Agent dependency notices'
fi
for shader in blur frame glass; do
    [[ -s qml/shaders/$shader.frag.qsb ]] || fail "missing Qt 6 shader: $shader.frag.qsb"
done
programs=(tandem-os)
if [[ $mode != --agent ]]; then programs+=(tandem-indexd); fi
minimum=
for program in "${programs[@]}"; do
    [[ -f $program && -x $program && ! -L $program ]] || fail "missing executable: $program"
    header=$(readelf -hW "$program")
    [[ $header == *ELF64* && $header == *'Advanced Micro Devices X86-64'* ]] ||
        fail "not an amd64 ELF: $program"
    libs=$(readelf -dW "$program")
    [[ $libs != *libQt5* && $libs == *'[libQt6Core.so.6]'* && $libs != *'(RPATH)'* && $libs != *'(RUNPATH)'* ]] ||
        fail "expected a system Qt 6 executable without a private library path: $program"
    if [[ $program == tandem-os ]]; then
        [[ $libs == *'[libQt6Quick.so.6]'* && $libs == *'[libQt6Qml.so.6]'* ]] ||
            fail 'desktop must link Qt 6 Quick and QML'
    fi
    # Qt embeds the minimum compatible minor ABI via qt_version_tag.
    version=$(readelf -VW "$program" | sed -nE 's/.*Name: Qt_(6\.[0-9]+) .*/\1/p' | sort -V | tail -1)
    [[ -n $version ]] || fail "missing versioned Qt 6 dependency: $program"
    [[ -z $minimum || $version == "$minimum" ]] || fail 'desktop and index service use different Qt versions'
    minimum=$version
done
depends="libqt6core6t64 (>= $minimum), libqt6dbus6, libqt6gui6, libqt6network6, libqt6qml6, libqt6quick6, libqt6quickcontrols2-6, libqt6widgets6, libqt6svg6, qt6-qpa-plugins, qt6-wayland, qt6-svg-plugins, qml6-module-qtqml, qml6-module-qtqml-models, qml6-module-qtqml-workerscript, qml6-module-qtquick, qml6-module-qtquick-controls, qml6-module-qtquick-layouts, qml6-module-qtquick-templates, qml6-module-qtquick-window"
manifest() {
    find . -type f ! -path ./SHA256SUMS -print0 | sort -z | xargs -0 sha256sum
}
if [[ $mode == --verify ]]; then
    # Compare regenerated lists rather than reading paths from the bundle.
    printf '%s\n' "$depends" | cmp -s - QT6-DEPENDS || fail 'Qt 6 dependency metadata mismatch'
    manifest | cmp -s - SHA256SUMS || fail 'bundle checksum mismatch'
    printf '%s\n' "$depends"
else
    set -C
    printf '%s\n' "$depends" >QT6-DEPENDS
    manifest >SHA256SUMS
fi
