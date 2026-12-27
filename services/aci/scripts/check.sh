#!/bin/bash
# Test only in private temporary profiles, never a login manager or a network session.
set -euo pipefail
if (( $# > 1 )); then echo 'usage: scripts/check.sh [DESKTOP_DIRECTORY]' >&2; exit 2; fi
if [[ $# == 1 ]]; then desktop=$(realpath -e "$1"); test -x "$desktop/run.sh"; fi
cd "$(dirname "$0")/.."
umask 077
unset ACI_TRANSPORT ACI_TOKEN ACI_BIN_DIR DBUS_SESSION_BUS_ADDRESS DBUS_STARTER_ADDRESS DBUS_STARTER_BUS_TYPE
export PYTHONDONTWRITEBYTECODE=1
export ACI_BIN_DIR="$(realpath "${CARGO_TARGET_DIR:-target}/release")"
python3 scripts/check_aci_errors.py
python3 scripts/check_aci_uds.py
python3 -B sdk/python/check.py "$ACI_BIN_DIR"
python3 -B sdk/python/check_workflow.py "$ACI_BIN_DIR"
python3 -B sdk/python/check_inbox.py "$ACI_BIN_DIR"
python3 -IB sdk/python/test_markdown_tasks.py
python3 -IB sdk/python/test_reviewable_inbox.py "$ACI_BIN_DIR"
bash scripts/check_dispatch.sh
python3 providers/tandem-catalog/smoke.py "$ACI_BIN_DIR"
if [[ $# == 1 ]]; then python3 scripts/check_qt.py "$desktop"; fi
