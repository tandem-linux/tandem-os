#!/bin/bash
# No inherited session address, arbitrary action, or caller-supplied target.
set -euo pipefail
cd "$(dirname "$0")"
[[ $(id -u) -ne 0 && $# -le 1 ]] || exit 2
mode=controls
case "${1:-}" in
    --reorder) mode=reorder;;
    --reorder-control) mode=plain;;
    --record-reorder) mode=record; [[ -n ${TANDEM_OUTPUT_DIR:-} && ! -e $TANDEM_OUTPUT_DIR ]] || exit 2;;
    "") ;;
    *) echo 'usage: ./check-niri-controls.sh [--reorder|--reorder-control|--record-reorder]' >&2; exit 2;;
esac
umask 077
export TMPDIR=$(mktemp -d /dev/shm/tandem-controls.XXXXXXXX)
trap 'rm -rf -- "$TMPDIR"' EXIT
niri=${NIRI_LAB_BINARY:-$(command -v niri || true)}
[[ -f "$niri" && -x "$niri" ]] || { echo 'niri 26.04 required' >&2; exit 1; }
client_args=()
if [[ $mode != controls ]]; then client_args=(--title-blur); fi
bash build.sh "$TMPDIR/client" "${client_args[@]}"
mounts=()
if [[ $mode != controls ]]; then
    mkdir "$TMPDIR/shots"
    mounts+=(--ro-bind "$PWD/NativeGlass.qml" /lab/NativeGlass.qml
        --ro-bind "$PWD/Preview.qml" /lab/Preview.qml
        --ro-bind "$PWD/../../apps/desktop/qml" /desktop/qml
        --ro-bind "$PWD/../../apps/desktop/assets" /desktop/assets)
    if [[ $mode == record ]]; then
        for lib in libblas liblapack; do
            alt="/etc/alternatives/$lib.so.3-x86_64-linux-gnu"
            if [[ -L $alt && $(realpath "$alt") == /usr/lib/* ]]; then
                mounts+=(--ro-bind "$(realpath "$alt")" "$alt")
            fi
        done
    fi
    CARGO_TARGET_DIR="$TMPDIR/target" cargo test --offline --manifest-path niri-focus/Cargo.toml \
        --locked --test real --no-run --message-format=json >"$TMPDIR/build.jsonl"
    observer=$(python3 -IB -c 'import json, sys
binary, = (m["executable"] for m in map(json.loads,sys.stdin)
           if m.get("executable") and m.get("target",{}).get("name")=="real")
print(binary)' <"$TMPDIR/build.jsonl")
    mounts+=(--ro-bind "$observer" /lab/observer --bind "$TMPDIR/shots" /shots
        --ro-bind "$PWD/niri-reorder.py" /lab/niri-reorder.py
        --ro-bind "$PWD/../../apps/desktop/tests/private_record.py" /lab/private_record.py)
fi
for file in niri-controls.py niri-lab.py Controls.qml Dual.qml MoveFromBar.js; do
    mounts+=(--ro-bind "$PWD/$file" "/lab/$file")
done
for theme in light dark; do
    mounts+=(--ro-bind "$PWD/../../apps/desktop/assets/wallpaper-$theme.jpg" "/lab/$theme.jpg")
done
if [[ -n ${TANDEM_QT_RUNTIME:-} ]]; then mounts+=(--ro-bind "$TANDEM_QT_RUNTIME" /qt); fi
if [[ -n ${SWAY_LAB_PREFIX:-} ]]; then mounts+=(--ro-bind "$SWAY_LAB_PREFIX" /sway); fi
if [[ -n ${NIRI_LAB_LIBS:-} ]]; then mounts+=(--ro-bind "$NIRI_LAB_LIBS" /niri-libs); fi
printf 'lab:x:%s:%s:Lab:/tmp/home:/bin/false\n' "$(id -u)" "$(id -g)" >"$TMPDIR/passwd"
printf 'lab:x:%s:\n' "$(id -g)" >"$TMPDIR/group"
timeout 130 /usr/bin/bwrap --unshare-all --unshare-user --disable-userns --new-session \
    --die-with-parent --cap-drop ALL --clearenv --setenv PATH /usr/bin:/bin \
    --setenv LANG C.UTF-8 --ro-bind /usr /usr --symlink usr/bin /bin \
    --symlink usr/lib /lib --symlink usr/lib64 /lib64 --proc /proc --dev /dev \
    --ro-bind /etc/ld.so.cache /etc/ld.so.cache --ro-bind /etc/fonts /etc/fonts \
    --ro-bind "$TMPDIR/passwd" /etc/passwd --ro-bind "$TMPDIR/group" /etc/group \
    --size 268435456 --tmpfs /tmp --ro-bind "$TMPDIR/client" /lab/client \
    --ro-bind "$niri" /lab/niri \
    --ro-bind "$PWD/../../apps/desktop/qml" /project/apps/desktop/qml \
    --ro-bind "$PWD/../../apps/desktop/tests/headless_pointer.py" /lab/pointer.py \
    "${mounts[@]}" --remount-ro / --chdir /lab -- /usr/bin/python3 -IB /lab/niri-controls.py "$mode"
if [[ $mode != controls && -n ${TANDEM_OUTPUT_DIR:-} ]]; then
    mkdir "$TANDEM_OUTPUT_DIR"
    cp "$TMPDIR/shots/"{light,dark}-{start,horizontal,swapped,restored}.jpg "$TMPDIR/shots/"{light,dark}-{out,back}.png "$TMPDIR/shots/report.json" "$TANDEM_OUTPUT_DIR/"
    if [[ $mode == record ]]; then cp "$TMPDIR/shots/"{light,dark}.mp4 "$TANDEM_OUTPUT_DIR/"; fi
fi
