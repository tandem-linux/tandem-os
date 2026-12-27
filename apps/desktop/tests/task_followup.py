"""A calendar reminder must reopen its original receipt, not the newest task."""
from datetime import date, datetime, timedelta
import os
import time


def check_followup(run, tap, find, wait, capture, start, stop, search, home):
    first, second = "上海差旅核对", "北京差旅核对"
    followup = "明天早上九点提醒我继续上次任务"

    def request(text):
        run("key", key=75, mod=0x06000000)  # Ctrl+Shift+K
        wait(lambda: find("local-assistant-input"))
        run("text", text=text)
        assert find("local-assistant-input")[1] == text
        tap("local-assistant-submit")

    def dismiss():
        run("key", key=0x01000000)
        wait(lambda: not run()["panel"] and not run()["widgets"])

    def save_note(filename, title):
        # Keep both outputs the same type so routing by type alone cannot pass.
        search("查找"+filename+"的图片，整理成手记")
        wait(lambda: find("task-item-0"), 18)
        assert not find("task-item-1")
        tap("task-preview")
        assert filename in find("task-body")[1]
        tap("task-title")
        run("key", key=65, mod=0x04000000)
        run("text", text=title)
        assert find("task-title")[1] == title
        tap("task-save")
        wait(lambda: find("task-finish") and find("task-open-note") and find(title), 15)
        assert not find("task-open-list")
        tap("task-finish")
        wait(lambda: not run()["panel"])

    def no_task_actions():
        names = {item[0] for item in run("items")}
        assert names.isdisjoint({"task-authorize", "task-item-0", "task-preview", "task-save",
                                 "task-review-inbox", "inbox-create", "inbox-undo"})

    request(followup)
    wait(lambda: (hint := find("local-assistant-hint")) and "任务" in hint[1])
    assert not find("reminder-confirm") and not find("reminder-state")
    no_task_actions()
    capture("followup-01-no-source")
    dismiss()
    request("查看上次提醒")
    wait(lambda: (hint := find("local-assistant-hint")) and "没有" in hint[1])
    dismiss()

    save_note("01.png", first)
    before = date.today()
    request(followup)
    wait(lambda: (state := find("reminder-state")) and "确认后" in state[1])
    content, when = find("reminder-content")[1], find("reminder-time")[1]
    assert first in content and "手记" in content, content
    assert "09:00" in when and any(str(day+timedelta(days=1)) in when for day in (before, date.today()))
    no_task_actions()
    capture("followup-02-proposal")
    tap("reminder-confirm")
    wait(lambda: (state := find("reminder-state")) and "已保存" in state[1])
    assert not find("reminder-confirm")
    dismiss()

    save_note("02.png", second)
    stop()
    start()
    tap("task-center-launch")
    wait(lambda: find("task-open-note") and find(second))
    assert find("task-history") and find("task-receipt-title")[1] == second
    capture("followup-03-newest")
    tap("task-close")
    wait(lambda: not run()["panel"])

    request("查看上次提醒")
    wait(lambda: find("reminder-open"))
    assert find("reminder-content")[1] == content and find("reminder-time")[1] == when
    assert not find("reminder-confirm")
    tap("reminder-open")
    wait(lambda: run()["widgets"] and find("widgetReminderResume-0"))
    assert find("widgetReminderAt-0")[1] == "09:00" and not find("widgetReminderAt-1")
    capture("followup-04-calendar")
    tap("widgetReminderResume-0")
    wait(lambda: run()["panel"] == "taskCenter" and find("task-finish") and find("task-open-note"))
    assert not run()["widgets"] and find("task-receipt-title")[1] == first
    assert not find("task-submit") and not find("task-open-list") and not find("note-source-0")
    no_task_actions()
    capture("followup-05-original-receipt")
    due = None
    if os.environ.get("TANDEM_TEST_FOLLOWUP_DUE") == "1":
        # A is selected, B is still the newest. Edit the time without
        # detaching the explicit source, then use the real desktop clock.
        tap("task-remind")
        wait(lambda: find("local-assistant-input"))
        assert "继续这项任务" in find("local-assistant-input")[1]
        due = (datetime.now()+timedelta(seconds=87)).replace(second=0, microsecond=0)
        run("key", key=65, mod=0x04000000)
        run("text", text=due.strftime("%Y-%m-%d %H:%M")+"提醒我继续这项任务")
        tap("local-assistant-submit")
        wait(lambda: (state := find("reminder-state")) and "确认后" in state[1])
        assert find("reminder-content")[1] == content
        tap("reminder-confirm")
        wait(lambda: (state := find("reminder-state")) and "已保存" in state[1])
        tap("reminder-open")
        wait(lambda: find("widgetReminderResume-0"))
        tap("widgetReminderResume-0")
        wait(lambda: find("task-open-note") and find(first))
    tap("task-open-note")
    wait(lambda: run()["active"] == "notes" and find("note-source-0"))
    assert find("noteTitle")[1] == first and not find("note-source-1")
    capture("followup-06-original-note")
    tap("note-source-0")
    wait(lambda: run()["active"] == "files" and run()["files"]["selected"] == [str(home/"01.png")])
    print("PASS follow-up requires a source and confirmation, survives restart and reopens "
          "the original task, note and image without starting a new search", flush=True)
    if due is not None:
        baseline = run()["notifications"]
        time.sleep(max(0, min(88, (due-datetime.now()).total_seconds())))
        wait(lambda: run()["notifications"] > baseline)
        tap("status-bell")
        wait(lambda: find("notice-0") and find(content))
        capture("followup-07-delivered")
        tap("notice-0")
        wait(lambda: run()["panel"] == "taskCenter" and find("task-open-note") and find(first))
        capture("followup-08-notice-original")
        assert find("task-receipt-title")[1] == first, find("task-receipt-title")
        no_task_actions()
        tap("task-undo")
        wait(lambda: find("task-finish") and not find("task-undo"), 12)
        tap("task-finish")
        tap("status-bell")
        wait(lambda: find("notice-0") and find(content))
        tap("notice-0")
        wait(lambda: "已变化" in run()["toast"])
        assert run()["panel"] != "taskCenter" and not find("task-open-note")
        capture("followup-09-revoked")
        print("PASS explicit older receipt, real delivery, notice routing and revoked source", flush=True)
