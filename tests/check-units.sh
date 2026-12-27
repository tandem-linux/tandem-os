#!/bin/bash
# Verify the actual units against matching staged executables without a running user manager.
set -euo pipefail
cd "$(dirname "$0")/.."
app=$(realpath "${1:-apps/desktop}")
sandbox=$(mktemp -d)
trap 'rm -rf -- "$sandbox"' EXIT
export HOME="$sandbox" XDG_RUNTIME_DIR="$sandbox"
export SYSTEMD_UNIT_PATH="$sandbox:"
for src in platform/systemd/tandem-*; do
    dest=$sandbox/$(basename "$src")
    # A symlink keeps ExecStart portable even in checkouts containing spaces.
    sed "s|^ExecStart=/opt/tandem/|ExecStart=$sandbox/bin/|" "$src" >"$dest"
done
ln -s "$app" "$sandbox/bin"
for file in run-indexd.sh tandem-indexd tandem-wish-gateway;do test -x "$app/$file";done
systemd-analyze --user --man=no --generators=no verify "$sandbox"/tandem-*
echo 'PASS user service/socket unit verification'
