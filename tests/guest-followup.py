"""Two same-title lists, a real calendar notification and exact result selection."""
import json
import re
import runpy
import time


def exercise(vm, frame, save, click, chord):
    if vm.get("action") != "qa-lock-only" or not re.fullmatch(
            r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}", str(vm.get("state"))):
        raise RuntimeError("Expected disposable login desktop")
    helpers = runpy.run_path("tests/guest-review.py")["desktop_checks"]
    run, capture, verify_text, button, setup_index = helpers(vm, frame, save, click, chord, "followup")
    run('test "$(ls /sys/class/net)" = lo && test "$(id -un)" = tandem')

    def inspect():
        return json.loads(run(r"""
            python3 -IB - <<'PY'
from pathlib import Path
import json,re,hashlib
settings=Path(".config/tandem/desktop.ini")
lines=settings.read_text().splitlines() if settings.exists() else []
def read(key,default):
    values=[s.partition("=")[2] for s in lines if s.startswith(key+"=")]
    if not values: return default
    value,=values
    if value.startswith('"'):
        value=json.loads(re.sub(r"(?<!\\)\\x([0-9a-fA-F]{1,4})", lambda m:r"\u"+m[1].zfill(4),value))
    return json.loads(value)
assert not Path(".local/share/tandem-inbox/inbox.sqlite3").exists()
assert not list(Path(".local/share").glob("tandem-checklist-*/inbox.sqlite3"))
assert not any(row.get("taskId") for row in read("tandem.files.v1",[]))
tasks=[]
for row in read("tandem.native.wishes.v1",{}).values():
    if not row.get("taskId"):continue
    assert row["taskStatus"]=="created" and not row.get("taskInboxRequested")
    checks=[p["component"]["CheckBox"] for p in row["components"] if "CheckBox" in p["component"]]
    assert len(checks)==2 and all(row["data"][c["value"]["path"]] is False for c in checks)
    tasks.append(dict(taskId=row["taskId"],id="",listId=row["id"],title=row["title"],
                 created=row["taskCreated"],digest=hashlib.sha256(json.dumps(row,sort_keys=True).encode()).hexdigest()))
items=read("widgets",{}).get("tasks",[])
notices=[t for t in read("notice.history.v1",[]) if t.get("reminder")]
front=[row["id"] for row in read("session",[]) if row.get("front") and not row.get("min")]
print(json.dumps([sorted(tasks,key=lambda x:x["created"]),items,notices,front]))
PY
        """))

    def invoke(key, text):
        chord("ctrl", "shift", key)
        time.sleep(1.15)
        run('printf %s "$1" | wl-copy >/dev/null 2>&1', text)
        chord("ctrl", "a")
        chord("ctrl", "v")
        time.sleep(.55)
        chord("ret")

    def make_list(index):
        invoke("j", "找出差旅报销截图，整理成清单")
        capture(index+"-permission", 2)
        verify_text("435,370 190x33", "Pictures", psm=7)
        click(*button((860, 495, 1060, 580)))
        capture(index+"-results", 3)
        click(*button((865, 540, 1060, 705)))
        capture(index+"-preview", 1.5)
        click(*button((865, 606, 1060, 730)))
        capture(index+"-saved", 2.2)
        chord("esc")
        time.sleep(.75)

    assert inspect()[:3] == [[], [], []]
    setup_index()
    make_list("03-first")
    first, = inspect()[0]
    link = {k: first[k] for k in ("taskId", "id", "listId")}
    day = run("date -d '+2 minutes' '+%F %H:%M'")
    invoke("k", "2分钟后提醒我继续上次任务")
    capture("04-review", 2.6)
    run('pgrep -xu tandem tandem-tasks >/dev/null')
    assert inspect()[:3] == [[first], [], []]
    times = {day, run("date -d '+2 minutes' '+%F %H:%M'")}
    click(*button((850, 284, 1040, 405)))
    capture("05-approved", 1.2)
    rows, reminders, notices, _ = inspect()
    item, = reminders
    assert rows == [first] and not notices and item["link"] == link
    assert item["date"]+" "+item["time"] in times
    assert item["text"] == "继续清单 · "+first["title"]
    ref = dict(id=item["assistantId"], revision=item["assistantRevision"])
    chord("esc")
    time.sleep(.6)
    make_list("06-newer")
    rows, reminders, notices, _ = inspect()
    prior, newer = rows
    assert prior == first and newer["title"] == prior["title"]
    assert newer["taskId"] != prior["taskId"] and newer["listId"] != prior["listId"]
    assert reminders == [item] and not notices
    print("PASS two independent same-title lists, only the older result is linked", flush=True)

    end = time.monotonic()+130
    while time.monotonic()<end:
        current, reminders, notices, _ = inspect()
        if notices:
            break
        time.sleep(.55)
    else:
        raise RuntimeError("No calendar notification")
    notice, = notices
    assert current == rows and reminders == [dict(item, notified=True)]
    assert notice["id"] == "card:calendar" and notice["reminder"] == ref
    assert notice["text"] == item["text"] and not notice["read"]
    capture("07-notification", .3)
    click(1240,87)
    capture("08-original-receipt", 1.1)
    click(*button((875,453,1050,549)))
    capture("09-opened", 1.4)
    current, reminders, notices, front = inspect()
    assert front == [first["listId"]], "Wrong active list after notification"
    assert current == rows and reminders == [dict(item, notified=True)]
    assert len(notices)==1 and notices[0]["read"] and notices[0]["reminder"]==ref
    print("PASS real delivery, banner to original receipt, active list ID, both lists unchanged",flush=True)
