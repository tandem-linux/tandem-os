"""Assistant to private ACI calendar, inside task-center.py's temporary profile."""
from datetime import date, timedelta
import os
import subprocess
import time


def check_reminders(run, tap, find, wait, capture, start, stop, sleep_fixture, home):
    def request(text):
        run("key", key=75, mod=0x06000000)
        wait(lambda: find("local-assistant-input"))
        run("text", text=text)
        assert find("local-assistant-input")[1] == text
        tap("local-assistant-submit")

    def state(label):
        wait(lambda: (r := find("reminder-state")) and label in r[1])

    def dismiss():
        run("key", key=0x01000000)
        wait(lambda: run()["panel"]=="" and not run()["widgets"])

    def login_state(mode):
        assert os.environ["TANDEM_WINDOW_TEST"]=="isolated"
        assert os.environ["DBUS_SESSION_BUS_ADDRESS"]==os.environ["DBUS_SYSTEM_BUS_ADDRESS"]
        subprocess.run(["dbus-send","--session","--print-reply","--dest=org.freedesktop.login1",
                        "/session","org.tandem.Test.SetState","string:"+mode],
                       check=True,stdout=subprocess.DEVNULL,timeout=4)
        time.sleep(.8)

    text = "明天早上九点提醒我交报销单"
    login_state("unknown")
    request(text)
    state("无法确认本机登录状态")
    assert not find("reminder-confirm")
    dismiss()
    login_state("active")
    request("明天提醒我交报销单")
    assert not find("reminder-confirm")
    assert find("local-assistant-hint") and not find("task-authorize")
    dismiss()
    request(text)
    state("确认后")
    assert find("reminder-content")[1] == "交报销单"
    when = find("reminder-time")[1]
    assert str(date.today()+timedelta(days=1)) in when and "09:00" in when
    capture("reminder-01-draft")
    dismiss()
    request(text)
    state("确认后")
    sleep_fixture(True)
    try:
        wait(lambda: not run()["panel"] and not find("reminder-confirm"))
    finally:
        sleep_fixture(False)
    time.sleep(.8)
    request("查看上次提醒")
    assert not find("reminder-confirm") and "没有" in find("local-assistant-hint")[1]
    dismiss()
    request(text)
    state("确认后")
    tap("reminder-confirm")
    state("已保存")
    assert not find("reminder-confirm")
    capture("reminder-02-saved")
    stop()
    start()
    request("撤销上次提醒")
    state("移除这条提醒")
    assert find("reminder-time")[1] == when and find("reminder-content")[1] == "交报销单"
    capture("reminder-03-undo")
    tap("reminder-confirm")
    state("已撤销")
    dismiss()
    request(text)
    state("确认后")
    tap("reminder-confirm")
    state("已保存")
    tap("reminder-open")
    wait(lambda: run()["widgets"] and find("widgetReminderAt-0"))
    assert find("widgetReminderAt-0")[1] == "09:00" and not find("widgetReminderAt-1")
    capture("reminder-04-calendar")
    if os.environ.get("TANDEM_TEST_CALENDAR_FILE") == "1":
        from task_calendar_file import check_calendar_file
        check_calendar_file(run, tap, find, wait, capture, start, stop, sleep_fixture, home, request, when)
    tap("widgetReminderDone-0")
    tap("widgetReminderDone-0")
    dismiss()
    request("撤销上次提醒")
    state("已被修改")
    assert not find("reminder-confirm") and not find("reminder-request-undo")
    capture("reminder-05-taken")
    dismiss()
    print("PASS calendar proposal, cancellation, desktop restart, undo, deep link and manual takeover", flush=True)
