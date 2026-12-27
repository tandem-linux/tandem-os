#!/bin/bash
# Only the private instances below receive display or IPC connections.
set -euo pipefail
cd "$(dirname "$0")"
umask 077
[[ $(id -u) != 0 && $# -le 1 ]] || exit 2
driver=outputs.py
files=(light.jpg dark.jpg report.json)
if [[ ${1:-} == --tiled || ${1:-} == --record-tiled ]]; then
    driver=tiled.py
    files=(report.json)
    for theme in light dark; do
        for scene in start swapped returned split restored; do files+=("$theme-$scene.jpg"); done
    done
    if [[ $1 == --record-tiled ]]; then
        [[ -n ${TANDEM_OUTPUT_DIR:-} && ! -e $TANDEM_OUTPUT_DIR ]] || exit 2
        files+=(light.mp4 dark.mp4)
    fi
elif [[ ${1:-} == --scale ]]; then
    driver=scale.py
    files=(light-125.jpg dark-125.jpg light-150.jpg dark-150.jpg report.json)
elif [[ $# != 0 ]]; then
    exit 2
fi
work=$(mktemp -d /dev/shm/tandem-outputs.XXXXXXXX)
trap 'rm -rf -- "$work"' EXIT
export TMPDIR="$work"
bash build.sh "$work/client" --focus
mounts=()
if [[ ${1:-} == --record-tiled ]]; then
    mounts+=(--ro-bind "$PWD/../../apps/desktop/tests/private_record.py" /lab/record.py)
    # FFmpeg may use Debian alternatives. Bind only those two library targets.
    for lib in libblas liblapack; do
        alt="/etc/alternatives/$lib.so.3-x86_64-linux-gnu"
        if [[ -L $alt && $(realpath "$alt") == /usr/lib/* ]]; then
            mounts+=(--ro-bind "$(realpath "$alt")" "$alt")
        fi
    done
fi
if [[ $driver == tiled.py && -n ${TANDEM_SWAYBG_BINARY:-} ]]; then
    mounts+=(--ro-bind "$TANDEM_SWAYBG_BINARY" /lab/swaybg)
fi
for f in outputs.py scale.py tiled.py probe.py verify_focus.py Dual.qml Glass.qml MoveFromBar.js; do
    mounts+=(--ro-bind "$PWD/$f" "/lab/$f")
done
for theme in light dark; do
    mounts+=(--ro-bind "$PWD/../../apps/desktop/assets/wallpaper-$theme.jpg" "/lab/$theme.jpg")
done
if [[ -n ${TANDEM_QT_RUNTIME:-} ]]; then mounts+=(--ro-bind "$TANDEM_QT_RUNTIME" /qt); fi
if [[ -n ${SWAY_LAB_PREFIX:-} ]]; then mounts+=(--ro-bind "$SWAY_LAB_PREFIX" /sway); fi
if [[ -n ${NIRI_LAB_BINARY:-} ]]; then
    mounts+=(--ro-bind "$NIRI_LAB_BINARY" /lab/niri)
    if [[ -n ${NIRI_LAB_LIBS:-} ]]; then mounts+=(--ro-bind "$NIRI_LAB_LIBS" /niri-libs); fi
fi
mkdir "$work/shots"
printf 'lab:x:%s:%s:Lab:/tmp/home:/bin/false\n' "$(id -u)" "$(id -g)" >"$work/passwd"
printf 'lab:x:%s:\n' "$(id -g)" >"$work/group"
cat >"$work/sway.conf" <<'CONF'
xwayland disable
focus_follows_mouse no
default_border none
output HEADLESS-1 mode 1000x600 position 0 0 scale 1
output HEADLESS-2 mode 1700x1200 position 1000 0 scale 2
CONF
timeout 100 /usr/bin/bwrap --unshare-all --unshare-user --disable-userns --new-session \
    --die-with-parent --cap-drop ALL --clearenv --setenv PATH /usr/bin:/bin \
    --setenv LANG C.UTF-8 --ro-bind /usr /usr --symlink usr/bin /bin \
    --symlink usr/lib /lib --symlink usr/lib64 /lib64 --proc /proc --dev /dev \
    --ro-bind /etc/ld.so.cache /etc/ld.so.cache --ro-bind /etc/fonts /etc/fonts \
    --ro-bind "$work/passwd" /etc/passwd --ro-bind "$work/group" /etc/group \
    --size 268435456 --tmpfs /tmp --ro-bind "$work/client" /lab/client \
    --ro-bind "$work/client-focus" /lab/client-focus --ro-bind "$work/sway.conf" /lab/sway.conf \
    --ro-bind "$PWD/Native.qml" /project/platform/wayland-lab/Native.qml \
    --ro-bind "$PWD/MoveFromBar.js" /project/platform/wayland-lab/MoveFromBar.js \
    --ro-bind "$PWD/../../apps/desktop/assets/symbols" /lab/symbols \
    --ro-bind "$PWD/../../apps/desktop/qml" /project/apps/desktop/qml \
    --ro-bind "$PWD/../../apps/desktop/tests/headless_pointer.py" /lab/pointer.py \
    --bind "$work/shots" /shots "${mounts[@]}" --remount-ro / --chdir /lab \
    -- /usr/bin/python3 -IB "/lab/$driver"
if [[ -n ${TANDEM_OUTPUT_DIR:-} ]]; then
    mkdir "$TANDEM_OUTPUT_DIR"
    for file in "${files[@]}"; do cp "$work/shots/$file" "$TANDEM_OUTPUT_DIR/"; done
fi
