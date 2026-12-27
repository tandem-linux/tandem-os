#!/bin/bash
set -euo pipefail
umask 077
cd "$(dirname "$0")"
if [[ $# -gt 1 || ($# -eq 1 && $1 != --sequence) ]]; then
    echo 'Usage: headless.sh [--sequence]' >&2
    exit 2
fi
root=$(mktemp -d /tmp/tandem-diag.XXXXXXXX)
cleanup() {
    if [[ -n ${compositor:-} ]]; then
        kill "$compositor" 2>/dev/null || :
        wait "$compositor" || :
    fi
    rm -rf -- "$root"
}
trap cleanup EXIT
mkdir -m700 "$root"/{home,run,config,cache,data}
export HOME=$root/home XDG_RUNTIME_DIR=$root/run XDG_CONFIG_HOME=$root/config
export XDG_CACHE_HOME=$root/cache XDG_DATA_HOME=$root/data
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET SWAYSOCK I3SOCK DBUS_SESSION_BUS_ADDRESS DBUS_SYSTEM_BUS_ADDRESS
export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_HEADLESS_OUTPUTS=2 WLR_LIBINPUT_NO_DEVICES=1
cat >"$root/sway.conf" <<'CONF'
xwayland disable
output HEADLESS-1 mode 1280x800 position 0 0 scale 1
output HEADLESS-2 mode 1600x1000 position 1280 0 scale 2
CONF
sway -c "$root/sway.conf" >"$root/log" 2>&1 &
compositor=$!
for i in {1..80}; do
    for socket in "$XDG_RUNTIME_DIR"/wayland-*; do
        if [[ -S $socket ]]; then export WAYLAND_DISPLAY=${socket##*/}; break 2; fi
    done
    sleep .05
done
test -n "${WAYLAND_DISPLAY:-}" || { echo 'Private compositor unavailable.' >&2; exit 1; }
if [[ ${1:-} == --sequence ]]; then
    /usr/bin/python3 -IB verify-outputs.py "$root" "$compositor"
    exit
fi
./preflight.py --headless --samples 3 --interval .25 >"$root/report"
/usr/bin/python3 -IB - "$root/report" <<'PY'
import json, sys
with open(sys.argv[1]) as f:
    data = json.load(f)
assert data["run_kind"] == "isolated_headless" and not data["hardware_verified"]
assert data["session"] is data["hardware"] is None
assert len(data["system_wide_samples"]) == 3
assert all(s["max_reported_gpu_busy_percent"] is None for s in data["system_wide_samples"])
assert data["wayland"]["protocols_advertised"]["xdg_shell"]
assert {(o["current_mode"]["width_px"], o["current_mode"]["height_px"], o["integer_scale"])
        for o in data["wayland"]["outputs"]} == {(1280, 800, 1), (1600, 1000, 2)}
print(json.dumps(data, indent=2))
PY
