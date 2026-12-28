#!/bin/bash
# Package the explicit Wayland MCP entry point, desktop and private manager.
set -euo pipefail
if [[ $# != 3 || $2 != --system-qt ]]; then
    echo 'usage: ./scripts/package-agent.sh OUTPUT_DIR --system-qt RUST_LICENSE_DIR' >&2
    exit 2
fi
mkdir -p -- "$1"
out=$(realpath "$1")
notices=$(realpath "$3")
cd "$(dirname "$0")/.."
app=$PWD/apps/desktop
name=tandem-agent-wayland
archive=$name-amd64.tar.gz
[[ ! -e $out/$archive && ! -L $out/$archive ]] || { echo "Output exists: $out/$archive" >&2; exit 1; }
[[ "$out/" != "$notices/"* && -d "$notices" ]] || exit 1
tmp=$(mktemp -d "$out/.agent-release.XXXXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
dir=$tmp/$name
mkdir -p "$dir/tools"
install -m644 LICENSE "$dir/"
install -m644 services/aci/LICENSE "$dir/LICENSE-ACI"
cp -a "$notices" "$dir/third-party"
cp -a "$app"/{assets,qml,run.sh,tandem-os,tandem-windows,tandem-tasks,aci-manager,aci-cli,aci-mcp,THIRD_PARTY.md} "$dir/"
cp -a "$app"/tools/{tandem-agent,window-demo,local-assistant,tandem_host.py,local_plan.py,intent.mjs,local_wish.py,studio.mjs,inbox_host.py,calendar_file.py,private_aci.py,checklist_apps.py,checklist_sandbox.py,checklist_runtime.py,rename_host.py,rename_store.py} "$dir/tools/"
mkdir -p "$dir/sdk/python"
install -m644 services/aci/sdk/python/{tandem_aci.py,_workflow_plan.py,workflow.py,inbox.py,INBOX.md,markdown_tasks.py,MARKDOWN_TASKS.md,reviewable_inbox.py,REVIEWABLE_INBOX.md} "$dir/sdk/python/"
mkdir "$dir/tools/wish-model"
install -m644 workers/wish-model/{LICENSE-tandem,frames.mjs,planner.mjs,compute.mjs} "$dir/tools/wish-model/"
cp docs/{AGENT,TASKS,CHECKLIST-APPS,NOTE-LISTS,CALENDAR-FILES,DISPLAY-WINDOWS}.md "$app/MCP-SANDBOX.md" "$dir/"
for exe in run.sh tandem-os tandem-windows tandem-tasks aci-manager aci-cli aci-mcp tools/tandem-agent tools/window-demo;do
    test -x "$dir/$exe"
done
"$app/tools/qt-runtime.sh" --agent "$dir"
find "$dir" -type d -exec chmod 755 {} +
find "$dir" -type f -perm /111 -exec chmod 755 {} +
find "$dir" -type f ! -perm /111 -exec chmod 644 {} +
tar --owner=0 --group=0 -czf "$tmp/$archive" -C "$tmp" "$name"
ln -T "$tmp/$archive" "$out/$archive"
echo "Package ready in $out"
