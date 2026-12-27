"""File-window handoff for the isolated task-center.py fixture, in either index mode."""

import os
import shutil


def check_selection(run, tap, find, wait, home):
    def assistant():
        run("key", key=75, mod=0x06000000)
        wait(lambda: find("local-assistant-input"))

    def type_request(text):
        tap("local-assistant-input")
        run("key", key=65, mod=0x04000000)
        run("text", text=text)
        tap("local-assistant-submit")

    def preview_only(name, entry="fm-task"):
        tap(name)
        wait(lambda: run()["files"]["selected"] == [str(home / name)])
        assert find("fm-task")[1] == "整理选图"
        if entry != "fm-task":
            tap("fm-more")
        tap(entry)
        assert find("task-prompt")[1] == "把选中的图片按日期整理成手记"
        tap("task-submit")
        assert not find("task-item-0")
        tap("task-authorize")
        wait(lambda: find("task-item-0"), 18)
        assert not find("task-item-1")
        tap("task-thumbnail-0")
        tap("task-check-picture")
        assert find("选取此图")
        tap("task-check-picture")
        tap("task-list")
        tap("task-preview")
        body = find("task-body")[1]
        assert name in body and body.count(".png") == 1, body

    wait(lambda: find("01.png") and not run()["files"]["reading"])
    assistant()
    type_request("把选中的图片整理成核对清单")
    assert run()["panel"] == "assistant" and not find("task-authorize")
    assert "请先" in find("local-assistant-hint")[1]
    type_request("找出差旅报销截图，整理成清单后删除原图")
    assert run()["panel"] == "assistant" and not find("task-authorize")
    tap("local-task-both")
    assert find("local-assistant-input")[1] == "找出差旅报销截图，整理成手记和核对清单"
    run("key", key=0x01000004)  # Enter submits only the intent.
    wait(lambda: find("允许本次查找"))
    assert not find("task-item-0") and not find("task-save")
    tap("task-authorize")
    wait(lambda: find("task-item-1"), 15)
    assert find("预览手记和清单")
    tap("task-close")
    print("PASS assistant rejects missing selection and deletion, transfers paired intent before consent", flush=True)
    preview_only("01.png")
    tap("task-close")
    assistant()
    tap("local-task-selected")
    tap("local-assistant-submit")
    wait(lambda: find("允许本次读取"))
    assert not find("task-item-0") and not find("允许本次查找")
    tap("task-authorize")
    wait(lambda: find("task-item-0"), 15)
    assert not find("task-item-1") and find("预览清单")
    tap("task-preview")
    assert "01.png" in find("task-body")[1] and "02.png" not in find("task-body")[1]
    tap("task-close")
    print("PASS assistant uses only the original selection, no broad search", flush=True)
    assistant()
    if find("local-task-inbox"):
        tap("local-task-inbox")
        assert find("local-assistant-input")[1] == "把选中的图片整理成手记和核对清单，再把未完成项加入本机待办"
        tap("local-assistant-submit")
        wait(lambda: find("允许本次读取"))
        assert not find("允许本次查找")
        tap("task-authorize")
        wait(lambda: find("task-item-0"), 15)
        assert not find("task-item-1")
        tap("task-preview")
        assert "01.png" in find("task-body")[1] and "02.png" not in find("task-body")[1]
        tap("task-output-note")
        tap("task-save")
        wait(lambda: find("task-open-note"))
        assert not find("task-review-inbox") and not find("task-open-list")
        tap("task-undo")
        wait(lambda: find("已移入废纸篓"))
        tap("task-finish")
        print("PASS selection handoff stays scoped; note-only switch removes the Inbox step", flush=True)
    else:
        tap("local-assistant-close")
    tap("fm-search")
    run("text", text="差旅报销")
    wait(lambda: run()["files"]["shown"] == 3 and not run()["files"]["reading"])
    tap("fm-task")
    assert find("task-prompt")[1] == "差旅报销"
    tap("task-submit")
    tap("task-authorize")
    tap("task-thumbnail-0")
    assert find(str(home / "02.png"))
    tap("task-next")
    assert find(str(home / "01.png"))
    tap("task-list")
    assert not find("task-preview")
    tap("task-close")
    preview_only("02.png")
    tap("task-close")

    # Ordinary folder rows do not come from indexd. Bind at selection and
    # verify even a replacement with identical contents, size and mtime.
    tap("fm-side-home")
    wait(lambda: run()["files"]["folder"] == str(home) and not run()["files"]["reading"])
    preview_only("03.png", "fm-action-task-selection")
    replacement = home.parent / "selection-replacement.png"
    shutil.copy2(home / "03.png", replacement)
    os.replace(replacement, home / "03.png")
    wait(lambda: not run()["panel"])
    assert not find("task-save") and find("fm-task")[1] == "任务中心"
    tap("fm-side-recent")
    wait(lambda: run()["files"]["folder"] == "@recent" and not run()["files"]["reading"])
    print("PASS file query, selected index and folder rows, replacement closes bound draft", flush=True)
