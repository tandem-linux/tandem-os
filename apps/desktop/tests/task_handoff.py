"""Exercise a multi-application plan on a private Wayland desktop with real ACI."""
import json
from pathlib import Path
import subprocess
import sys


def check_handoff(run, tap, find, wait, capture, start, stop, inbox):
    provider = Path(__file__).resolve().parents[3]/"services/aci/sdk/python/inbox.py"

    def rows():
        if not (inbox/"inbox.sqlite3").is_file():
            return []
        result = subprocess.check_output([sys.executable, "-IB", provider, "list", inbox, "--all"],
                                         text=True, timeout=8)
        return [json.loads(line) for line in result.splitlines()]

    def assistant():
        run("key", key=75, mod=0x06000000)
        wait(lambda: find("local-assistant-input"))

    def request(example, expected):
        assistant()
        tap("local-task-"+example)
        assert find("local-assistant-input")[1] == expected
        tap("local-assistant-submit")

    def choose_inbox_plan(text):
        assistant()
        tap("local-task-plan")
        assert find("local-assistant-input")[1] == text
        assert not find("local-goal-inbox") and not find("task-authorize")
        tap("local-assistant-submit")
        wait(lambda: find("local-goal-question") and find("local-goal-inbox"))
        assert run()["panel"] == "assistant" and not rows()
        assert not any(find(name) for name in ("task-authorize", "task-item-0", "task-save",
                                               "inbox-create", "inbox-undo"))
        capture("goal-current" if "未完成项" in text else "goal-search")
        tap("local-goal-inbox")

    def check_inbox_draft():
        wait(lambda: find("inbox-create"))
        assert "02.png" in find("inbox-item-0")[1] and "01.png" in find("inbox-item-1")[1]
        assert not find("inbox-item-2") and not find("task-authorize") and not rows()

    def resume():
        request("resume", "继续上次任务")
        wait(lambda: find("task-review-inbox"))
        assert find("task-open-list") and find("task-open-note")
        assert not find("task-authorize") and not find("inbox-create")

    def read():
        wait(lambda: find("task-authorize"))
        assert not find("task-item-0") and not rows()
        tap("task-authorize")
        wait(lambda: find("task-item-0"), 15)
        assert find("task-item-1") and not find("task-item-2")
        tap("task-preview")
        wait(lambda: find("task-save"))

    assistant()
    assert not find("local-task-resume")
    run("text", text="把当前清单的未完成项加入本机待办")
    tap("local-assistant-submit")
    wait(lambda: "请先打开" in find("local-assistant-hint")[1])
    assert not find("inbox-create")
    tap("local-assistant-close")
    choose_inbox_plan("把差旅报销截图加入本机待办")
    wait(lambda: find("task-authorize"))
    assert find("允许本次查找") and not find("允许本次读取")
    assert not find("task-item-0") and not find("task-save") and not rows()
    tap("task-cancel")
    wait(lambda: not run()["panel"])
    request("inbox", "找出差旅报销截图，整理成手记和核对清单，再把未完成项加入本机待办")
    assert find("允许本次查找")
    capture("handoff-plan")
    read()
    assert find("确认保存手记和清单")
    # The inspector returns at most 48 characters per text item. Verify
    # both filenames against the individual rows in the independent preview.
    assert "02.png" in find("task-body")[1]
    tap("task-output-note")
    assert find("确认保存手记")
    tap("task-output-both")
    capture("handoff-draft")
    tap("task-save")
    wait(lambda: find("task-review-inbox"), 15)
    assert not rows() and not find("inbox-create")
    capture("handoff-receipt")
    tap("task-review-inbox")
    check_inbox_draft()
    capture("handoff-review")
    tap("inbox-close")
    assert not rows()
    assert run()["space"] == 0 and run()["active"].startswith("generated:")
    tap("status-overview")
    tap("add-space")
    wait(lambda: run()["space"] == 1)
    if run()["panel"] == "overview":
        run("key", key=0x01000000)
    wait(lambda: not run()["panel"])
    resume()
    tap("task-review-inbox")
    assert run()["space"] == 1 and run()["panel"] == "taskCenter" and not rows()
    assert "清单所在" in run()["toast"] and not find("inbox-create")
    tap("task-close")
    run("key", key=0x01000012, mod=0x0C000000)
    wait(lambda: run()["space"] == 0)
    print("PASS another workspace cannot be entered by reviewing an Inbox receipt", flush=True)
    stop()
    start()
    tap("task-center-launch")
    tap("task-continue")
    assert find("task-review-inbox") and not find("inbox-create") and not rows()
    tap("task-close")
    resume()
    assert not rows()
    capture("handoff-resumed")
    tap("task-review-inbox")
    check_inbox_draft()
    tap("inbox-close")
    current = run()["active"]
    assert current.startswith("generated:")
    choose_inbox_plan("把未完成项加入本机待办")
    check_inbox_draft()
    assert run()["active"] == current
    print("PASS Inbox plans require an explicit choice and separate image or checklist approval", flush=True)
    tap("inbox-create")
    wait(lambda: find("已创建 2 项待办"))
    row, = rows()
    assert row["status"] == "created" and row["count"] == 2
    assert all("/" not in label and "报销" not in label for label in row["items"])
    tap("inbox-close")
    request("inbox", "把当前清单的未完成项加入本机待办")
    wait(lambda: find("inbox-undo"))
    assert not find("inbox-create") and rows() == [row]
    tap("inbox-undo")
    wait(lambda: find("待办已归档"))
    tap("inbox-close")
    resume()
    tap("task-review-inbox")
    wait(lambda: find("待办已归档"))
    assert not find("inbox-create")
    tap("inbox-close")
    resume()
    tap("task-undo")
    wait(lambda: find("已撤销手记和清单"))
    tap("task-finish")
    archived, = rows()
    assert archived["status"] == "undone" and archived["op_id"] == row["op_id"]
    print("PASS handoff plan, independent confirmation, restart, current list, original ID and reverse actions", flush=True)
