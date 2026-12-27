#!/bin/bash
# Deterministic goal planner, tested inside the dedicated 1440x900 preview VM.
set -euo pipefail
[[ $kind == goal-image && $mode == goal && $state == /tmp/tandem-lab-???????? ]]
source tests/lab-handoff.sh

goal_primary() {
    # A coordinate alone must never authorize an operation. Require a unique,
    # enabled TaskButton at the expected location, including its top and
    # bottom edges. Neither the assistant input nor its examples use this fill.
    ctl exec python3 -B -c '
import re, subprocess, sys
x, y = map(int,sys.argv[1:])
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
    # GoalReview uses a 96x34 button. Accommodate wrapping of its details.
    _, left, right = max(edges, key=lambda e: e[2]-e[1])
    assert 87 <= right-left <= 96 and abs((left+right)//2-180) <= 8, "Wrong goal panel"
    assert abs(center-y) <= 25, "Goal action is off center"
else:
    assert abs(center-y) <= 7, "Task action is off center"
print(center)
' "$1" "$2"
}

prepare_pictures
check_handoff before-plan empty
# enter_prompt pastes via the isolated guest clipboard and copies the text
# back from the actual field. Enter submits analysis only, never a plan step.
prompt='把差旅报销截图加入本机待办'
enter_prompt
ctl key ret
sleep 1
capture 04-goal-plan
check_handoff plan empty
samples plan
echo "Goal: $prompt"
task_action "${TANDEM_GOAL_X:-524}" "${TANDEM_GOAL_Y:-297}" 2

# The common flow checks the visible Pictures permission, the save preview,
# the A2UI list and Inbox review. In goal mode even one task note is an error.
search_and_save
samples before-create
inbox_primary confirm
capture 09-created
check_handoff created created
samples after
echo 'PASS goal: plan, search permission, one saved checklist, no note, one separately confirmed Inbox copy.'
