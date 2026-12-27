#!/bin/bash
# Deterministic goal planner, tested inside the dedicated 1440x900 preview VM.
set -euo pipefail
[[ $kind == goal-image && $mode == goal && $state == /tmp/tandem-lab-???????? ]]
direct_markdown=0
source tests/lab-handoff.sh

goal_primary() {
    # A coordinate alone must never authorize an operation. Require a unique,
    # enabled TaskButton at the expected location, including its top and
    # bottom edges. Neither the assistant input nor its examples use this fill.
    ctl exec python3 -B -c '
import re, subprocess, sys
x, y, direct = map(int,sys.argv[1:])
assert 180 <= x <= 1260 and 48 <= y < 852
frame = subprocess.check_output(["grim","-t","ppm","-"])
header = re.match(rb"P6\s+1440\s+900\s+255\s",frame)
assert header, "Unexpected display mode"
pixels = frame[header.end():]
edges = []
for row in range(y-48,y+49):
    start = (row*1440+x-180)*3
    strip = pixels[start:start+360*3]
    for color in ("326cb5", "225ca8"):
        for run in re.finditer(b"(?:"+re.escape(bytes.fromhex(color))+b"){58,}",strip):
            left, right = run.start()//3, run.end()//3
            if left + 6 <= 180 < right - 6 and right-left <= 185:
                edges.append((row, left, right))
assert edges and 27 <= edges[-1][0]-edges[0][0] <= 40, "No unique primary action"
center = (edges[-1][0]+edges[0][0])//2
if y < 400:
    # An app choice has a wider label than a built-in task choice.
    _, left, right = max(edges, key=lambda e: e[2]-e[1])
    width = 142 if direct else 96
    assert width-9 <= right-left <= width and abs((left+right)//2-180) <= 8, "Wrong goal panel"
    assert abs(center-y) <= 25, "Goal action is off center"
else:
    assert abs(center-y) <= 7, "Task action is off center"
if direct:
    # Read the ID beside the app button, then the destination in the two
    # permission sheets. Do not match the original text field or the title.
    def require_text(stage, rect, expected, psm):
        for scale in (3, 5):
            image = subprocess.check_output(["grim", "-g", rect, "-s", str(scale), "-"])
            text = subprocess.check_output(
                ["tesseract", "stdin", "stdout", "-l", "eng", "--psm", str(psm)],
                input=image, timeout=12).decode()
            if expected in re.sub("[^a-z]", "", text.lower()):
                print("Verified", stage, expected, file=sys.stderr)
                return
        raise SystemExit("Could not verify Markdown destination at "+stage)
    if y < 400:
        require_text("goal", f"624,{center-32} 250x40", "orgtandemmarkdown", 6)
    elif 500 <= y <= 560:
        require_text("grant", "395,420 350x29", "markdown", 7)
    elif 660 <= y <= 720:
        require_text("save", "395,270 350x30", "markdown", 7)
print(center)
' "$1" "$2" "$direct_markdown"
}

markdown_target() {
    # Discovery order is not an API. Locate the two application IDs on the
    # actual chooser and return a y coordinate inside the Markdown row only.
    ctl exec python3 -B -c '
import csv, io, re, subprocess, sys
for scale in (3, 5):
    image = subprocess.check_output(["grim","-g","530,350 380x190","-s",str(scale),"-"])
    ocr = subprocess.check_output(["tesseract","stdin","stdout","-l","eng","--psm","6","tsv"],
                                  input=image, timeout=12).decode()
    inbox, markdown = [], []
    for row in csv.DictReader(io.StringIO(ocr), delimiter="\t", quoting=csv.QUOTE_NONE):
        word = re.sub("[^a-z]", "", (row["text"] or "").lower())
        y = 350 + (int(row["top"]) + int(row["height"])//2)//scale
        if "example" in word or "nbox" in word: inbox.append(y)
        if "markdown" in word or "tandem" in word: markdown.append(y)
    if inbox and markdown and max(inbox)-min(inbox)<30 and max(markdown)-min(markdown)<30:
        a, b = sum(inbox)//len(inbox), sum(markdown)//len(markdown)
        if 43 <= abs(b-a) <= 90:
            print("Inbox and Markdown rows:", a, b, file=sys.stderr)
            print(b)
            break
else:
    raise SystemExit("Could not identify both apps in the chooser")
'
}
markdown_draft() {
    check_handoff "$1" draft
    ctl exec bash -ec '[[ ! -e Documents/Tandem && ! -L Documents/Tandem ]]'
}
verify_markdown() {
    # Match the file to the original saved list, including its operation ID.
    # Export only the validated synthetic checklist as evidence.
    ctl exec python3 -B -c '
import json, re, stat, string, sys
from pathlib import Path
lines = Path(".config/tandem/desktop.ini").read_text().splitlines()
value, = [s.split("=",1)[1] for s in lines if s.startswith("tandem.native.wishes.v1=")]
value = re.sub(r"(?<!\\)\\x([0-9a-fA-F]{1,4})", lambda m:r"\u"+m[1].zfill(4), value)
record, = [d for d in json.loads(json.loads(value)).values() if d.get("taskId")]
checks = [p["component"]["CheckBox"] for p in record["components"] if "CheckBox" in p["component"]]
items = [c["label"]["literalString"] for c in checks if not record["data"][c["value"]["path"]]]
assert len(items) == 2
def escape(text):
    entities = {"&":"&amp;", "<":"&lt;", ">":"&gt;"}
    return "".join(entities.get(c, "\\"+c if c in string.punctuation else c) for c in text)
expected = "# "+escape(record["title"])+"\n\n"+"".join("- [ ] "+escape(item)+"\n" for item in items)
root = Path.home()/"Documents/Tandem"
path, = root.glob("*.md")
assert path.name == record["taskId"]+".md" and path.resolve() == path
assert stat.S_ISREG(path.lstat().st_mode) and path.stat().st_nlink == 1
data = path.read_bytes()
assert data == expected.encode("utf-8"), "Markdown differs from the approved checklist"
print("Verified", path, file=sys.stderr)
sys.stdout.buffer.write(data)
' >"$out/checklist.md"
    (cd "$out" && sha256sum checklist.md | tee checklist.sha256)
}
markdown_handoff() {
    if (( ! direct_markdown )); then
        markdown_draft before-switch
        click 923 248 3
        capture 09-app-chooser
        review_surface closed
        markdown_draft app-chooser
        local y
        y=$(markdown_target)
        [[ $y =~ ^[0-9]{3}$ && $y -ge 350 && $y -lt 540 ]]
        click 720 "$y" 3
    fi
    capture 10-markdown-review
    markdown_draft markdown-review
    # Another app may expose a blue confirmation button in the same area.
    # Require the provider name on the open review, not just on the chooser.
    ctl exec bash -ec '
        set -o pipefail
        header=$(grim -g "453,189 430x90" -s 3 - | tesseract stdin stdout -l eng --psm 6)
        echo "Review header: $header"
        grep -qi markdown <<<"$header"
        if [[ $1 == 1 ]]; then grep -Eqi "org[.]tandem[.]Markdown" <<<"$header"; fi' _ "$direct_markdown"
    inbox_primary confirm
    capture 11-markdown-created
    check_handoff markdown-created draft
    verify_markdown
    samples after
    if (( direct_markdown )); then
        echo "PASS goal: named Markdown destination, direct review, two approved items, no Inbox database."
    else
        echo "PASS goal: explicit provider choice, two approved Markdown items, Inbox still empty."
    fi
}

target=$(ctl exec bash -ec '
    cd /opt/tandem
    if [[ -e qml/ChecklistTarget.js ]]; then
        test -s qml/ChecklistTarget.js
        test -s sdk/python/markdown_tasks.py
        echo direct
    elif grep -q inbox-switch qml/InboxSheet.qml; then
        test -s sdk/python/markdown_tasks.py
        echo markdown
    else
        test ! -e sdk/python/markdown_tasks.py
        echo legacy
    fi')
prompt='把差旅报销截图加入本机待办'
goal_x=524
if [[ $target == direct ]]; then
    direct_markdown=1
    prompt='把差旅报销截图保存为 Markdown 清单'
    goal_x=547
fi
prepare_pictures
check_handoff before-plan empty
# enter_prompt pastes via the isolated guest clipboard and copies the text
# back from the actual field. Enter submits analysis only, never a plan step.
enter_prompt
ctl key ret
sleep "$((1 + 2*direct_markdown))"
capture 04-goal-plan
check_handoff plan empty
samples plan
echo "Goal: $prompt"
task_action "${TANDEM_GOAL_X:-$goal_x}" "${TANDEM_GOAL_Y:-297}" 2

# The common flow checks the visible Pictures permission, the save preview,
# the A2UI list and Inbox review. In goal mode even one task note is an error.
search_and_save
samples before-create
case $target in
    direct|markdown) markdown_handoff ;;
    legacy)
        inbox_primary confirm
        capture 09-created
        check_handoff created created
        samples after
        echo 'PASS goal: plan, search permission, one saved checklist, no note, one separately confirmed Inbox copy.' ;;
    *) exit 1 ;;
esac
