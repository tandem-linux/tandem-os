#!/bin/bash
# Both batch rename and move use the Files review and its undo stack.
# Sourced by tests/lab.sh only in its throwaway, headless GPU session.
set -euo pipefail
declare -F ctl >/dev/null
[[ $kind == "$mode-image" && $state == /tmp/tandem-lab-???????? && $out == "$lab"/"$kind"-* ]]
case $mode in
    rename) request='给选中的文件加上前缀「差旅-」'; undo='撤销上次批量改名' ;;
    move) request='把选中的文件移到文稿'; undo='撤销上次移动' ;;
    *) exit 2 ;;
esac
capture() {
    sleep .65
    mv -- "$(ctl capture)" "$out/$1.png"
    echo "$out/$1.png"
}
click() { ctl click "$1" "$2"; sleep "${3:-.55}"; }
check_display() {
    ctl exec python3 -B -c '
import json, subprocess
outputs = json.loads(subprocess.check_output(["swaymsg", "-t", "get_outputs", "-r"]))
mode = outputs[0]["current_mode"]
assert len(outputs) == 1 and (mode["width"], mode["height"]) == (1440, 900), mode'
}
file_prompt() {
    local prompt=$1
    enter_prompt
    mv -- "$out/assistant-open.png" "$out/$2-open.png"
    mv -- "$out/assistant-prompt.png" "$out/$2-prompt.png"
    click 934 190
}
approval() {
    # Wait for the enabled primary button after the asynchronous ACI review
    # and the 400 ms click guard. Locate the blue footer in the live guest.
    approval_y=$(ctl exec python3 -B -c '
import subprocess, time
end = time.monotonic() + 20
while time.monotonic() < end:
    frame = subprocess.check_output(["grim","-g","870,590 135x120","-t","ppm","-"])
    width = 135 * 3
    pixels = frame[-width*120:]
    rows = [i for i in range(120) if pixels[i*width:(i+1)*width].count(bytes.fromhex("326cb5")) >= 90]
    if len(rows) >= 15 and 28 <= rows[-1] - rows[0] <= 38:
        print(590 + (rows[-1] + rows[0]) // 2)
        break
    time.sleep(.25)
else:
    raise SystemExit("No active file operation approval button")
') || { capture "$1-missing"; return 1; }
    [[ $approval_y =~ ^[0-9]{3}$ && $approval_y -ge 605 && $approval_y -le 695 ]]
    echo "Approval button at 938 $approval_y"
    capture "$1"
}
sample_state() {
    local step=$1 original=''
    if [[ $step != before ]]; then original=$(cat "$out/files-before.json"); fi
    # Check entire directories, including hidden entries. Matching hashes
    # alone would also pass for a copy with a different inode.
    ctl exec python3 -B -c '
import hashlib, json, os, stat, sys
from pathlib import Path
action, step, original = sys.argv[1:]
source = json.loads(original)["files"] if original else {}
folder = Path.home() / "Pictures"
target = Path.home() / "Documents"
selected = ("差旅报销-交通凭证.png", "差旅报销-住宿凭证.png")
applied = step in ("applied", "recovered", "undo-review")
expected = {folder: set()}
if action == "move":
    expected[target] = set()
    for path in expected:
        st = path.lstat()
        assert stat.S_ISDIR(st.st_mode) and st.st_uid == os.getuid(), path
files = {}
for old in ("会议通知.png", *selected):
    changed = applied and old in selected
    name = "差旅-" + old if changed and action == "rename" else old
    parent = target if changed and action == "move" else folder
    expected[parent].add(name)
    path = parent/name
    st = path.lstat()
    assert stat.S_ISREG(st.st_mode) and st.st_nlink == 1
    with path.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    record = dict(sha256=digest, device=st.st_dev, inode=st.st_ino, size=st.st_size, mtime=st.st_mtime_ns)
    if original:
        assert all(source[old][k] == v for k,v in record.items()), "Different file or contents"
        if old not in selected or step == "preview":
            assert source[old]["ctime"] == st.st_ctime_ns, "Unexpected metadata change"
    files[name] = dict(record, ctime=st.st_ctime_ns)
result = {"files": files}
for directory, names in expected.items():
    assert set(os.listdir(directory)) == names, f"Unexpected entries in {directory.name}"
if action == "move":
    result["directories"] = {p.name: sorted(names) for p, names in expected.items()}
if original:
    state = Path(os.getenv("XDG_STATE_HOME") or Path.home()/".local/state")
    history = state/"tandem-rename/rename-v1/history"
    assert stat.S_IMODE(history.stat().st_mode) == 0o600
    # The first 32 bytes are an opaque tag. Do not copy any private state
    # or read the key. The real provider validates the journal on cold boot.
    raw = history.read_bytes()
    journal = json.loads(raw[32:])
    stack = journal["stack"]
    assert journal["intent"] is None
    assert len(stack) == int(applied), "Unexpected number of undo entries"
    if applied:
        batch, = stack
        assert batch["count"] == len(batch["items"]) == 2 and batch["folder"] == str(folder)
        if action == "move":
            assert batch["target"] == str(target), "Unexpected move destination"
        else:
            assert "target" not in batch, "Unexpected move instead of rename"
        prefix = "差旅-" if action == "rename" else ""
        assert {(r["before"], r["after"]) for r in batch["items"]} == {
            (name, prefix + name) for name in selected}
    result["undo_batches"] = len(stack)
    result["history_sha256"] = hashlib.sha256(raw).hexdigest()
print(json.dumps(result, ensure_ascii=False, indent=2, sort_keys=True))
' "$mode" "$step" "$original" >"$out/files-$step.json"
    echo "PASS $step: exact paths, inodes, hashes and unchanged unselected sample."
}
select_pictures() {
    # Open Files from the dock, choose Pictures and explicitly select the
    # two receipts. A short Shift hold lets us extend to the adjacent tile.
    click 493 825 1.2
    capture 01-files
    if [[ $mode == move ]]; then
        click 240 625 1
        capture 01-documents-before
    fi
    click 240 661 1
    capture 02-pictures
    click 660 240
    python3 -B - "$state" shift <<'PY'
from vm import Channel
Channel("qmp").call("send-key", keys=[{"type":"qcode","data":"shift"}],
                    **{"hold-time":1500})
PY
    click 825 240 1.6
    capture 03-selected
    # Sample the light blue highlight above each thumbnail, left to right.
    # Do not submit anything if the grid or its selection changed.
    ctl exec python3 -B -c '
import subprocess
strip = subprocess.check_output(["grim","-g","490,202 340x1","-t","ppm","-"])[-340*3:]
selected = [strip[x*3:x*3+3] == bytes.fromhex("dceaff") for x in (6,170,335)]
assert selected == [False, True, True], selected'
}
check_display
ctl exec dpkg-query -W tandem-desktop-vm
ctl exec cat /proc/sys/kernel/random/boot_id >"$out/boot-id-before"
sample_state before
select_pictures
file_prompt "$request" "04-$mode"
approval 05-preview
sample_state preview
click 938 "$approval_y" 2
capture 06-applied
sample_state applied
if [[ $mode == move ]]; then
    ctl key esc
    sleep .65
    capture 06-pictures
    click 240 625 1
    capture 06-documents
fi

# Power down the guest, boot the same private overlay and ask for a fresh
# approval from the desktop. No original selection or producer is needed.
stop
cp "$out/serial.log" "$out/serial-first-boot.log"
boot
ctl check
check_display
ctl exec cat /proc/sys/kernel/random/boot_id >"$out/boot-id-after"
! cmp -s "$out/boot-id-before" "$out/boot-id-after" || exit 1
capture 07-recovered
sample_state recovered
diff -u "$out/files-applied.json" "$out/files-recovered.json"
file_prompt "$undo" 08-undo
approval 09-undo-review
sample_state undo-review
diff -u "$out/files-applied.json" "$out/files-undo-review.json"
click 938 "$approval_y" 2
capture 10-restored
sample_state restored
if [[ $mode == move ]]; then
    ctl key esc
    sleep .65
    click 240 625 1
    capture 11-documents
    click 240 661 1
    capture 12-pictures
fi
echo "PASS ${mode^}: two explicit approvals, two selected files, cold boot and full restoration."
