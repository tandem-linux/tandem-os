"""Local checklist and paired-output regression for the isolated task-center fixture."""


def check_outputs(run, tap, find, wait, search, start, stop, capture):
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
    restart()
    wait(lambda: find("撤销手记和清单"))
    assert find("task-open-note") and find("task-open-list")
    tap("task-undo")
    wait(lambda: find("已撤销手记和清单"), 15)
    assert not find("task-undo") and paired not in generated()
    tap("task-finish")
    print("PASS paired save, history selection, reopened checklist and paired undo after restart", flush=True)
