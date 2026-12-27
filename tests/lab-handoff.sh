#!/bin/bash
# Test only the throwaway session owned by tests/lab.sh, using actual assistant
# examples. The test never writes a receipt, a checklist or an Inbox row.
set -euo pipefail
declare -F ctl >/dev/null
declare -F inbox_primary >/dev/null
[[ $kind =~ ^(handoff|goal)-image$ && $state == /tmp/tandem-lab-???????? && $out == "$lab"/"$kind"-* ]]
capture() {
    sleep .7
    mv -- "$(ctl capture)" "$out/$1.png"
    echo "$out/$1.png"
}
click() { ctl click "$1" "$2"; sleep "${3:-.6}"; }
task_action() {
    local y=$2
    if [[ $mode == goal ]]; then y=$(goal_primary "$1" "$2"); fi
    echo "Task action at $1 $y"
    click "$1" "$y" "$3"
}
example() {
    local tag=$1 x=$2 expected=$3
    ctl key ctrl shift k
    sleep .5
    capture "$tag-assistant"
    click "$x" 282
    ctl exec bash -ec 'printf sentinel | wl-copy >/dev/null 2>&1'
    ctl key ctrl a
    sleep .3
    ctl key ctrl c
    sleep .5
    [[ $(ctl exec timeout 5 wl-paste -n) == "$expected" ]] ||
        { capture "$tag-unexpected"; echo "Unexpected assistant example" >&2; return 1; }
    ctl key end
    capture "$tag-prompt"
    echo "Assistant: $expected"
    click 934 190 2
}
check_handoff() {
    local tag=$1 phase=$2 pair='' created=''
    if [[ -s $out/saved.json ]]; then pair=$(cat "$out/saved.json"); fi
    if [[ -s $out/created.json ]]; then created=$(cat "$out/created.json"); fi
    # Decode Qt 5 INI escaping only for the two synthetic JSON libraries.
    # Do not export OCR text, the original settings or a writable DB handle.
    ctl exec python3 -B -c '
import hashlib, json, os, re, sqlite3, sys
from pathlib import Path
phase, pair, created, mode, direct, tag = sys.argv[1:]
assert direct in ("0","1")
if direct == "1":
    assert mode == "goal"
    if tag != "markdown-created":
        assert not os.path.lexists(Path.home()/"Documents/Tandem"), "Premature Markdown output"
settings = Path(".config/tandem/desktop.ini")
lines = settings.read_text().splitlines() if settings.is_file() else []
def library(key, default):
    values = [row.split("=", 1)[1] for row in lines if row.startswith(key+"=")]
    if not values:
        return default
    value, = values
    if value.startswith(chr(34)):
        value = re.sub(r"(?<!\\)\\x([0-9a-fA-F]{1,4})", lambda m: r"\u"+m[1].zfill(4), value)
        value = json.loads(value)
    return json.loads(value)
def digest(obj):
    return hashlib.sha256(json.dumps(obj, sort_keys=True).encode()).hexdigest()
notes = [n for n in library("tandem.files.v1", []) if n.get("taskId")]
lists = [d for d in library("tandem.native.wishes.v1", {}).values() if d.get("taskId")]
result = {"notes":len(notes), "lists":len(lists)}
if phase == "empty":
    assert not notes and not lists, "Unexpected outputs before save approval"
else:
    doc, = lists
    assert doc["taskInboxRequested"] is True and doc["taskStatus"] == "created"
    if direct == "1":
        # Compute the binding from the installed bytes, independently of
        # discovery and the value persisted by the task controller.
        sdk = Path("/opt/tandem/sdk/python")
        files = {"inbox.py":"inbox.py","tandem_aci.py":"tandem_aci.py","provider.py":"markdown_tasks.py"}
        hashes = {name:hashlib.sha256((sdk/path).read_bytes()).hexdigest() for name,path in files.items()}
        binding = digest(["org.tandem.Markdown","Markdown 清单",hashes])
        assert doc["taskChecklistTarget"] == {"id":"org.tandem.Markdown","name":"Markdown 清单","binding":binding}
        result.update(target="org.tandem.Markdown",binding=binding)
    else:
        assert "taskChecklistTarget" not in doc
    names = {"差旅报销-交通凭证.png","差旅报销-住宿凭证.png"}
    if mode == "goal":
        assert not notes, "The selected goal requested a checklist only"
        note = None
    else:
        note, = notes
        assert note["taskReceipt"] == note["id"] and not note["trashed"]
        assert note["taskInboxRequested"] is True and doc["taskId"] == note["taskId"]
        assert note["name"] == doc["title"] and note["text"]
        assert {Path(r["path"]) for r in note["sources"]} == {Path.home()/"Pictures"/n for n in names}
    checks = [part["component"]["CheckBox"] for part in doc["components"] if "CheckBox" in part["component"]]
    assert len(checks) == 2 and all(doc["data"][c["value"]["path"]] is False for c in checks)
    labels = [c["label"]["literalString"] for c in checks]
    assert all(any(label.endswith(name) for label in labels) for name in names)
    result.update(pair_sha256=digest([note,doc]), unchecked=len(checks))
    if pair:
        assert result["pair_sha256"] == json.loads(pair)["pair_sha256"], "Changed note or checklist"
store = Path(os.getenv("XDG_DATA_HOME") or Path.home()/".local/share")/"tandem-inbox/inbox.sqlite3"
rows = []
if direct == "1":
    assert not os.path.lexists(store), "Unrequested default application opened"
elif store.exists():
    assert store.is_file() and store.stat().st_mode & 0o777 == 0o600
    with sqlite3.connect(store.as_uri()+"?mode=ro", uri=True) as db:
        rows = db.execute("SELECT op_id,status,version,content,receipt FROM lists").fetchall()
elif phase not in ("empty","saved"):
    raise AssertionError("Inbox was never reviewed")
result["inbox_rows"] = len(rows)
if phase in ("created","undone"):
    (operation, status, version, content, receipt), = rows
    assert operation == doc["taskId"] and status == phase and version == {"created":1,"undone":2}[phase]
    assert json.loads(content) == {"title":doc["title"], "items":labels}
    assert all(part not in content for part in ("/home/","请提交","请核对"))
    result.update(status=status, version=version, receipt_sha256=digest([operation, receipt, content]))
    if created:
        assert result["receipt_sha256"] == json.loads(created)["receipt_sha256"], "Replaced Inbox copy"
else:
    assert not rows, "Inbox write without explicit confirmation"
print(json.dumps(result,sort_keys=True))
' "$phase" "$pair" "$created" "$mode" "${direct_markdown:-0}" "$tag" >"$out/$tag.json"
    echo "PASS $tag $(cat "$out/$tag.json")"
}
samples() {
    ctl exec bash -ec '
        test "$(find Pictures -type f | wc -l)" -eq 3
        sha256sum Pictures/*' >"$out/samples-$1.sha256"
    diff -u "$out/samples-before.sha256" "$out/samples-$1.sha256"
}
review_surface() {
    # The two blue buttons overlap. Check the exclusive left and right
    # edges, and refuse to click unless the expected panel is visible.
    ctl exec python3 -B -c '
import subprocess, sys
frame = subprocess.check_output(["grim", "-g", "860,530 150x90", "-t", "ppm", "-"])[-150*90*3:]
def blue(x):
    band = b"".join(frame[(y*150+x)*3:(y*150+x+10)*3] for y in range(90))
    return sum(band.count(bytes.fromhex(c)) for c in ("326cb5","225ca8")) > 100
seeing = (blue(10),blue(125))
assert seeing == {"receipt":(True,False),"draft":(False,True),"closed":(False,False)}[sys.argv[1]], seeing
' "$1"
}
review_inbox() {
    review_surface receipt
    # This point on the receipt is outside the Inbox creation button, even
    # if the pointer stays in place while the next panel is displayed.
    click 878 566 3
    capture "$1"
    review_surface draft
}

prepare_pictures() {
    ctl exec dpkg-query -W tandem-desktop-vm
    ctl exec cat /proc/sys/kernel/random/boot_id >"$out/boot-id-before"
    samples before
    capture 01-boot
    ctl key ctrl shift j
    capture 02-intent
    # Pick Pictures explicitly and enable OCR, just as in task-cycle.sh.
    click 455 536 1.3
    click 837 599
    click 238 661
    click 258 743
    click 547 482
    capture 03-pictures-ocr
    click 906 599 5
    for _ in {1..16}; do
        if ! ctl exec pgrep -x tesseract >/dev/null; then break; fi
        sleep 1
    done
    sleep 3
}
search_and_save() {
    capture 04-read-approval
    ctl exec bash -ec '
        set -o pipefail
        scope=$(grim -g "435,370 190x33" -s 3 - | tesseract stdin stdout -l eng --psm 7)
        echo "Visible request folder: $scope"
        [[ $scope == *Pictures* ]]'
    check_handoff read-approval empty
    task_action 990 537 3
    capture 05-results
    task_action 1000 634 1
    capture 06-save-review
    check_handoff save-review empty
    task_action 987 691 3
    capture 07-saved
    check_handoff saved saved
    review_inbox 08-inbox-review
    check_handoff first-review draft
}

# The planner supplies a different assistant input and a separate approval.
if [[ $mode == goal ]]; then return 0; fi
prepare_pictures
example 04 790 '找出差旅报销截图，整理成手记和核对清单，再把未完成项加入本机待办'
search_and_save
click 461 574 1
capture 09-cancelled
review_surface closed
check_handoff cancelled draft
samples cancelled

stop
cp "$out/serial.log" "$out/serial-first-boot.log"
boot
ctl check
ctl exec cat /proc/sys/kernel/random/boot_id >"$out/boot-id-after"
! cmp -s "$out/boot-id-before" "$out/boot-id-after" || exit 1
check_handoff reboot draft
example 10 875 '继续上次任务'
capture 10-recovered
check_handoff recovered draft
review_inbox 11-inbox-again
check_handoff second-review draft
inbox_primary confirm
capture 12-created
check_handoff created created
ctl key esc
sleep 1
example 13 790 '把当前清单的未完成项加入本机待办'
capture 13-reopened
check_handoff reopened created
click 949 483 3
capture 14-archived
check_handoff archived undone
samples after
echo 'PASS handoff: cancel, cold boot, same receipt, one explicit Inbox creation, re-open, archive, original pair and files intact.'
