#!/bin/bash
# A lab-only, nested Wayland test. Never inherit a real display, IPC endpoint
# or account data into either compositor. Native dependencies must be trusted.
set -euo pipefail
cd "$(dirname "$0")"
umask 077
lock=0
case "${1:-}" in
    --outer) outer=1;;
    --lock) outer=0;lock=1;;
    --expiry) outer=0;lock=2;;
    --glass) outer=0;lock=3;;
    --motion) outer=0;lock=4;;
    "") outer=0;;
    *) echo 'usage: ./check-niri.sh [--outer|--lock|--expiry|--glass|--motion]' >&2; exit 2;;
esac
[[ $(id -u) -ne 0 ]] || exit 2
work=$(mktemp -d "${TMPDIR:-/tmp}/td-lab.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
bash build.sh "$work/client"
mounts=()
if (( !outer )); then
    niri=${NIRI_LAB_BINARY:-$(command -v niri || true)}
    [[ -f "$niri" && -x "$niri" ]] || { echo 'niri 26.04 required' >&2; exit 1; }
    mounts+=(--ro-bind "$niri" /lab/niri)
fi
if (( lock >= 3 )); then
    mkdir "$work/shots"
    mounts+=(--bind "$work/shots" /shots --ro-bind "$PWD/Glass.qml" /lab/Glass.qml
        --ro-bind "$PWD/MoveFromBar.js" /lab/MoveFromBar.js
        --ro-bind "$PWD/../../apps/desktop/assets/symbols" /lab/symbols)
    if (( lock == 4 )); then
        mounts+=(--ro-bind "$PWD/niri-motion.py" /lab/motion.py)
    fi
    for theme in light dark; do
        mounts+=(--ro-bind "$PWD/../../apps/desktop/assets/wallpaper-$theme.jpg" "/lab/$theme.jpg")
    done
elif (( !outer )); then
    CARGO_TARGET_DIR="$work/target" cargo test --offline --manifest-path niri-focus/Cargo.toml \
        --locked --test real --no-run --message-format=json >"$work/build.jsonl"
    probe=$(python3 -IB -c 'import json,sys
artifacts=[m["executable"] for m in map(json.loads,sys.stdin)
    if m.get("executable") and m.get("target",{}).get("name")=="real"]
assert len(artifacts)==1
print(artifacts[0])' <"$work/build.jsonl")
    mounts+=(--ro-bind "$probe" /lab/observer)
fi
# Optional paths for lab machines using an unpacked runtime. Bind only the
# specific dependency trees, never the containing work directory.
if [[ -n ${TANDEM_QT_RUNTIME:-} ]];then
    mounts+=(--ro-bind "$TANDEM_QT_RUNTIME" /qt)
fi
if [[ -n ${SWAY_LAB_PREFIX:-} ]];then
    mounts+=(--ro-bind "$SWAY_LAB_PREFIX" /sway)
fi
if [[ -n ${NIRI_LAB_LIBS:-} ]];then
    mounts+=(--ro-bind "$NIRI_LAB_LIBS" /niri-libs)
fi
printf 'lab:x:%s:%s:Lab:/tmp/home:/bin/false\n' "$(id -u)" "$(id -g)" >"$work/passwd"
printf 'lab:x:%s:\n' "$(id -g)" >"$work/group"
# In this disposable namespace there are no accounts or real PAM rules.
# Keep the locker alive with a deny-only policy. There is no unlock test.
printf 'auth required pam_deny.so\naccount required pam_deny.so\n' >"$work/deny"
limit=80
if (( lock == 4 )); then limit=150; fi
timeout "$limit" /usr/bin/bwrap --unshare-all --unshare-user --disable-userns --new-session \
    --die-with-parent --cap-drop ALL --clearenv --setenv PATH /usr/bin:/bin \
    --setenv LANG C.UTF-8 --ro-bind /usr /usr --symlink usr/bin /bin \
    --symlink usr/lib /lib --symlink usr/lib64 /lib64 --proc /proc --dev /dev \
    --ro-bind /etc/ld.so.cache /etc/ld.so.cache --ro-bind /etc/fonts /etc/fonts \
    --ro-bind "$work/passwd" /etc/passwd --ro-bind "$work/group" /etc/group \
    --ro-bind "$work/deny" /etc/pam.d/swaylock --ro-bind "$work/deny" /etc/pam.d/other \
    --size 402653184 --tmpfs /tmp --ro-bind "$work/client" /lab/client \
    --ro-bind "$PWD/niri-lab.py" /lab/check.py \
    --ro-bind "$PWD/Native.qml" /project/platform/wayland-lab/Native.qml \
    --ro-bind "$PWD/MoveFromBar.js" /project/platform/wayland-lab/MoveFromBar.js \
    --ro-bind "$PWD/../../apps/desktop/qml" /project/apps/desktop/qml \
    "${mounts[@]}" --remount-ro / --chdir /lab -- /usr/bin/python3 -IB /lab/check.py "$outer" "$lock"
if (( lock == 3 )); then
    out=${NIRI_GLASS_DIR:-"$PWD/niri-glass-output"}
    mkdir -p "$out"
    cp "$work/shots/"{light,dark}-{on,off}.jpg "$work/shots/results.json" "$out/"
    echo "PASS glass renders in $out"
elif (( lock == 4 )); then
    out=${NIRI_GLASS_DIR:-"$PWD/niri-motion-output"}
    mkdir -p "$out"
    cp "$work/shots/"{light,dark}-{start,moved,resized}.jpg "$work/shots/"{motion.mp4,metrics.json} "$out/"
    # Keep evidence even if a visual assertion fails.
    python3 -IB -c 'import json,sys
report=json.load(open(sys.argv[1]))
sys.exit(0 if report["passed"] is True else 1)' "$out/metrics.json"
    echo "PASS dynamic glass in $out"
fi
