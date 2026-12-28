#!/bin/bash
# Build the optional VM payload without changing the desktop checkout.
set -euo pipefail
if [[ $# != 1 || $(id -u) == 0 ]]; then
    echo "Usage (as a regular Linux user): bash stage-agent.sh NEW_DIRECTORY" >&2
    exit 2
fi
here=$(cd -- "$(dirname "$0")" && pwd)
src=$(realpath -e "${TANDEM_SOURCE:-$here/../tandem-os}")
out=$(realpath -m -s -- "$1")
[[ ! -e $out && ! -L $out ]] || { echo "Choose a new directory" >&2; exit 2; }
mkdir -p -- "$(dirname "$out")"
scratch=$(mktemp -d "$(dirname "$out")/.agent.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
app="$scratch/opt"
install -d -m755 "$app/sdk/python"
install -Dm644 "$src/services/aci/LICENSE" "$app/licenses/aci/LICENSE"
install -Dm644 "$src/services/wish-gateway/LICENSE-Go" "$app/licenses/LICENSE-Go"
export CARGO_TARGET_DIR="$(realpath -m "${CARGO_TARGET_DIR:-$HOME/.cache/tandem-vm/target}")"
cargo build --locked --release --manifest-path "$src/services/aci/Cargo.toml" \
    -p aci-manager -p aci-mcp -p aci-cli -p cli-normalizer
for provider in window-actions task-actions; do
    cargo build --release --locked --manifest-path "$src/services/$provider/Cargo.toml"
done
install -m755 "$CARGO_TARGET_DIR"/release/{aci-manager,aci-mcp,aci-cli,cli-normalizer,tandem-windows,tandem-tasks} "$app/"
(cd "$src/services/wish-gateway"; CGO_ENABLED=0 go build -buildvcs=false -trimpath -o "$app/tandem-wish-gateway" .)
install -m644 "$src/services/aci"/sdk/python/{README.md,tandem_aci.py,groups.py,check.py,_workflow_plan.py,workflow.py,workflow_example.py,check_workflow.py,inbox.py,check_inbox.py,INBOX.md,markdown_tasks.py,test_markdown_tasks.py,MARKDOWN_TASKS.md} "$app/sdk/python/"
python3 -B "$app/sdk/python/check.py" "$app"
python3 -B "$app/sdk/python/check_workflow.py" "$app"
python3 -B "$app/sdk/python/check_inbox.py" "$app"
python3 -IB "$app/sdk/python/test_markdown_tasks.py"
install -m644 "$src/services/aci"/sdk/python/{reviewable_inbox.py,test_reviewable_inbox.py,REVIEWABLE_INBOX.md} "$app/sdk/python/"
python3 -IB "$app/sdk/python/test_reviewable_inbox.py" "$app"
python3 -B "$src/services/task-actions/test.py" "$app"
mv -T -- "$app" "$out"
printf 'TANDEM_EXTRAS=%q\n' "$out"
