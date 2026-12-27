#!/bin/bash
# Offline checks use isolated storage and real local sockets, without a login manager.
set -euo pipefail
cd "$(dirname "$0")/.."
test -x apps/desktop/tandem-os || { echo 'Run ./build.sh first' >&2; exit 1; }
unset TANDEM_INDEX_MODE TANDEM_WISH_URL TANDEM_MODEL_API_KEY TANDEM_MODEL_URL TANDEM_MODEL_NAME
unset TANDEM_SEMANTIC_DIR TANDEM_SEMANTIC_WORKER ARGENT_MODEL_API_KEY
export PYTHONDONTWRITEBYTECODE=1 CGO_ENABLED=0
tests/check-units.sh
python3 -IB scripts/test-search-update.py

python3 -IB platform/diagnostics/test.py
python3 -IB platform/diagnostics/test-audit.py
(cd services/wish-gateway && go vet -buildvcs=false ./... && go test -count=1 -buildvcs=false ./...)
python3 services/wish-gateway/check-activation.py apps/desktop/tandem-wish-gateway
python3 services/indexd/service_test.py
python3 -B services/indexd/identity_test.py
python3 -B services/indexd/extraction_test.py
python3 -B services/indexd/grant_test.py
python3 -B services/indexd/queue_test.py
python3 -B workers/semantic/test_visual.py >/dev/null
python3 -B workers/semantic/test_reference.py >/dev/null
apps/desktop/tests/ops.sh
apps/desktop/tests/inference-lease.sh
# Request policy and timing tests need neither an SDK nor a model download.
python3 -IB apps/desktop/tests/local-startup.py
python3 -IB apps/desktop/tests/local-deadline.py
python3 -IB apps/desktop/tests/host-options.py
python3 -IB apps/desktop/tests/local-requests.py --policy-only
python3 -IB apps/desktop/tests/local-holdout.py --policy-only >/dev/null
python3 -IB apps/desktop/tests/test-render-budget.py
apps/desktop/tests/system.sh
apps/desktop/tests/weather.sh
apps/desktop/tests/index.sh
python3 platform/boot/check.py
python3 experiments/aci/probe.py --app apps/desktop >/dev/null
echo 'PASS ACI prototype replay'
