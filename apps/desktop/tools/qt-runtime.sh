#!/usr/bin/env bash
# Assemble the unmodified Qt runtime. No Python bindings or interpreter needed.
set -euo pipefail
export LC_ALL=C
umask 022

if (( $# < 2 || $# > 3 )); then
    echo "Usage: $0 /path/to/PyQt5/Qt5 NEW_RUNTIME_DIRECTORY [SOURCE_NOTICE_CACHE]" >&2
    exit 2
fi
root=$(cd "$(dirname "$0")/.." && pwd -P)
qt=$(cd "$1" && pwd -P)
destination=$(realpath -m -- "$2")
cache=${3:-${XDG_CACHE_HOME:-$HOME/.cache}/tandem/qt-sources}
meta="$qt/../../pyqt5_qt5-5.15.19.dist-info"
if [[ ! -f "$meta/METADATA" || ! -f "$meta/LICENSE" ]]; then
    echo "Expected the Linux x86_64 PyQt5-Qt5 5.15.19 wheel layout." >&2
    exit 2
fi
if [[ -e "$destination" ]]; then
    echo "Choose a new output directory: $destination" >&2
    exit 2
fi
mkdir -p -- "$(dirname "$destination")" "$cache"
build=$(mktemp -d "$(dirname "$destination")/.tandem-qt.XXXXXXXX")
trap 'rm -rf -- "$build"' EXIT
tree="$build/runtime"
mkdir -p "$tree"/{lib,plugins,qml,licenses/qt-components}
sha_check() {
    printf '%s  %s\n' "$1" "$2" | sha256sum --check --status
}
if ! sha_check 435b9fd09d96835345f029b968b1be2062dfe78af66a50831175c1dd06a856d7 "$qt/lib/libQt5Core.so.5"; then
    echo "QtCore differs from the pinned Linux wheel." >&2
    exit 2
fi

# Native UI supports SVGs, JPEG artwork and PNGs (PNG is in QtGui).
components=(
    plugins/platforms/libqxcb.so plugins/platforms/libqwayland-generic.so
    plugins/platforms/libqwayland-egl.so plugins/platforms/libqoffscreen.so
    plugins/platforms/libqminimal.so plugins/xcbglintegrations
    plugins/wayland-decoration-client plugins/wayland-shell-integration
    plugins/wayland-graphics-integration-client plugins/platforminputcontexts
    plugins/platformthemes plugins/iconengines
    plugins/imageformats/libqjpeg.so plugins/imageformats/libqgif.so
    plugins/imageformats/libqico.so plugins/imageformats/libqsvg.so
    qml/QtQuick.2 qml/QtQuick/Controls.2 qml/QtQuick/Templates.2
    qml/QtQuick/Layouts qml/QtQuick/Window.2 qml/QtGraphicalEffects
    qml/QtQml/qmldir qml/QtQml/libqmlplugin.so qml/QtQml/Models.2
    qml/QtQml/WorkerScript.2
)
tar -C "$qt" --exclude=designer --exclude='*.qmltypes' -cf - "${components[@]}" |
    tar -C "$tree" -xf -

# Qt Quick's software renderer is in libQt5Quick. ELF dependencies of both
# dlopen'ed plugins and explicitly linked modules must be included.
mapfile -t queue < <(find "$tree/plugins" "$tree/qml" -type f -name '*.so' | sort)
for module in Core DBus Gui Widgets Quick Qml Network; do
    cp -L -- "$qt/lib/libQt5$module.so.5" "$tree/lib/"
    queue+=("$tree/lib/libQt5$module.so.5")
done
for (( i=0; i < ${#queue[@]}; i++ )); do
    while IFS= read -r soname; do
        if [[ -f "$qt/lib/$soname" && ! -e "$tree/lib/$soname" ]]; then
            cp -L -- "$qt/lib/$soname" "$tree/lib/"
            queue+=("$tree/lib/$soname")
        fi
    done < <(readelf -d "${queue[i]}" | sed -n 's/.*(NEEDED).*\[\([^]]*\)\].*/\1/p')
done

# Pin upstream notices to the same source tag as the runtime. Get each archive
# once; passing an existing cache makes the whole assembly usable offline.
fetch_pinned() {
    local name=$1 expected=$2 url=$3 found="$cache/$1"
    if [[ ! -f "$found" ]]; then
        curl --fail --location --show-error --silent "$url" --output "$build/download"
        sha_check "$expected" "$build/download" || { echo "Download checksum mismatch: $name" >&2; exit 1; }
        mv -- "$build/download" "$found"
    fi
    sha_check "$expected" "$found" || { echo "Cached checksum mismatch: $name" >&2; exit 1; }
}
tag=v5.15.19-lts-lgpl
while read -r module digest; do
    archive="$module-$tag.tar.gz"
    fetch_pinned "$archive" "$digest" "https://codeload.github.com/qt/$module/tar.gz/refs/tags/$tag"
    # Preserve attribution metadata and license files in their upstream paths.
    tar -tzf "$cache/$archive" | awk '
        /\/$/ { next }
        /\/src\// {
            name=tolower($0); sub(/^.*\//,"",name)
            if (name ~ /(licen[cs]e|copying|copyright|notice)/ ||
                name=="qt_attribution.json" || (name ~ /^readme/ && $0 ~ /\/3rdparty\//)) print
        }' > "$build/paths"
    if [[ -s "$build/paths" ]]; then
        tar -C "$tree/licenses/qt-components" --no-recursion --no-same-owner -xzf "$cache/$archive" -T "$build/paths"
    fi
done <<'MODULES'
qtbase 5e260a49539f156f91067c213b40fbb051e32698f3062a9dff190e3d75f9db3b
qtdeclarative d35a7fb96cc772c9f9b965a9ea9035cf4a620cd72d3638e4224d58a885162c22
qtgraphicaleffects efdbff83a47589772248e5a2f4932e0d1eeaf92e9a95ebfdc1ea5407fc90e077
qtquickcontrols2 d0c2535ef2ddb7bb94f976871c70d21d455c60fc1ff395395f43b0b7ee269a86
qtsvg 859d26405981f37dedd6897d797c3deabec2000bdaa00e1699d7525a1cfebcc6
qtwayland a7499b4c7b5306dfabb8e0afee79d91d0da04882913f37a3dcd44f6a861f633e
MODULES
icu='icu-56.1-license.html'
fetch_pinned "$icu" a4fd81c0bb0aee44d90376562f53c62d17ce252b93190251d172ec837ee5c6c8 \
    https://raw.githubusercontent.com/unicode-org/icu/release-56-1/icu4c/license.html
cp "$cache/$icu" "$tree/licenses/"
cp "$meta/LICENSE" "$tree/licenses/LGPL-3.0.txt"
tar -xOzf "$cache/qtbase-$tag.tar.gz" qtbase-5.15.19-lts-lgpl/LICENSE.GPL3 > "$tree/licenses/GPL-3.0.txt"
cp "$root/THIRD_PARTY.md" "$tree/licenses/"
cp "$meta/METADATA" "$tree/licenses/Qt-runtime-metadata.txt"
chmod -R a+rX -- "$tree"
(cd "$tree" && find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum) > "$tree/SHA256SUMS"
mv -T -- "$tree" "$destination"
printf 'Created %s\n' "$destination"
