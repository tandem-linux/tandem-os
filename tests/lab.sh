#!/bin/bash
# One invocation owns exactly one new overlay and one private set of sockets.
# Never look up a running interactive session, its last overlay or a current link.
set -euo pipefail
cd -- "$(dirname "$0")/.."
case ${1:-help} in
    baseline|assistant|task|inbox|inbox-image|rename-image|move-image|handoff-image|goal-image) mode=$1; shift ;;
    *) echo 'Usage: bash tests/lab.sh {baseline|assistant|task} [qml/ tools/name ...] | inbox | {inbox-image|rename-image|move-image|handoff-image|goal-image} ABSOLUTE_QCOW2 SHA256' >&2; exit 2 ;;
esac
if (( EUID == 0 )); then
    uid=${TANDEM_DEV_UID:-1000}
    [[ $uid =~ ^[1-9][0-9]*$ && -c /dev/kvm ]]
    IFS=: read -r login _ _ gid _ home _ < <(getent passwd "$uid")
    [[ $home == /* && -d $home ]]
    exec setpriv --reuid "$uid" --regid "$gid" --groups "$gid,$(stat -c %g /dev/kvm)" --no-new-privs \
        env HOME="$home" USER="$login" LOGNAME="$login" XDG_RUNTIME_DIR="/run/user/$uid" \
        bash tests/lab.sh "$mode" "$@"
fi
[[ -w /dev/kvm ]] || { echo 'Run from Ubuntu WSL as root to grant KVM for this process.' >&2; exit 2; }
kind=$mode
base=/mnt/h/tandem-linux/vm-dev/debian13-20261227-180509-Boqizu
if [[ $kind == *-image ]]; then
    mode=${kind%-image}
    family=$mode
    if [[ $mode == move || $mode == handoff || $mode == goal ]]; then family=preview; fi
    [[ $# == 2 && $1 =~ ^/mnt/h/tandem-linux/vm-$family/debian13-[a-zA-Z0-9_-]+/tandem\.qcow2$ &&
       $2 =~ ^[0-9a-fA-F]{64}$ ]] || { echo "Expected the explicit vm-$family disk path and its SHA-256." >&2; exit 2; }
    base=$(dirname "$1")
    expected=${2,,}
    shift 2
    unset TANDEM_LAB_NATIVE
elif [[ $mode == inbox ]]; then
    : "${TANDEM_LAB_NATIVE:?Set TANDEM_LAB_NATIVE to the lab-native.sh build result}"
    [[ $# == 0 ]] || exit 2
    set -- qml/ tools/inbox_host.py tools/private_aci.py tools/checklist_apps.py tools/checklist_sandbox.py tools/checklist_runtime.py tools/rename_host.py tools/rename_store.py
else
    unset TANDEM_LAB_NATIVE
fi
mountpoint -q /mnt/h
umask 077
lab=/mnt/h/tandem-linux/vm-tests
mkdir -p "$lab"
[[ $(realpath -e "$lab") == "$lab" && $(realpath -e "$base/tandem.qcow2") == "$base/tandem.qcow2" ]]
out=$(mktemp -d "$lab/$kind-$(date +%Y%m%d-%H%M%S)-XXXXXXXX")
state=$(mktemp -d /tmp/tandem-lab-XXXXXXXX)
export TANDEM_IMAGE="$base/tandem.qcow2" TANDEM_VM_STATE_DIR="$state" TANDEM_VM_GPU=1
export TANDEM_VM_RAM=${TANDEM_LAB_RAM:-2560} TANDEM_BOOT_TIMEOUT=150 TANDEM_TCG=0
export TANDEM_BUILD_DIR="$state" TANDEM_VM_DIR="$out"
exec > >(tee "$out/lab.log") 2>&1
printf 'Lab: %s\nSockets: %s\nBase: %s\n' "$out" "$state" "$TANDEM_IMAGE"
printf '%s\n' "$out" >"$state/path"
ctl() {
    [[ $state == /tmp/tandem-lab-???????? && $TANDEM_VM_STATE_DIR == "$state" ]] || return 2
    [[ $out == "$lab"/"$kind"-* && $(cat "$state/path") == "$out" ]] || return 2
    bash vm.sh "$@"
}
boot() { ctl resume-headless; }
stop() { ctl stop; }
finish() {
    local status=$?
    trap - EXIT
    if [[ -s $state/qemu.pid ]]; then stop || return 1; fi
    if [[ ! -e $state/qemu.pid && ! -S $state/qmp.sock ]]; then
        unlink "$state/path"
        rmdir "$state"
        if [[ -f $out/session.qcow2 ]]; then
            qemu-img check -f qcow2 "$out/session.qcow2"
            (
                cd "$out"
                set -- session.qcow2
                if [[ -f update.deb ]]; then set -- "$@" update.deb; fi
                sha256sum "$@" >SHA256SUMS
            )
        fi
    else
        echo "Lab still running. Check only its private state directory: $state" >&2
        return 1
    fi
    return "$status"
}
trap finish EXIT
trap 'exit 130' INT TERM
if [[ $mode == inbox || $mode == handoff || $mode == goal ]]; then source tests/lab-inbox.sh; fi
if [[ $kind == *-image ]]; then
    python3 -B - "$TANDEM_IMAGE" "$expected" <<'PY' | tee "$out/verified-image.txt"
import hashlib, json, subprocess, sys
from pathlib import Path
disk = Path(sys.argv[1])
if not disk.is_file() or disk.resolve() != disk:
    raise SystemExit("Expected an ordinary image file")
with disk.open("rb") as stream:
    digest = hashlib.file_digest(stream, "sha256").hexdigest()
if digest != sys.argv[2]:
    raise SystemExit("Image SHA-256 mismatch. No VM started.")
info = json.loads(subprocess.check_output(["qemu-img", "info", "--output=json", "-f", "qcow2", disk]))
if "backing-filename" in info or info.get("format") != "qcow2":
    raise SystemExit("Expected a standalone QCOW2 base image")
print(f"{digest}  {disk}")
PY
fi
qemu-img create -q -f qcow2 -F qcow2 -b "$TANDEM_IMAGE" "$out/session.qcow2"
qemu-img info --output=json "$out/session.qcow2" >"$out/overlay.json"
if (( $# )); then
    python3 -B tests/lab-package.py "$base" "$out" "$@"
fi
boot
ctl check
ctl info
if [[ $kind == *-image ]]; then
    ctl exec bash -ec '
        cd /opt/tandem
        for file in tandem-os tools/inbox_host.py qml/InboxController.qml qml/InboxSheet.qml sdk/python/{inbox.py,check_inbox.py,INBOX.md}; do test -s "$file"; done
        if [[ $1 == rename || $1 == move || $1 == handoff || $1 == goal ]]; then
            for file in qml/RenameSheet.qml tools/{private_aci,rename_host,rename_store}.py; do test -s "$file"; done
        fi
        if [[ $1 == handoff || $1 == goal ]]; then
            for file in qml/{LocalAgent.qml,TaskController.qml,TaskCenter.qml,TaskIntent.js,TaskPlan.js,TaskReceipts.js}; do test -s "$file"; done
            grep -q 继续上次任务 qml/LocalAgent.qml
            grep -q 核对本机待办 qml/TaskCenter.qml
        fi
        if [[ $1 == goal ]]; then
            test -s qml/TaskGoal.js && test -s qml/GoalReview.qml || exit 1
            grep -q TaskGoal.js qml/LocalAgent.qml
            sha256sum qml/TaskGoal.js qml/GoalReview.qml
            if grep -q needsApps qml/TaskGoal.js; then
                test -s qml/ChecklistTarget.js
                grep -q needsApps qml/LocalAgent.qml
                grep -q taskChecklistTarget qml/WishStore.qml
                sha256sum qml/ChecklistTarget.js
            fi
            if grep -q inbox-switch qml/InboxSheet.qml; then
                for file in tools/checklist_apps.py sdk/python/{markdown_tasks.py,test_markdown_tasks.py,MARKDOWN_TASKS.md}; do test -s "$file"; done
                python3 -IB sdk/python/test_markdown_tasks.py
            fi
        fi
        report=$(dpkg --verify tandem-desktop-vm)
        [[ -z $report ]] || { echo "$report"; exit 1; }' -- "$mode"
    echo 'PASS original guest payload, no upgrade installed.'
elif [[ -f $out/update.deb ]]; then
    ctl upgrade "$out/update.deb"
    ctl check
    ctl exec bash -ec 'cd /opt/tandem && sha256sum -c - <<<"$1"' -- "$(cat "$out/patch.sha256")"
fi
source tests/lab-assistant.sh
if [[ $mode == inbox ]]; then
    ctl exec python3 -B /opt/tandem/sdk/python/check_inbox.py /opt/tandem
fi
case $mode in
    baseline)
        enter_prompt
        ctl key esc
        echo 'PASS assistant prompt entered. No action submitted.' ;;
    rename|move)
        source tests/lab-rename.sh ;;
    handoff)
        source tests/lab-handoff.sh ;;
    goal)
        source tests/lab-goal.sh ;;
    assistant|task|inbox)
        source tests/task-cycle.sh ;;
esac
