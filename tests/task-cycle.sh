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
ctl key ctrl shift j
sleep .7
click 469 452
click 1002 533
capture 04-approval
click 990 537 3
capture 05-results
click 1000 603
capture 06-review
click 987 670 2
capture 07-saved
ctl exec bash -ec 'f=.config/tandem/desktop.ini
test "$(grep -o taskReceipt "$f" | wc -l)" = 1
test "$(grep -o taskId "$f" | wc -l)" = 1
! grep -q taskUndone "$f"'
click 990 503 1
capture 08-note
# Use a full Debian shutdown and re-open the same copy-on-write disk.
stop
cp "$out/serial.log" "$out/serial-first-boot.log"
boot none resume
ready
ctl exec cat /proc/sys/kernel/random/boot_id >"$out/boot-id-after"
! cmp -s "$out/boot-id-before" "$out/boot-id-after" || exit 1
ctl key ctrl shift j
capture 09-recovered
click 904 519 2
capture 10-undone
ctl exec bash -ec 'f=.config/tandem/desktop.ini
test "$(grep -o taskUndone "$f" | wc -l)" = 1
test "$(grep -o taskId "$f" | wc -l)" = 1
! grep -q taskReceipt "$f"'
ctl exec bash -c 'sha256sum Pictures/*' >"$out/samples-after.sha256"
diff -u "$out/samples-before.sha256" "$out/samples-after.sha256"
echo "PASS: one receipt, cold boot, undo, unchanged source files."
if ctl exec test -f /etc/tandem-ai.env; then
    ctl exec /opt/tandem/tools/local-assistant --studio --check
fi
