#!/bin/bash
# Exercise the packagers offline with inert amd64 ELF stand-ins. Never install or run a package.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
unset TANDEM_LOCK_DIR
export SOURCE_DATE_EPOCH=1700000000
mkdir -p "$tmp/src" "$tmp/qt"/{lib,qml,plugins/platforms,licenses} "$tmp/notices"
# Copy only packaging inputs, never reuse or replace a developer's binaries.
git ls-files -z -- scripts/package*.sh apps/desktop/{assets,qml,tools,*.md,run*.sh} \
    docs platform/{boot,session,systemd} services/{aci/sdk/python,wish-gateway/LICENSE-Go} \
    workers/{semantic/bge_zh.py,wish-model} | tar -cf - --null -T - | tar -xf - -C "$tmp/src"
for file in LICENSE services/aci/LICENSE workers/wish-model/LICENSE-tandem; do
    install -Dm644 "$file" "$tmp/src/$file"
done
cd "$tmp/src"
chmod +x platform/session/stage.sh apps/desktop/run.sh apps/desktop/tools/{tandem-agent,window-demo,local-assistant}
for bin in tandem-os tandem-indexd tandem-wish-gateway tandem-windows tandem-tasks aci-manager aci-cli aci-mcp; do
    install -m755 /usr/bin/true "apps/desktop/$bin"
done
install /usr/bin/true "$tmp/qt/lib/libQt5Core.so.5"
touch "$tmp/qt/plugins/platforms/libqwayland-generic.so"
echo 'Qt notice fixture' >"$tmp/qt/licenses/fixture"
echo 'Rust notice fixture' >"$tmp/notices/fixture"
(cd "$tmp/qt" && sha256sum lib/libQt5Core.so.5 licenses/fixture >SHA256SUMS)
check_tree() {
    local dir=$1 variant=$2
    cmp LICENSE "$dir/LICENSE"
    cmp apps/desktop/THIRD_PARTY.md "$dir/THIRD_PARTY.md"
    cmp "$tmp/qt/licenses/fixture" "$dir/runtime/licenses/fixture"
    if [[ $variant != agent ]]; then cmp services/wish-gateway/LICENSE-Go "$dir/LICENSE-Go"; fi
    if [[ $variant == base ]]; then
        [[ ! -e $dir/LICENSE-ACI ]]
    else
        cmp services/aci/LICENSE "$dir/LICENSE-ACI"
        cmp LICENSE "$dir/tools/wish-model/LICENSE-tandem"
        cmp "$tmp/notices/fixture" "$dir/third-party/fixture"
    fi
}
for variant in base full agent; do
    out=$tmp/$variant
    args=("$out" "$tmp/qt")
    script=package.sh
    if [[ $variant != base ]]; then args+=("$tmp/notices"); fi
    if [[ $variant == agent ]]; then script=package-agent.sh; fi
    bash "scripts/$script" "${args[@]}"
    mkdir "$out/portable"
    tar -xzf "$out"/*.tar.gz --strip-components=1 -C "$out/portable"
    check_tree "$out/portable" "$variant"
    if [[ $variant != agent ]]; then
        dpkg-deb -x "$out"/*.deb "$out/deb"
        check_tree "$out/deb/opt/tandem" "$variant"
        {
            printf 'tandem OS\n\n'
            cat LICENSE
            if [[ $variant == full ]]; then printf '\n\nACI\n\n'; cat services/aci/LICENSE; fi
        } >"$out/expected"
        cmp -n "$(stat -c %s "$out/expected")" "$out/expected" "$out/deb/usr/share/doc/tandem-os/copyright"
    fi
done
# Direct staging must not mix current terms into historical bundles.
mv "$tmp/base/portable/LICENSE" "$tmp/old-license"
platform/session/stage.sh "$tmp/base/portable" "$tmp/old.deb" 2>"$tmp/old.log"
grep -q 'legacy bundle' "$tmp/old.log"
dpkg-deb -x "$tmp/old.deb" "$tmp/old"
[[ ! -e $tmp/old/opt/tandem/LICENSE && ! -e $tmp/old/usr/share/doc/tandem-os/copyright ]]
cmp services/wish-gateway/LICENSE-Go "$tmp/old/opt/tandem/LICENSE-Go"
mv "$tmp/full/portable/LICENSE-ACI" "$tmp/aci-license"
if platform/session/stage.sh "$tmp/full/portable" "$tmp/broken.deb" 2>"$tmp/error"; then exit 1; fi
grep -q 'missing ACI license' "$tmp/error"
[[ ! -e $tmp/broken.deb ]]
echo 'PASS project, ACI and third-party licenses in two desktop archives, two Debian packages and standalone Agent'
