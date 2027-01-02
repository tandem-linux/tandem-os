#!/bin/bash
# Offline checks for the Rust-led TandemOS workspace and companion services.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
unset TANDEM_WISH_URL TANDEM_MODEL_API_KEY TANDEM_MODEL_URL TANDEM_MODEL_NAME ARGENT_MODEL_API_KEY
export PYTHONDONTWRITEBYTECODE=1 CGO_ENABLED=0

if [[ -d apps/shell ]]; then
    (cd apps/shell && cargo test --workspace)
fi

python3 -B scripts/check-release.py --embedded-only
(cd services/window-actions && cargo test --locked)
(cd services/task-actions && cargo test --locked)
./services/file-actions/test.sh
python3 -IB services/file-actions/test_store.py

(cd services/wish-gateway && go vet -buildvcs=false ./... && go test -count=1 -buildvcs=false ./...)
if [[ -x services/wish-gateway/tandem-wish-gateway ]]; then
    tests/check-units.sh services/wish-gateway
    python3 services/wish-gateway/check-activation.py services/wish-gateway/tandem-wish-gateway
fi

node --test workers/wish-model/frames.test.mjs workers/wish-model/compute.test.mjs
python3 -IB platform/diagnostics/test.py
python3 -IB platform/diagnostics/test-audit.py
python3 platform/boot/check.py
echo 'PASS offline checks'
