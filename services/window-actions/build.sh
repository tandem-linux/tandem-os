#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release --locked
dest=../../apps/desktop/tandem-windows
install -m755 "${CARGO_TARGET_DIR:-target}/release/tandem-windows" "$dest.new"
mv "$dest.new" "$dest"
