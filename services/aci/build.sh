#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
python3 scripts/verify_source.py
cargo build --workspace --release --locked --bins --examples
