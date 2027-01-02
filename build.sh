#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
if [[ -d "$HOME/.local/dev-sysroot/usr/lib/x86_64-linux-gnu/pkgconfig" ]]; then
    export PKG_CONFIG_PATH="$HOME/.local/dev-sysroot/usr/lib/x86_64-linux-gnu/pkgconfig:${PKG_CONFIG_PATH:-}"
    export LIBRARY_PATH="$HOME/.local/dev-sysroot/usr/lib/x86_64-linux-gnu:${LIBRARY_PATH:-}"
fi
case ${1:-all} in
    all)
        (cd apps/shell && cargo build --release -p tandem-shell -p tandem-installd)
        (cd services/wish-gateway && CGO_ENABLED=0 go build -buildvcs=false -trimpath -o tandem-wish-gateway .)
        ;;
    --shell)
        (cd apps/shell && cargo build --release -p tandem-shell -p tandem-installd)
        ;;
    --installer)
        (cd apps/shell && cargo build --release -p tandem-installer -p tandem-installd)
        ;;
    --gateway)
        (cd services/wish-gateway && CGO_ENABLED=0 go build -buildvcs=false -trimpath -o tandem-wish-gateway .)
        ;;
    --aci)
        exec services/aci/build.sh
        ;;
    --windows)
        exec services/window-actions/build.sh
        ;;
    --tasks)
        exec services/task-actions/build.sh
        ;;
    --agent)
        services/aci/build.sh
        services/window-actions/build.sh
        services/task-actions/build.sh
        ;;
    --deb)
        shift
        exec bash apps/shell/packaging/build-tandem-next-deb.sh "${@:-apps/shell/dist}"
        ;;
    *)
        echo 'usage: ./build.sh [all|--shell|--installer|--gateway|--aci|--windows|--tasks|--agent|--deb [ARGS...]]' >&2
        exit 2
        ;;
esac
