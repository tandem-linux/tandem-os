#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
case ${1:-all} in
    all|--native) apps/desktop/build.sh ;;
    --index-only) apps/desktop/build.sh --service-only;;
    --gateway) ;;
    --aci) exec services/aci/build.sh ;;
    --windows) exec services/window-actions/build.sh ;;
    --agent)
        apps/desktop/build.sh
        services/window-actions/build.sh
        services/task-actions/build.sh
        (cd services/aci; cargo build --release --locked -p aci-manager -p aci-cli -p aci-mcp)
        for name in aci-cli aci-mcp aci-manager;do
            install -m755 "${CARGO_TARGET_DIR:-services/aci/target}/release/$name" "apps/desktop/$name"
        done
        exit 0 ;;
    *) echo 'usage: ./build.sh [--native|--index-only|--gateway|--aci|--windows|--agent]' >&2; exit 2;;
esac
if [[ ${1:-all} == all || ${1:-all} == --gateway ]]; then
    (cd services/wish-gateway && CGO_ENABLED=0 go build -buildvcs=false -trimpath -o ../../apps/desktop/tandem-wish-gateway .)
fi
