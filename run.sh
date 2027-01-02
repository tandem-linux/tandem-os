#!/bin/sh
set -eu
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
if [ -d "$HOME/.local/dev-sysroot/usr/lib/x86_64-linux-gnu/pkgconfig" ]; then
    export PKG_CONFIG_PATH="$HOME/.local/dev-sysroot/usr/lib/x86_64-linux-gnu/pkgconfig:${PKG_CONFIG_PATH:-}"
    export LIBRARY_PATH="$HOME/.local/dev-sysroot/usr/lib/x86_64-linux-gnu:${LIBRARY_PATH:-}"
fi
if [ "${1:-}" = "--installer" ]; then
    shift
    if [ -x apps/shell/target/release/tandem-installer ]; then
        exec ./apps/shell/target/release/tandem-installer "$@"
    fi
    exec cargo run --manifest-path apps/shell/Cargo.toml -p tandem-installer -- "$@"
fi
if [ -x apps/shell/target/release/tandem-shell ]; then
    exec ./apps/shell/target/release/tandem-shell "$@"
fi
exec cargo run --manifest-path apps/shell/Cargo.toml -p tandem-shell -- "$@"
