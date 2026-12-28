#!/bin/bash
# Self-contained Debian image. Each edition keeps its own current image,
# resume pointer and sockets, independently of the build in progress.
set -euo pipefail
cd -- "$(dirname "$0")"
[[ $EUID == 0 ]] || { echo 'Use root in Ubuntu WSL.' >&2; exit 2; }
mountpoint -q /mnt/h
case ${1:-inbox} in
    inbox)
        export TANDEM_BUILD_DIR=/var/tmp/tandem-lab-build
        export TANDEM_VM_DIR=/mnt/h/tandem-linux/vm-inbox
        ;;
    rename|preview|login)
        export TANDEM_BUILD_DIR="/var/tmp/tandem-$1-build"
        export TANDEM_VM_DIR="/mnt/h/tandem-linux/vm-$1"
        ;;
    *) echo 'Usage: bash build-inbox.sh [inbox|rename|preview|login]' >&2; exit 2 ;;
esac
export TANDEM_VM_LOGIN=auto
if [[ ${1:-inbox} == login ]]; then export TANDEM_VM_LOGIN=sddm; fi
export TANDEM_PINYIN=1 TANDEM_GL_TOOLS=1 TANDEM_INPUT_CHECKS=1
: "${TANDEM_EXTRAS:?Run stage-agent.sh first}"
case ${TANDEM_LOGIN_NO_MODELS:-0} in
    0) : "${TANDEM_AI_DIR:?Set the Debian offline model bundle directory}" ;;
    1)
        [[ ${1:-inbox} == login && -z ${TANDEM_AI_DIR:-}${TANDEM_BGE_ARCHIVE:-}${TANDEM_CLIP_DIR:-} ]] ||
            { echo 'Use TANDEM_LOGIN_NO_MODELS=1 only with login and no model paths.' >&2; exit 2; }
        echo 'Building the login desktop with ACI and without Qwen3, BGE or CLIP.' >&2
        ;;
    *) echo 'TANDEM_LOGIN_NO_MODELS must be 0 or 1.' >&2; exit 2 ;;
esac
app=$TANDEM_BUILD_DIR/root/build/tandem-os/apps/desktop
[[ -f $app/InboxSession.h && -x $app/tandem-os ]] ||
    { echo "First build the native desktop with bash tests/lab-native.sh ${1:-inbox}." >&2; exit 2; }
[[ ! -L $TANDEM_BUILD_DIR && ! -L $TANDEM_BUILD_DIR/root && ! -L $TANDEM_VM_DIR ]] || exit 2
exec 8>"$TANDEM_BUILD_DIR/.native.lock"
flock -n 8 || { echo 'The native build is still in use.' >&2; exit 1; }
src=${TANDEM_SOURCE:-$PWD/../tandem-os}
for item in inbox.py check_inbox.py INBOX.md markdown_tasks.py test_markdown_tasks.py MARKDOWN_TASKS.md \
            reviewable_inbox.py test_reviewable_inbox.py REVIEWABLE_INBOX.md tandem_aci.py _workflow_plan.py workflow.py; do
    cmp "$src/services/aci/sdk/python/$item" "$TANDEM_EXTRAS/sdk/python/$item" ||
        { echo 'Rebuild the SDK payload with stage-agent.sh.' >&2; exit 2; }
done
bash build.sh refresh
test -s "$app/qml/InboxSheet.qml"
test -s "$app/tools/inbox_host.py"
grep -q 'discoverApps(' "$app/InboxSession.h"
grep -q '"binding",pin' "$app/InboxSession.h"
test -s "$app/qml/ChecklistTarget.js"
grep -q 'needsApps' "$app/qml/TaskGoal.js"
grep -q 'inbox-switch' "$app/qml/InboxSheet.qml"
for file in CalendarFileSession.h qml/CalendarFileReview.qml RenameSession.h qml/RenameSheet.qml tools/{calendar_file,private_aci,checklist_apps,checklist_sandbox,checklist_runtime,rename_host,rename_store}.py; do
    test -s "$app/$file"
done
if [[ ${1:-inbox} == preview || ${1:-inbox} == login ]]; then
    export TANDEM_VM_INDEX_MODE=${TANDEM_VM_INDEX_MODE:-service}
    export TANDEM_DESKTOP_SERVICES=${TANDEM_DESKTOP_SERVICES:-1}
    if [[ $TANDEM_DESKTOP_SERVICES == 1 || ${TANDEM_VM_LOGIN:-} == sddm || -n ${TANDEM_BGE_ARCHIVE:-}${TANDEM_CLIP_DIR:-} ]]; then bash build.sh extras; fi
    if [[ -z ${TANDEM_LOCK_DIR:-} && -d $TANDEM_BUILD_DIR/locker ]]; then
        export TANDEM_LOCK_DIR="$TANDEM_BUILD_DIR/locker"
    fi
    if [[ -z ${TANDEM_LOCK_DIR:-} ]]; then
        echo 'Using the stock swaylock UI. Set TANDEM_LOCK_DIR to include the tandem theme.' >&2
    fi
    grep -q 'previewMove(' "$app/RenameSession.h"
    grep -q 'preview_move' "$app/tools/rename_host.py"
    grep -q 'def preview_move(' "$app/tools/rename_store.py"
fi
bash build.sh image
