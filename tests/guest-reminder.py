"""Create in the foreground, then review and undo in a new SDDM login."""
import json
import os
import re
import runpy
import time


def exercise(vm, frame, save, click, chord, login_again):
    state = vm.get("state")
    if not (vm.get("action") == "qa-lock-only" and os.environ.get("TANDEM_VM_LOGIN") == "sddm"
            and os.environ.get("TANDEM_VM_NETWORK") == "none"
            and os.environ.get("TANDEM_QA_DESKTOP") == "reminder"
            and re.fullmatch(r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}", str(state))
            and os.environ.get("TANDEM_VM_STATE_DIR") == str(state) and state.resolve() == state
            and (state/"path").read_text() == str(state/"run")+"\n"):
        raise RuntimeError("Expected disposable login desktop")

    helpers = runpy.run_path("tests/guest-review.py")["desktop_checks"]
    run, capture, _, button, _ = helpers(vm, frame, save, click, chord, "reminder")
    export = os.environ.get("TANDEM_QA_CALENDAR_FILE") == "1"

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

    def file_status(phase):
        # Compare this synthetic event, the published bytes and receipt in
        # the guest. Only the digest of the file crosses the test channel.
        assert calendar()==[entry,removed]
        return run(r"""
            python3 -IB - "$@" <<'PY'
import hashlib,json,stat,sys,uuid
from pathlib import Path
phase,day,ref,rev=sys.argv[1:]
root=Path("Documents/Tandem/Calendar")
if phase=="empty":
    assert not root.exists()
    raise SystemExit
def digest(data):
    return hashlib.sha256(data).hexdigest()
source=digest(json.dumps([ref,rev],separators=(",",":")).encode())
event=dict(date=day,time="09:00",text="交报销单",source=source)
key=digest(json.dumps(event,sort_keys=True).encode())
state=root/".state"
meta,stamp=state/(key+".json"),state/(key+".published")
assert set(state.iterdir())=={meta,stamp}
row=json.loads(meta.read_bytes())
op=row["op"]
assert str(uuid.UUID(op,version=4))==op and row["key"]==key
file=(root/"archive" if phase=="archived" else root)/(op+".ics")
assert list(root.rglob("*.ics"))==[file] and not file.is_symlink()
info=file.stat()
assert stat.S_IMODE(info.st_mode)==0o600 and info.st_nlink==1
assert (info.st_dev,info.st_ino,info.st_size)==(row["dev"],row["ino"],row["size"])
if phase=="created":assert json.loads(stamp.read_bytes())==info.st_ctime_ns
data=file.read_bytes()
assert digest(data)==row["sha256"]
lines=data.decode().split("\r\n")
assert lines[:2]==["BEGIN:VCALENDAR","VERSION:2.0"] and lines[-3:]==["END:VEVENT","END:VCALENDAR",""]
assert lines.count("BEGIN:VEVENT")==lines.count("BEGIN:VALARM")==1
assert [s for s in lines if s.startswith(("UID:","DTSTART","SUMMARY","ACTION:","TRIGGER:","DESCRIPTION:"))]==[
    "UID:"+op+"@tandem.invalid","DTSTART:"+day.replace("-","")+"T090000","SUMMARY:交报销单",
    "ACTION:DISPLAY","TRIGGER:PT0S","DESCRIPTION:交报销单"]
assert ref not in data.decode() and rev not in data.decode()
print(row["sha256"])
PY
        """,phase,day,receipt["id"],receipt["revision"])

    def file_review(name, recent=False):
        if recent:
            draft("查看上次提醒",name+"-source")
            # The secondary file button is left of Undo and View Calendar.
            x,y=button((881,283,980,397))
            click(x-162,y)
        else:
            click(*button((681,310,830,420)))
        # Confirm that the independent private manager and adapter are
        # waiting for UI approval. Do not read any private ACI policy.
        run(r"""
            for i in {1..30}; do
                host=$(pgrep -xu tandem -f '/usr/bin/python3 -IB /opt/tandem/tools/calendar_file\.py' || :)
                if [[ $host =~ ^[0-9]+$ ]] &&
                    pgrep -P "$host" -fx '/opt/tandem/aci-manager --uds-only' >/dev/null &&
                    pgrep -P "$host" -fx '/tmp/td-ical-[^/]+/app-python -IB /opt/tandem/tools/calendar_file\.py serve [0-9]+ [0-9]+' >/dev/null &&
                    ! pgrep -xu tandem tandem-tasks >/dev/null; then exit 0; fi
                sleep .2
            done
            exit 1
        """)
        capture(name,1.4)

    run('test "$(ls /sys/class/net)" = lo && test "$(id -un)" = tandem && test "$HOME" = /home/tandem')
    weekday=os.environ.get("TANDEM_QA_WEEK")=="1"
    day=run("date -d 'next Monday' +%F" if weekday else "date -d tomorrow +%F")
    prompt="下周一早上九点提醒我交报销单" if weekday else "明天早上九点提醒我交报销单"
    if export:
        run('test -f /opt/tandem/tools/calendar_file.py && test ! -e Documents/Tandem/Calendar')
        prompt+="，再保存为日历文件"
    assert calendar()==[[],[]]
    draft(prompt,"01-proposal")
    assert calendar()==[[],[]]
    chord("esc")
    time.sleep(1.3)
    assert calendar()==[[],[]]
    run("! pgrep -xu tandem tandem-tasks >/dev/null")
    draft(prompt,"02-review")
    assert calendar()==[[],[]]
    if export:
        click(*button((879,280,982,420)))
    else:
        click(935,328)
    time.sleep(.9)
    save("reminder-03-saved",frame())
    entry,removed=calendar()
    row,=entry
    assert not removed and row["date"]==day and row["time"]=="09:00"
    assert row["text"]=="交报销单" and not row["done"] and not row.get("notified")
    receipt={"id":row["assistantId"],"revision":row["assistantRevision"]}
    if export:
        assert "fileRequested" not in row
        assert not file_status("empty")
        file_review("file-01-cancel")
        assert not file_status("empty")
        x,y=button((846,492,946,605))
        click(x-81,y)
        assert not file_status("empty")
    else:
        click(935,328)
    save("reminder-04-calendar",frame())
    run(r"""
        # Adding the export button moves the time label 54 pixels left.
        for x in 758 812; do for scale in 3 5; do
            text=$(grim -g "$x,537 65x110" -s "$scale" - |
                tesseract stdin stdout -l eng --psm 6 -c tessedit_char_whitelist=0123456789: 2>/dev/null)
            if grep -Eq '09:?00' <<<"$text"; then exit 0; fi
        done; done
        echo "Could not find 09:00 on the calendar" >&2
        exit 1
    """)
    click(1040,665)
    if export:
        file_review("file-02-preview",recent=True)
        assert not file_status("empty")
        approval=button((846,492,946,605))
        click(*approval)
        capture("file-03-created",1.5)
        digest=file_status("created")
        chord("esc")
        time.sleep(.6)
        click(1040,665)
    login_again()
    assert calendar()==[entry,removed]
    if export:
        assert file_status("created")==digest
        file_review("file-04-archive-review",recent=True)
        assert file_status("created")==digest
        # Same event, path and popup footer, now offering 撤销导出.
        click(*approval)
        capture("file-05-archived",1.5)
        assert file_status("archived")==digest
        chord("esc")
        time.sleep(.6)
        click(1040,665)
        print("PASS calendar file: independent ACI preview, cancellation, approved iCalendar, new login, same-file archive",flush=True)
    draft("撤销上次提醒","05-undo")
    assert calendar()==[entry,removed]
    click(935,328)
    time.sleep(.9)
    save("reminder-06-removed",frame())
    assert calendar()==[[],[receipt]]
    print("PASS assistant: cancelled plan, calendar-only ACI, approved reminder, new SDDM login, confirmed undo",flush=True)
