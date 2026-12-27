"""Drive the real calendar in lab-lock's disposable offline login session."""
from datetime import date, timedelta
import json
import os
import re
import time


def exercise(vm, frame, save, click, chord):
    state = vm["state"]
    if not (vm["action"] == "qa-lock-only" and os.environ.get("TANDEM_VM_NETWORK") == "none"
            and os.environ.get("TANDEM_VM_LOGIN") == "sddm"
            and re.fullmatch(r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}", str(state))
            and str(state) == os.environ.get("TANDEM_VM_STATE_DIR") and state.resolve() == state
            and (state/"path").read_text() == str(state/"run")+"\n"):
        raise RuntimeError("Calendar checks require the isolated lab-lock login fixture")

    def run(code):
        rc, out, err = vm["execute"](["/usr/bin/python3", "-IB", "-c", code])
        if rc:
            raise RuntimeError(f"Guest calendar check failed ({rc}): {err.decode(errors='replace')[-300:]}")
        return out.decode().strip()

    def capture(name):
        save("calendar-"+name, frame())

    def snapshot():
        # Read only. All writes are made by the normal calendar UI and desk.alert.
        return json.loads(run(r"""
import json, os, pwd, re
from datetime import datetime
from pathlib import Path
assert pwd.getpwuid(os.getuid()).pw_name == "tandem" and os.listdir("/sys/class/net") == ["lo"]
assert Path("/opt/tandem/qml/ReminderSchedule.js").is_file()
settings = Path.home()/".config/tandem/desktop.ini"
lines = settings.read_text().splitlines() if settings.exists() else []
def read(key, default):
    values = [s.partition("=")[2] for s in lines if s.startswith(key+"=")]
    if not values:
        return default
    value, = values
    if value.startswith('"'):
        value = json.loads(re.sub(r"(?<!\\)\\x([0-9a-fA-F]{1,4})", lambda m:r"\u"+m[1].zfill(4), value))
    return json.loads(value)
tasks = read("widgets", {}).get("tasks", [])
history = [a for a in read("notice.history.v1", []) if a.get("id") == "card:calendar"]
assert all(t.get("text") in ("checked", "removed", "due", "plain") for t in tasks)
assert all(n["text"] == "due" for n in history)
now = datetime.now()
print(json.dumps(dict(day=now.date().isoformat(), clock=now.strftime("%H:%M"), second=now.second,
                      tasks=tasks, history=history)))
"""))

    def verify(tasks, notices=0):
        deadline = time.monotonic()+5
        while True:
            seen = snapshot()
            if seen["tasks"] == tasks and len(seen["history"]) == notices:
                return seen
            if time.monotonic() > deadline:
                raise RuntimeError(f"Unexpected calendar state: {seen['tasks']}, {len(seen['history'])} notices")
            time.sleep(.25)

    def button():
        # Month length and existing rows change the centered sheet height.
        # Find the Add button in the guest compositor's uncompressed image.
        return int(run(r"""
import re, subprocess
raw = subprocess.check_output(["grim", "-t", "ppm", "-"], timeout=4)
pixels = raw[re.match(rb"P6\s+1440\s+900\s+255\s", raw).end():]
hits = []
for y in range(535, 740):
    line = pixels[(y*1440+854)*3:(y*1440+899)*3]
    if any(line.count(bytes.fromhex(color)) >= 24 for color in ("436a97", "4c7db6")):
        hits.append(y)
assert hits and 30 <= max(hits)-min(hits) <= 40, "Missing calendar Add button"
print((min(hits)+max(hits))//2)
"""))

    def type_text(value):
        for key in value:
            chord(key)
            time.sleep(.065)

    def open_today():
        click(1390, 19)
        click(1300, 138)
        return button()

    def enter(text, rows, timed=True):
        y = button()
        click(675, y)
        type_text(text)
        if timed:
            click(867, y-47-(12+34*rows if rows else 0))

    first = verify([])
    y = open_today()
    capture("01-today")
    # The next month keeps the cancellation fixtures safely in the future,
    # including at 23:59 and across the end of a year.
    click(892, 900-y+44)
    after = snapshot()
    if after["day"] != first["day"]:
        # The open sheet could have followed the midnight tick before we
        # clicked the month arrow. Re-anchor it against the new local day.
        click(1040, 665)
        first = after
        click(892, 900-open_today()+44)
    start = date.fromisoformat(first["day"])
    future = (start.replace(day=28)+timedelta(days=4)).replace(day=1)
    enter("checked", 0)
    chord("ret")
    time.sleep(.45)
    checked = dict(date=future.isoformat(), time="09:00", text="checked", done=False)
    verify([checked])
    click(544, button()-48)
    checked["done"] = True
    verify([checked])
    enter("removed", 1)
    chord("ret")
    time.sleep(.45)
    verify([checked, dict(checked, text="removed", done=False)])
    capture("02-checked")
    click(891, button()-48)
    verify([checked])
    capture("03-deleted")
    click(1040, 665)

    open_today()
    enter("due", 0)
    # Use the guest's local clock. Leave room for four real key presses
    # at a minute boundary, without setting the clock or waiting a minute.
    now = snapshot()
    if now["second"] >= 55:
        time.sleep(62-now["second"])
        now = snapshot()
    chord("ctrl", "a")
    type_text(now["clock"].replace(":", ""))
    capture("04-time")
    chord("ret")
    due = dict(date=now["day"], time=now["clock"], text="due", done=False, notified=True)
    delivered = verify([checked, due], 1)["history"][0]
    if delivered["title"] != "日历提醒 · "+now["clock"]:
        raise RuntimeError("Notification does not identify the scheduled minute")
    click(1040, 665)
    capture("05-delivered")

    # A date-only edit forces the scheduler to reconsider its pending list.
    # The fired item must keep its marker and the same notification UID.
    open_today()
    enter("plain", 0, timed=False)
    chord("ret")
    time.sleep(2.2)
    saved = snapshot()
    plain_day = saved["tasks"][-1]["date"]
    if plain_day not in (now["day"], saved["day"]):
        raise RuntimeError("Plain entry was not on the local calendar day")
    plain = dict(date=plain_day, text="plain", done=False)
    final = verify([checked, due, plain], 1)
    if final["history"][0]["uid"] != delivered["uid"]:
        raise RuntimeError("Scheduled reminder was replayed")
    capture("06-once")
    click(1040, 665)
    print("PASS calendar scheduling, completion, deletion, single local notification and date-only entry",
          flush=True)
