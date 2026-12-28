#!/bin/bash
# Package native applications for distribution-provided Qt 6. Runs as a normal user.
set -euo pipefail
if [[ -v SOURCE_DATE_EPOCH ]];then
    [[ $SOURCE_DATE_EPOCH =~ ^(0|[1-9][0-9]{0,9})$ ]] && (( SOURCE_DATE_EPOCH <= 9999999999 )) ||
        { echo 'Invalid SOURCE_DATE_EPOCH' >&2; exit 2; }
    export LC_ALL=C TZ=UTC
fi
mode=${2-${TANDEM_QT_RUNTIME:-}}
(( $# >= 1 && $# <= 3 )) && [[ -z $mode || $mode == --system-qt ]] ||
    { echo 'usage: ./scripts/package.sh OUTPUT_DIR [--system-qt [AGENT_LICENSE_DIR]] (no bundled Qt)' >&2; exit 2; }
mkdir -p -- "$1"
out=$(realpath "$1")
notices=
if [[ $# == 3 ]]; then
    notices=$(realpath "$3")
    [[ -d "$notices" && "$out/" != "$notices/"* ]] || exit 2
fi
cd "$(dirname "$0")/.."
app=$PWD/apps/desktop
name=tandem-os-4.1-preview22-linux-x86_64
version=4.1.0~preview22-1
if [[ -n ${notices:-} ]]; then
    name=tandem-os-4.1-preview22-agent-linux-x86_64
    version=4.1.0~preview22-1+agent1
fi
deb=tandem-os_${version}_amd64.deb
for dest in "$out/$name.tar.gz" "$out/$deb";do
    [[ ! -e $dest && ! -L $dest ]] || { echo "Output exists: $dest" >&2; exit 1; }
done
tmp=$(mktemp -d "$out/.tandem-release.XXXXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
dir=$tmp/$name
mkdir -p "$dir/tools" "$dir/session"
install -m644 LICENSE "$dir/"
cp -a "$app"/{assets,qml,*.md,run.sh,run-indexd.sh,tandem-os,tandem-indexd,tandem-wish-gateway} "$dir/"
cp -a "$app/tools/activity" "$dir/tools/"
if [[ -n ${notices:-} ]]; then
    install -m644 services/aci/LICENSE "$dir/LICENSE-ACI"
    for program in tandem-windows tandem-tasks aci-cli aci-mcp aci-manager tools/tandem-agent tools/window-demo tools/local-assistant; do
        test -x "$app/$program"
        install -m755 "$app/$program" "$dir/$program"
    done
    install -m644 "$app"/tools/{tandem_host.py,local_plan.py,intent.mjs,local_wish.py,studio.mjs,inbox_host.py,calendar_file.py,private_aci.py,checklist_apps.py,checklist_sandbox.py,checklist_runtime.py,rename_host.py,rename_store.py} "$dir/tools/"
    install -d "$dir/sdk/python"
    install -m644 services/aci/sdk/python/{tandem_aci.py,_workflow_plan.py,workflow.py,inbox.py,INBOX.md,markdown_tasks.py,MARKDOWN_TASKS.md,reviewable_inbox.py,REVIEWABLE_INBOX.md} "$dir/sdk/python/"
    install -m644 workers/semantic/bge_zh.py "$dir/tools/"
    mkdir "$dir/tools/wish-model"
    install -m644 workers/wish-model/{LICENSE-tandem,prepare.py,preview.py,replay.py,frames.mjs,planner.mjs,compute.mjs,server.mjs,package.json,package-lock.json,README.md,WEIGHTS.md} "$dir/tools/wish-model/"
    cp -a "$notices" "$dir/third-party"
    cp docs/{AGENT,AGENT-ACCEPTANCE,GLASS,ROADMAP,TASKS,CHECKLIST-APPS,NOTE-LISTS,CALENDAR-FILES,DISPLAY-WINDOWS}.md "$dir/"
fi
if [[ -x $app/tools/semantic-worker ]]; then cp -a "$app/tools/semantic-worker" "$dir/tools/"; fi
cp -a platform/session/{start.sh,desktop.sh,lock.sh,password.sh,sway.conf,sddm,tandem.desktop} "$dir/session/"
cp -a platform/{boot,systemd} "$dir/"
cp docs/{SERVICES,MODULES,ACCEPTANCE,GITHUB}.md "$dir/"
cp services/wish-gateway/LICENSE-Go "$dir/"
"$app/tools/qt-runtime.sh" --desktop "$dir"
find "$dir" -type d -exec chmod 755 {} +
find "$dir" -type f -perm /111 -exec chmod 755 {} +
find "$dir" -type f ! -perm /111 -exec chmod 644 {} +
platform/session/stage.sh "$dir" "$tmp/$deb" "$version"
if [[ -v SOURCE_DATE_EPOCH ]];then
    tar --format=gnu --sort=name --numeric-owner --owner=0 --group=0 \
        --mtime="@$SOURCE_DATE_EPOCH" -cf - -C "$tmp" "$name" | gzip -n -6 >"$tmp/$name.tar.gz"
else
    tar --owner=0 --group=0 -czf "$tmp/$name.tar.gz" -C "$tmp" "$name"
fi
ln -T "$tmp/$deb" "$out/$deb"
ln -T "$tmp/$name.tar.gz" "$out/$name.tar.gz"
echo "Packages ready in $out"
