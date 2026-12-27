#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release --locked
dest=../../apps/desktop/tandem-tasks
install -m755 "${CARGO_TARGET_DIR:-target}/release/tandem-tasks" "$dest.new"
mv "$dest.new" "$dest"
