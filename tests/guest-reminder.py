"""Create in the foreground, then review and undo in a new SDDM login."""
import json
import os
import re
import time


def exercise(vm, frame, save, click, chord, login_again):
    if vm.get("action") != "qa-lock-only" or not re.fullmatch(
            r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}", str(vm.get("state"))):
        raise RuntimeError("Expected disposable login desktop")

    def run(program, *args):
        rc, out, err = vm["execute"](["/bin/bash", "-euc", program, "--", *args])
        if rc:
            raise RuntimeError(f"Reminder check failed: {err.decode(errors='replace')[-400:]}")
        return out.decode().strip()

    def calendar():
        return json.loads(run(r"""
            python3 -IB - <<'PY'
import json, re
from pathlib import Path
path=Path(".config/tandem/desktop.ini")
lines=path.read_text().splitlines() if path.exists() else []
entries=[s.partition("=")[2] for s in lines if s.startswith("widgets=")]
data={}
if entries:
    raw,=entries
    if raw.startswith('"'):
        raw=json.loads(re.sub(r"(?<!\\)\\x([0-9a-fA-F]{1,4})", lambda m:r"\u"+m[1].zfill(4),raw))
    data=json.loads(raw)
print(json.dumps([data.get("tasks",[]),data.get("reminderReceipts",[])]))
PY
        """))

    def draft(prompt, image):
        chord("ctrl","shift","k")
        time.sleep(1.2)
        run('printf %s "$1" | wl-copy >/dev/null 2>&1',prompt)
        chord("ctrl","v")
        time.sleep(.6)
        chord("ret")
        time.sleep(2.6)
        save("reminder-"+image,frame())
        # Confirm the proposal is anchored to a real, separate calendar
        # manager and displays the exact local time, before touching a button.
        run(r"""
            python3 -IB - "$1" <<'PY'
import re,subprocess,sys
from pathlib import Path
brokers=[]
for path in Path("/proc").glob("[0-9]*/cmdline"):
    try: argv=path.read_bytes().rstrip(b"\0").split(b"\0")
    except OSError: continue
    if argv and argv[0].endswith(b"/tandem-tasks"):brokers.append(argv)
assert brokers==[[b"/opt/tandem/tandem-tasks",b"--calendar"]], "Expected a single calendar broker"
for scale in ("3","5"):
    data=subprocess.check_output(["grim","-g","475,177 159x32","-s",scale,"-"])
    text=subprocess.check_output(["tesseract","stdin","stdout","-l","eng","--psm","7",
                                  "-c","tessedit_char_whitelist=0123456789:-"],input=data).decode()
    if sys.argv[1].replace("-","")+"0900" in re.sub("[^0-9]","",text):break
else:raise AssertionError("Could not verify displayed date and time: "+text[:32])
PY
        """, day)

    run('test "$(ls /sys/class/net)" = lo && test "$(id -un)" = tandem')
    weekday=os.environ.get("TANDEM_QA_WEEK")=="1"
    day=run("date -d 'next Monday' +%F" if weekday else "date -d tomorrow +%F")
    prompt="下周一早上九点提醒我交报销单" if weekday else "明天早上九点提醒我交报销单"
    assert calendar()==[[],[]]
    draft(prompt,"01-proposal")
    assert calendar()==[[],[]]
    chord("esc")
    time.sleep(1.3)
    assert calendar()==[[],[]]
    run("! pgrep -xu tandem tandem-tasks >/dev/null")
    draft(prompt,"02-review")
    assert calendar()==[[],[]]
    click(935,328)
    time.sleep(.9)
    save("reminder-03-saved",frame())
    entry,removed=calendar()
    row,=entry
    assert not removed and row["date"]==day and row["time"]=="09:00"
    assert row["text"]=="交报销单" and not row["done"] and not row.get("notified")
    receipt={"id":row["assistantId"],"revision":row["assistantRevision"]}
    click(935,328)
    save("reminder-04-calendar",frame())
    run(r"""
        for scale in 3 5; do
            text=$(grim -g "812,537 65x110" -s "$scale" - |
                tesseract stdin stdout -l eng --psm 6 -c tessedit_char_whitelist=0123456789: 2>/dev/null)
            if grep -Eq '09:?00' <<<"$text"; then exit 0; fi
        done
        echo "Could not find 09:00 on the calendar" >&2
        exit 1
    """)
    click(1040,665)
    login_again()
    assert calendar()==[entry,removed]
    draft("撤销上次提醒","05-undo")
    assert calendar()==[entry,removed]
    click(935,328)
    time.sleep(.9)
    save("reminder-06-removed",frame())
    assert calendar()==[[],[receipt]]
    print("PASS assistant: cancelled plan, calendar-only ACI, approved reminder, new SDDM login, confirmed undo",flush=True)
