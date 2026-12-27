#!/usr/bin/env bash
# Exercise the same SDK calls on private buses and on standalone UDS managers.
set -euo pipefail
cd "$(dirname "$0")/.."
bin="${ACI_BIN_DIR:-${CARGO_TARGET_DIR:-target}/release}"
manager="$bin/aci-manager"
mcp="$bin/aci-mcp"
example="$bin/examples/check_dispatch"
for executable in "$manager" "$mcp" "$bin/aci-cli" "$example"; do
    if [[ ! -x "$executable" ]]; then
        echo "Missing executable $executable" >&2
        exit 1
    fi
done
export ACI_MCP_BIN="$mcp"
umask 077
root=$(mktemp -d /tmp/aci-dispatch.XXXXXXXX)
trap 'rm -rf -- "$root"' EXIT
export HOME="$root/home" XDG_CONFIG_HOME="$root/config" XDG_DATA_HOME="$root/data"
export XDG_RUNTIME_DIR="$root/runtime" XDG_CACHE_HOME="$root/cache" XDG_STATE_HOME="$root/state"
mkdir -m 700 "$HOME" "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_RUNTIME_DIR" "$XDG_CACHE_HOME"
unset ACI_TOKEN ACI_TRANSPORT DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS DBUS_STARTER_ADDRESS DBUS_STARTER_BUS_TYPE

run_isolated_dispatch() {
    dbus-run-session -- bash -eu -c '
        "$1" &
        pid=$!
        cleanup_dispatch_manager() {
            kill "$pid" 2>/dev/null || true
            wait "$pid" || true
        }
        trap cleanup_dispatch_manager EXIT
        timeout 40s "$2" "$3"
    ' dispatch "$manager" "$example" "$1"
}

run_uds_dispatch() (
    export XDG_RUNTIME_DIR="$root/uds-$1" ACI_TRANSPORT=uds
    mkdir -m 700 "$XDG_RUNTIME_DIR"
    "$manager" --uds-only &
    pid=$!
    trap 'kill "$pid" 2>/dev/null || true; wait "$pid" || true' EXIT
    # UDS has no bus activation. Wait until a client can use this new socket.
    deadline=$((SECONDS + 8))
    while (( SECONDS < deadline )); do
        kill -0 "$pid"
        if [[ -S "$XDG_RUNTIME_DIR/aci/manager.sock" ]] &&
            timeout 2s "$bin/aci-cli" list >/dev/null 2>&1; then
            timeout 40s "$example" "$1"
            exit
        fi
        sleep .05
    done
    echo "UDS manager did not become ready" >&2
    exit 1
)

run_isolated_dispatch --blocked
run_uds_dispatch --blocked
mkdir -p -m 700 "$XDG_CONFIG_HOME/aci"
(set -C; "$example" --fixture > "$XDG_CONFIG_HOME/aci/config.toml")
run_isolated_dispatch --allowed
run_uds_dispatch --allowed
