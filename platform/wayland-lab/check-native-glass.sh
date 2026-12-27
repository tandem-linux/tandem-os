#!/bin/bash
# A real offline Qt desktop and the same Preview with compositor decorations.
set -euo pipefail
cd "$(dirname "$0")"
umask 077
[[ $(id -u) -ne 0 && $# -le 1 ]] || exit 2
mode=${1:---single}
compact=0
if [[ $mode == --compact-menu ]]; then
    mode=--unified
    compact=1
    export TANDEM_MENU_LAYER=1 TANDEM_TITLE_BLUR=1
fi
[[ $mode == --single || $mode == --overlap || $mode == --unified || $mode == --unified-lock || $mode == --scale || $mode == --scale-fit ]] || exit 2
desktop=${TANDEM_FRAME_DESKTOP:-"$PWD/../../apps/desktop"}
niri=${NIRI_LAB_BINARY:-$(command -v niri || true)}
[[ -x "$desktop/tandem-os" && -f "$niri" && -x "$niri" ]] ||
    { echo "Build apps/desktop and provide niri 26.04 first" >&2; exit 1; }
out=${NIRI_GLASS_DIR:?Select a new directory for screenshots and measurements}
[[ ! -e "$out" ]] || { echo "Output directory already exists" >&2; exit 2; }
work=$(mktemp -d "${TMPDIR:-/dev/shm}/td-native-glass.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
export TMPDIR="$work"
client_mode=()
if [[ $mode == --scale || $mode == --scale-fit ]]; then
    client_mode=(--title-blur)
elif [[ ${TANDEM_TITLE_BLUR:-0} == 1 ]]; then
    [[ $mode == --unified ]] || exit 2
    client_mode=(--title-blur)
fi
bash build.sh "$work/client" "${client_mode[@]}"
mkdir "$work/shots"
# Pin the executable and its QML for the entire off/on comparison. A parallel
# desktop link must not replace the mounted inode or mix two frame designs.
cp "$desktop/tandem-os" "$work/tandem-os"
cp -R "$desktop/qml" "$work/qml"
mounts=(--ro-bind "$work/tandem-os" /desktop/tandem-os --ro-bind "$work/qml" /desktop/qml
        --ro-bind "$desktop/assets" /desktop/assets)
for f in native-glass.py niri-lab.py NativeGlass.qml NativeOverlap.qml GlassTarget.qml Preview.qml; do
    cp "$PWD/$f" "$work/$f"
    mounts+=(--ro-bind "$work/$f" "/lab/$f")
done
if [[ $mode == --scale || $mode == --scale-fit ]]; then
    mounts+=(--ro-bind "$PWD/niri-scale.py" /lab/niri-scale.py
             --ro-bind "$PWD/NiriScaleChart.qml" /lab/NiriScaleChart.qml
             --ro-bind "$PWD/../../apps/desktop/tests/headless_pointer.py" /lab/pointer.py)
fi
if [[ $mode == --scale-fit ]]; then mounts+=(--ro-bind "$PWD/niri-fit.py" /lab/niri-fit.py); fi
if [[ $mode == --unified || $mode == --unified-lock ]]; then
    if [[ ${TANDEM_TITLE_BLUR:-0} == 1 ]]; then mounts+=(--setenv TITLE_BLUR 1); fi
    if [[ $compact == 1 ]]; then mounts+=(--setenv COMPACT_MENU 1 --ro-bind "$PWD/compact-menu.py" /lab/compact-menu.py); fi
    if [[ ${TANDEM_MENU_LAYER:-0} == 1 ]]; then mounts+=(--setenv MENU_LAYER 1); fi
    if [[ ${TANDEM_VERIFY_MENU_COMMIT:-0} == 1 ]]; then
        [[ ${TANDEM_MENU_LAYER:-0} == 1 && $compact == 0 ]] || exit 2
        mounts+=(--setenv VERIFY_MENU_COMMIT 1)
    fi
    export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-"$work/target"}
    cargo build --offline --locked --manifest-path sway-frame/Cargo.toml --bin tandem-niri-frame
    cargo test --offline --locked --manifest-path niri-focus/Cargo.toml --test real --no-run --message-format=json > "$work/observer.jsonl"
    observer=$(python3 -IB -c 'import json,sys
bins=[m["executable"] for m in map(json.loads,sys.stdin)
      if m.get("executable") and m.get("target",{}).get("name")=="real"]
assert len(bins)==1
print(bins[0])' < "$work/observer.jsonl")
    cp "$CARGO_TARGET_DIR/debug/tandem-niri-frame" "$work/adapter"
    mounts+=(--ro-bind "$work/adapter" /lab/adapter --ro-bind "$observer" /lab/observer
             --ro-bind "$PWD/niri-pair.py" /lab/niri-pair.py
             --ro-bind "$PWD/../../apps/desktop/tests/headless_pointer.py" /lab/pointer.py)
    if [[ $mode == --unified-lock ]]; then
        # The nested display stays locked until teardown. No passwords,
        # system PAM config, login service or outer session are available.
        printf 'auth required pam_deny.so\naccount required pam_deny.so\n' >"$work/deny"
        mounts+=(--setenv CHECK_LOCK 1 --ro-bind "$work/niri-lab.py" /lab/check.py
                 --ro-bind "$work/deny" /etc/pam.d/swaylock --ro-bind "$work/deny" /etc/pam.d/other)
    elif [[ ${TANDEM_FRAME_RECORD:-0} == 1 ]]; then
        mounts+=(--setenv RECORD 1 --ro-bind "$PWD/../../apps/desktop/tests/private_record.py" /lab/private_record.py)
        for lib in libblas liblapack; do
            alt="/etc/alternatives/$lib.so.3-x86_64-linux-gnu"
            if [[ -L $alt && $(realpath "$alt") == /usr/lib/* ]]; then
                mounts+=(--ro-bind "$(realpath "$alt")" "$alt")
            fi
        done
    fi
fi
if [[ -n ${TANDEM_QT_RUNTIME:-} ]]; then mounts+=(--ro-bind "$TANDEM_QT_RUNTIME" /qt); fi
if [[ -n ${SWAY_LAB_PREFIX:-} ]]; then mounts+=(--ro-bind "$SWAY_LAB_PREFIX" /sway); fi
if [[ -n ${NIRI_LAB_LIBS:-} ]]; then mounts+=(--ro-bind "$NIRI_LAB_LIBS" /niri-libs); fi
printf 'lab:x:%s:%s:Lab:/tmp/home:/bin/false\n' "$(id -u)" "$(id -g)" >"$work/passwd"
printf 'lab:x:%s:\n' "$(id -g)" >"$work/group"
timeout 150 /usr/bin/bwrap --unshare-all --unshare-user --disable-userns --new-session \
    --die-with-parent --cap-drop ALL --clearenv --setenv PATH /usr/bin:/bin \
    --setenv LANG C.UTF-8 --ro-bind /usr /usr --symlink usr/bin /bin \
    --symlink usr/lib /lib --symlink usr/lib64 /lib64 --proc /proc --dev /dev \
    --ro-bind /etc/ld.so.cache /etc/ld.so.cache --ro-bind /etc/fonts /etc/fonts \
    --ro-bind "$work/passwd" /etc/passwd --ro-bind "$work/group" /etc/group \
    --size 402653184 --tmpfs /tmp --ro-bind "$work/client" /lab/client \
    --ro-bind "$niri" /lab/niri --bind "$work/shots" /shots "${mounts[@]}" \
    --remount-ro / --chdir /lab -- /usr/bin/python3 -IB /lab/native-glass.py "$mode"
# Retain evidence on visual failure as well as success.
mkdir "$out"
cp "$work/shots/metrics.json" "$out/"
if [[ $mode != --unified-lock ]]; then cp "$work/shots/"*.jpg "$out/"; fi
if [[ $mode == --unified && ${TANDEM_FRAME_RECORD:-0} == 1 ]]; then
    cp "$work/shots/"{light,dark}.mp4 "$out/"
fi
python3 -IB -c 'import json,sys
sys.exit(0 if json.load(open(sys.argv[1]))["passed"] is True else 1)' "$out/metrics.json"
echo "PASS niri + NativeFrame measurements in $out"
