#!/bin/bash
# Only sourced by vm.sh task-test after a new throwaway overlay has booted.
# These screen positions are specific to this VM's 1440x900 headless display.
set -euo pipefail
declare -F ctl >/dev/null
out=$(cat "$state/path")
exec > >(tee "$out/task-test.log") 2>&1
capture() {
    local shot
    sleep .7
    shot=$(ctl capture)
    mv -- "$shot" "$out/$1.png"
    echo "$out/$1.png"
}
click() { ctl click "$1" "$2"; sleep "${3:-.55}"; }
ready() {
    ctl check
    ctl exec python3 -c '
import json, subprocess
mode=json.loads(subprocess.check_output(["swaymsg","-t","get_outputs","-r"]))[0]["current_mode"]
assert (mode["width"],mode["height"]) == (1440,900), mode'
}
ready
ctl info
ctl exec dpkg-query -W tandem-desktop-vm
if ctl exec test -f /opt/tandem/sdk/python/check.py; then
    ctl exec python3 -B /opt/tandem/sdk/python/check.py /opt/tandem
fi
if ctl exec test -f /opt/tandem/sdk/python/check_workflow.py; then
    ctl exec python3 -B /opt/tandem/sdk/python/check_workflow.py /opt/tandem
fi
# The older preview offers a note only. Newer builds put the paired example
# first and add a row of choices above the selection and draft.
paired=0
if ctl exec grep -q task-example-both /opt/tandem/qml/TaskCenter.qml; then paired=1; fi
verify_task() {
    ctl exec python3 -c '
from pathlib import Path
import re, sys
paired, state = int(sys.argv[1]), sys.argv[2]
text = Path(".config/tandem/desktop.ini").read_text().replace(chr(92) + chr(34), chr(34))
ids = re.findall(r"\"taskId\":\"([^\"]+)\"", text)
assert len(ids) == 1 + paired and len(set(ids)) == 1, "Expected a single shared task"
assert text.count("\"taskReceipt\"") == int(state == "created"), "Incorrect receipt count"
assert text.count("\"taskUndone\"") == int(state == "undone"), "Incorrect undo count"
if paired:
    assert re.findall(r"\"taskStatus\":\"([^\"]+)\"", text) == [state], "Unexpected list state"
    assert text.count("\"CheckBox\"") == 2, "Expected one checkbox per source image"
print("PASS", "note and list" if paired else "note", state)
' "$paired" "$1"
}
ctl exec bash -ec 'test -x /opt/tandem/tandem-tasks; test -x /opt/tandem/aci-manager
if test -f .config/tandem/file-index.ini; then ! grep -q /home/ .config/tandem/file-index.ini || exit 1; fi
test "$(find Pictures -type f | wc -l)" -eq 3'
ctl exec cat /proc/sys/kernel/random/boot_id >"$out/boot-id-before"
ctl exec bash -c 'sha256sum Pictures/*' >"$out/samples-before.sha256"
capture 01-boot
ctl key ctrl shift j
capture 02-intent
# The default suggested directory is HOME. Cancel it and explicitly select Pictures.
click 455 536 1.3
click 837 599
click 238 661
click 258 743
click 547 482
capture 03-pictures-ocr
click 906 599 5
# Wait past the OCR worker's per-image budget, even on a cold VM.
for _ in {1..16}; do
    if ! ctl exec pgrep -x tesseract >/dev/null; then break; fi
    sleep 1
done
sleep 3
if [[ ${mode:-} =~ ^(assistant|inbox)$ && $state == /tmp/tandem-lab-???????? ]]; then
    assistant_search
else
    ctl key ctrl shift j
    sleep .7
    click 469 452
    click 1002 533
fi
capture 04-approval
click 990 537 3
capture 05-results
if (( paired )); then click 1000 634; else click 1000 603; fi
capture 06-review
if (( paired )); then click 987 691 2; else click 987 670 2; fi
capture 07-saved
verify_task created
click 990 503 1
if (( paired )); then
    capture 07-list
    if [[ ${mode:-} == inbox && $state == /tmp/tandem-lab-???????? ]]; then
        inbox_cycle
        return 0
    fi
    ctl key ctrl shift j
    sleep 1
    click 908 519 1
fi
capture 08-note
# Use a full Debian shutdown and re-open the same copy-on-write disk.
stop
cp "$out/serial.log" "$out/serial-first-boot.log"
boot none resume
ready
ctl exec cat /proc/sys/kernel/random/boot_id >"$out/boot-id-after"
! cmp -s "$out/boot-id-before" "$out/boot-id-after" || exit 1
verify_task created
ctl key ctrl shift j
capture 09-recovered
if (( paired )); then click 805 519 2; else click 904 519 2; fi
capture 10-undone
verify_task undone
ctl exec bash -c 'sha256sum Pictures/*' >"$out/samples-after.sha256"
diff -u "$out/samples-before.sha256" "$out/samples-after.sha256"
echo "PASS: one receipt, cold boot, undo, unchanged source files."
if ctl exec test -f /etc/tandem-ai.env; then
    ctl exec /opt/tandem/tools/local-assistant --studio --check
fi
if [[ ${TANDEM_TEST_INPUT:-0} == 1 ]]; then
    ctl key esc
    sleep .7
    ( source tests/pinyin.sh )
fi
