"""Local checklist and paired-output regression for the isolated task-center fixture."""
import json
from pathlib import Path
import subprocess
import sys


def check_outputs(run, tap, find, wait, search, start, stop, capture, inbox=None):
    def provider(action, *extra, data=None):
        app = Path(__file__).resolve().parents[3]/"services/aci/sdk/python/inbox.py"
        lines = subprocess.check_output([sys.executable, "-IB", app, action, inbox, *extra],
                                        input=json.dumps(data), text=True, timeout=8).splitlines()
        return [json.loads(line) for line in lines]

    def title(text):
        tap("task-title")
        run("key", key=65, mod=0x04000000)  # Ctrl+A in the real title editor.
        run("text", text=text)
        assert find("task-title")[1] == text

    def generated():
        return {row[0] for row in run()["frames"] if row[0].startswith("generated:")}

    def restart():
        stop()
        start()
        tap("task-center-launch")

    before = generated()
    search("找出差旅报销截图，整理成核对清单")
    wait(lambda: find("task-item-1"), 18)
    assert "预览清单" in find("task-preview")[1]
    tap("task-item-0")
    tap("task-preview")
    assert "01.png" in find("task-body")[1] and "02.png" not in find("task-body")[1]
    tap("task-output-note")
    assert "报销" in find("task-body")[1]
    title("本地核对凭证")
    tap("task-output-list")
    assert find("task-title")[1] == "本地核对凭证" and find("确认保存清单")
    tap("task-save")
    wait(lambda: find("task-open-list"), 15)
    assert find("撤销清单") and not find("task-open-note") and generated() == before
    tap("task-open-list")
    wait(lambda: find("wishCheck_task_0"))
    window = run()["active"]
    assert window.startswith("generated:") and window not in before
    assert "01.png" in find("wishCheck_task_0")[1] and not find("wishCheck_task_1")
    if inbox:
        tap("wish-inbox")
        wait(lambda: find("inbox-create"))
        assert find("inbox-title")[1] == "本地核对凭证"
        assert "01.png" in find("inbox-item-0")[1] and not find("inbox-item-1")
        assert provider("list", "--all") == []
        tap("inbox-close")
        tap("wish-inbox")
        wait(lambda: find("inbox-create"))
        assert provider("list", "--all") == []
        tap("inbox-create")
        wait(lambda: find("inbox-undo"))
        row, = provider("list")
        assert row["status"] == "created" and row["count"] == 1 and "01.png" in row["items"][0]
        provider("edit", row["op_id"], "--if-version", "1",
                 data={"title": "手动接管", "items": ["自行核实票据"]})
        tap("inbox-undo")
        wait(lambda: find("待办已修改，无法撤销"))
        assert not find("inbox-undo") and provider("list")[0]["title"] == "手动接管"
        tap("inbox-close")
        print("PASS private Inbox preview, cancel, persisted write and refusal after external edit", flush=True)
    tap("wishCheck_task_0")
    wait(lambda: find("1 / 1 项已完成"))
    capture("local-list")
    restart()
    wait(lambda: find("已修改 · 保留清单"))
    assert not find("task-undo") and not find("task-open-note")
    tap("task-open-list")
    wait(lambda: run()["active"] == window and find("1 / 1 项已完成"))
    tap(window+"-close")
    wait(lambda: generated() == before)
    print("PASS list-only selection, output switch, local editing and persisted takeover", flush=True)

    tap("task-center-launch")
    tap("task-example-both")
    assert find("task-prompt")[1] == "找出差旅报销截图，整理成手记和核对清单"
    tap("task-submit")
    tap("task-authorize")
    wait(lambda: find("task-item-1"), 18)
    tap("task-preview")
    assert find("确认保存手记和清单")
    title("差旅凭证双份核对")
    capture("paired-draft")
    tap("task-save")
    wait(lambda: find("task-open-note") and find("task-open-list"), 15)
    assert find("撤销手记和清单") and generated() == before
    capture("paired-receipt")
    tap("task-history")
    tap("task-history-search")
    run("text",text="没有匹配的请求")
    wait(lambda: find("没有匹配的保存记录") and not find("task-history-entry-0"))
    run("key",key=65,mod=0x04000000)
    run("text",text="本地 核对")
    wait(lambda: find("task-history-entry-0") and not find("task-history-entry-1"))
    capture("receipt-search")
    run("key",key=0x01000004)
    wait(lambda: find("task-receipt-title") and find("task-receipt-title")[1]=="本地核对凭证")
    tap("task-history")
    assert not find("task-history-search")[1] and find("task-history-entry-1")
    tap("task-history-entry-1")
    assert find("已修改 · 保留清单") and not find("task-undo")
    tap("task-history")
    tap("task-history-entry-0")
    assert find("task-open-note") and find("task-open-list")
    tap("task-open-list")
    wait(lambda: find("wishCheck_task_1"))
    paired = run()["active"]
    assert paired.startswith("generated:") and paired != window
    assert "02.png" in find("wishCheck_task_0")[1] and "01.png" in find("wishCheck_task_1")[1]
    if inbox:
        tap("wish-inbox")
        wait(lambda: find("inbox-create"))
        assert "02.png" in find("inbox-item-0")[1] and "01.png" in find("inbox-item-1")[1]
        capture("inbox-preview")
        tap("inbox-create")
        wait(lambda: find("已创建 2 项待办"))
        rows = provider("list")
        assert len(rows) == 2
        assert all("报销" not in text and "/" not in text for text in rows[1]["items"])
        capture("inbox-created")
    restart()
    wait(lambda: find("撤销手记和清单"))
    assert find("task-open-note") and find("task-open-list")
    if inbox:
        tap("task-open-list")
        tap("wish-inbox")
        wait(lambda: find("inbox-undo"))
        assert not find("inbox-create")
        tap("inbox-undo")
        wait(lambda: find("待办已归档"))
        tap("inbox-recheck")
        wait(lambda: find("待办已归档"))
        assert not find("inbox-create") and not find("inbox-undo")
        assert [r["status"] for r in provider("list", "--all")] == ["changed", "undone"]
        tap("inbox-close")
        tap("task-center-launch")
        wait(lambda: find("撤销手记和清单"))
        print("PASS separate app recovery, verified reverse action, local originals still undoable", flush=True)
    tap("task-undo")
    wait(lambda: find("已撤销手记和清单"), 15)
    assert not find("task-undo") and paired not in generated()
    tap("task-finish")
    print("PASS paired save, history selection, reopened checklist and paired undo after restart", flush=True)

    if inbox:
        search("找出差旅报销截图，整理成清单")
        tap("task-preview")
        tap("task-save")
        tap("task-open-list")
        tap("wishCheck_task_0")
        tap("wish-inbox")
        wait(lambda: find("inbox-create"))
        assert "01.png" in find("inbox-item-0")[1] and not find("inbox-item-1")
        tap("inbox-close")
        tap("wishCheck_task_1")
        tap("wish-inbox")
        wait(lambda: find("没有未勾选的项目"))
        assert not find("inbox-create") and len(provider("list", "--all")) == 2
        tap("inbox-close")
        print("PASS checked rows excluded and empty handoff cannot be committed", flush=True)
