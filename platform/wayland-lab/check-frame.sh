#!/bin/bash
# Private Qt desktop + floating Qt viewer. No inherited session endpoints.
set -euo pipefail
cd "$(dirname "$0")"
umask 077
[[ $(id -u) -ne 0 && ( $# == 0 || ( $# == 1 && $1 == --pair ) ) ]] || exit 2
src="$PWD/../../apps/desktop"
desktop=${TANDEM_FRAME_DESKTOP:-"$src"}
[[ -x "$desktop/tandem-os" ]] || { echo "Build apps/desktop first" >&2; exit 1; }
work=$(mktemp -d /dev/shm/tandem-frame-test.XXXXXXXX)
trap 'rm -rf -- "$work"' EXIT
export TMPDIR="$work"
export CARGO_TARGET_DIR="$work/target"
cargo test --offline --locked --manifest-path sway-frame/Cargo.toml
cargo build --offline --locked --manifest-path sway-frame/Cargo.toml
bash build.sh "$work/client" --focus
mounts=()
if [[ ${1:-} == --pair ]]; then mounts+=(--setenv PAIR 1); fi
for f in frame.py probe.py verify_focus.py Preview.qml; do
    mounts+=(--ro-bind "$PWD/$f" "/lab/$f")
done
for f in headless_pointer.py private_record.py; do
    mounts+=(--ro-bind "$src/tests/$f" "/lab/$f")
done
for f in tandem-os assets qml; do
    mounts+=(--ro-bind "$desktop/$f" "/desktop/$f")
done
if [[ -n ${TANDEM_QT_RUNTIME:-} ]]; then mounts+=(--ro-bind "$TANDEM_QT_RUNTIME" /qt); fi
if [[ -n ${SWAY_LAB_PREFIX:-} ]]; then mounts+=(--ro-bind "$SWAY_LAB_PREFIX" /sway); fi
if [[ ${TANDEM_FRAME_RECORD:-0} == 1 ]]; then
    mounts+=(--setenv RECORD 1)
    # Debian's FFmpeg may depend on these two BLAS alternatives. Expose
    # only the selected runtime libraries, not the host alternatives tree.
    for lib in libblas liblapack; do
        alt="/etc/alternatives/$lib.so.3-x86_64-linux-gnu"
        if [[ -L $alt && $(realpath "$alt") == /usr/lib/* ]]; then
            mounts+=(--ro-bind "$(realpath "$alt")" "$alt")
        fi
    done
fi
mkdir "$work/shots"
printf 'lab:x:%s:%s:Lab:/tmp/td-win.frame/home:/bin/false\n' "$(id -u)" "$(id -g)" >"$work/passwd"
printf 'lab:x:%s:\n' "$(id -g)" >"$work/group"
cat >"$work/sway.conf" <<'CONF'
xwayland disable
focus_follows_mouse no
default_border none
output HEADLESS-1 mode 1440x810 scale 1
for_window [app_id="^org\.tandem\.LabOwn$"] floating enable, border none
CONF
timeout 125 /usr/bin/bwrap --unshare-all --unshare-user --disable-userns --new-session \
    --die-with-parent --cap-drop ALL --clearenv --setenv PATH /usr/bin:/bin \
    --setenv LANG C.UTF-8 --ro-bind /usr /usr --symlink usr/bin /bin \
    --symlink usr/lib /lib --symlink usr/lib64 /lib64 --proc /proc --dev /dev \
    --ro-bind /etc/ld.so.cache /etc/ld.so.cache --ro-bind /etc/fonts /etc/fonts \
    --ro-bind "$work/passwd" /etc/passwd --ro-bind "$work/group" /etc/group \
    --size 402653184 --tmpfs /tmp --ro-bind "$work/client" /lab/client \
    --ro-bind "$work/client-focus" /lab/client-focus --ro-bind "$work/sway.conf" /lab/sway.conf \
    --ro-bind "$work/target/debug/tandem-sway-frame" /lab/adapter \
    --bind "$work/shots" /shots "${mounts[@]}" --remount-ro / --chdir /lab \
    -- /usr/bin/python3 -IB /lab/frame.py
if [[ -n ${TANDEM_OUTPUT_DIR:-} ]]; then
    mkdir "$TANDEM_OUTPUT_DIR"
    cp "$work/shots/"* "$TANDEM_OUTPUT_DIR/"
fi
