"""File-window handoff for the isolated task-center.py fixture, in either index mode."""

import os
import shutil


def check_manual_selection(run, tap, find, wait, home, capture):
    """Run before the fixture first configures its index. Leave no saved task."""
    tap("fm-cancel")
    tap("fm-side-home")
    wait(lambda: find("01.png") and not run()["files"]["reading"])
    assert not run()["files"]["indexRoot"]
    for name in ("差旅报销.txt", "差旅报销.png"):  # Text and symlink
        tap(name)
        wait(lambda: run()["files"]["selected"] == [str(home/name)])
        assert not run()["files"]["taskRefs"]
    tap("fm-search")
    run("text", text="01.png")
    wait(lambda: run()["files"]["shown"] == 1 and not run()["files"]["reading"])
    tap("fm-entry-0-01.png")
    assert run()["files"]["selected"] == [str(home/"01.png")]
    assert not run()["files"]["taskRefs"]
    tap("fm-side-home")
    wait(lambda: find("02.png") and not run()["files"]["reading"])
    tap("01.png")
    wait(lambda: run()["files"]["taskRefs"] == 1)
    run("key", key=75, mod=0x06000000)
    wait(lambda: find("local-task-both"))
    tap("local-task-both")
    assert find("local-assistant-input")[1] == "把选中的图片整理成手记和核对清单"
    tap("local-assistant-submit")
    wait(lambda: find("允许本次读取"))
    assert not find("允许本次查找") and "不建立索引" in find("task-grant-detail")[1]
    assert not find("task-item-0") and not find("task-save")
    tap("task-close")
    wait(lambda: not run()["panel"] and run()["files"]["taskRefs"] == 1)
    tap("fm-task")
    tap("task-submit")
    wait(lambda: find("允许本次读取"))
    assert "不建立索引" in find("task-grant-detail")[1]
    assert not find("task-item-0") and not find("task-save")
    capture("manual-approval")
    tap("task-authorize")
    wait(lambda: find("task-item-0"), 15)
    assert not find("task-item-1")
    tap("task-thumbnail-0")
    assert find(str(home/"01.png"))
    tap("task-list")
    tap("task-preview")
    assert find("task-body")[1].count(".png") == 1 and "01.png" in find("task-body")[1]
    capture("manual-draft")
    # Neither a filename nor identical bytes, size and mtime should give a
    # replacement file the original selection's in-memory read permission.
    replacement = home.parent / "manual-replacement.png"
    shutil.copy2(home / "01.png", replacement)
    os.replace(replacement, home / "01.png")
    if find("task-save"):
        tap("task-save")
    wait(lambda: not find("task-save"))
    assert not find("task-open-list") and not find("task-open-note")
    # The file monitor can dismiss a stale selection as soon as replacement
    # is observed. Do not click a panel that may be closing asynchronously.
    wait(lambda: not run()["panel"])
    assert not run()["files"]["indexRoot"]
    tap("fm-side-home")
    tap("fm-index")
    wait(lambda: run()["files"]["overlay"] == "index")
    print("PASS manual images only from a plain home folder, no index or search expansion, replacement refused", flush=True)


def check_selection(run, tap, find, wait, home, capture):
    def assistant():
        run("key", key=75, mod=0x06000000)
        wait(lambda: find("local-assistant-input"))

    def edit_request(text):
        tap("local-assistant-input")
        run("key", key=65, mod=0x04000000)
        if text:
            run("text", text=text)
        else:
            run("key", key=0x01000003)  # Backspace removes the selected request.

    def type_request(text):
        edit_request(text)
        tap("local-assistant-submit")

    def choose_selection_plan():
        assistant()
        inbox_available = bool(find("local-task-inbox"))
        plans = ("note", "list", "both", "inbox")

        def check_question(visible):
            wait(lambda: bool(find("local-goal-question")) == visible)
            state = run()
            assert state["panel"] == "assistant" and state["files"]["selected"] == [str(home / "01.png")]
            assert bool(find("local-goal-back")) == visible
            for name in plans:
                assert bool(find("local-goal-"+name)) == (visible and (name != "inbox" or inbox_available)), name
            assert not any(find(name) for name in ("task-authorize", "task-item-0", "task-save", "inbox-create"))

        prompt = "帮我整理一下"
        tap("local-task-plan")
        assert find("local-assistant-input")[1] == prompt
        assert not find("local-goal-question")
        tap("local-assistant-submit")
        check_question(True)
        run("key", key=0x01000004)
        check_question(True)
        capture("goal-selection")
        edit_request("")
        check_question(False)
        assert find("local-assistant-input")[1] == ""
        type_request(prompt)
        check_question(True)
        tap("local-goal-back")
        check_question(False)
        type_request(prompt)
        check_question(True)
        if inbox_available:
            x, y = find("local-goal-inbox")[2:4]
            tap("local-goal-inbox")
            wait(lambda: find("task-authorize"))
            # Repeating the click on the same spot must not grant a read.
            for op in ("move", "press", "release"):
                run(op, x=x, y=y)
            assert find("task-authorize") and not find("task-item-0")
            tap("task-cancel")
            wait(lambda: not run()["panel"])
            assistant()
            type_request("把选中的图片交给 net.example.Absent")
            wait(lambda: "未找到可用的清单应用" in find("local-assistant-hint")[1])
            assert not find("task-authorize") and not find("local-goal-question")
            assert not find("inbox-create") and run()["panel"] == "assistant"
            tap("local-task-apps")
            assert find("local-assistant-input")[1] == "把选中的图片交给清单应用"
            tap("local-assistant-submit")
            markdown = "local-goal-app-org.tandem.Markdown"
            wait(lambda: find(markdown) and find("local-goal-app-org.example.Inbox"))
            assert not find("task-item-0") and not find("task-authorize")
            capture("goal-selection-apps")
            tap(markdown)
            wait(lambda: find("允许本次读取"))
            assert "Markdown 清单" in find("task-grant-detail")[1]
            assert not find("允许本次查找")
            tap("task-authorize")
            wait(lambda: find("task-item-0"), 15)
            assert not find("task-item-1") and find("预览清单")
            tap("task-preview")
            wait(lambda: find("task-save"))
            assert "Markdown 清单" in find("task-save-detail")[1]
            assert "01.png" in find("task-body")[1] and "02.png" not in find("task-body")[1]
            tap("task-close")
            wait(lambda: not run()["panel"])
            assert run()["files"]["selected"] == [str(home / "01.png")]
            print("PASS unavailable destination blocked and live application choice scoped to one selected image", flush=True)
            assistant()
            type_request(prompt)
            check_question(True)
        tap("local-goal-list")

    def check_selected_list():
        wait(lambda: find("允许本次读取"))
        assert find("task-authorize") and not find("允许本次查找")
        assert not find("task-item-0") and not find("task-save")
        tap("task-authorize")
        wait(lambda: find("task-item-0"), 15)
        assert not find("task-item-1") and find("预览清单")
        tap("task-preview")
        body = find("task-body")[1]
        assert "01.png" in body and "02.png" not in body, body
        tap("task-close")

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
    tap("local-task-both")
    assert find("local-assistant-input")[1] == "把选中的图片整理成手记和核对清单"
    tap("local-assistant-submit")
    wait(lambda: find("允许本次读取"))
    assert not find("允许本次查找") and not find("task-item-0")
    tap("task-authorize")
    wait(lambda: find("task-item-0"), 15)
    assert not find("task-item-1") and find("预览手记和清单")
    tap("task-close")
    print("PASS paired note and checklist suggestion stays with selected image even with an index", flush=True)
    choose_selection_plan()
    check_selected_list()
    print("PASS assistant offers selection plans, cancels on edit or back, requires separate read approval", flush=True)
    assistant()
    tap("local-task-selected")
    tap("local-assistant-submit")
    check_selected_list()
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
    # Lose a bound selection while the plan is still on screen. An identical
    # replacement is not a grant to read that file or search a wider scope.
    tap("fm-side-recent")
    wait(lambda: run()["files"]["folder"] == "@recent" and not run()["files"]["reading"])
    tap("fm-side-home")
    wait(lambda: run()["files"]["folder"] == str(home) and not run()["files"]["reading"])
    tap("03.png")
    wait(lambda: find("fm-task")[1] == "整理选图")
    assistant()
    type_request("整理这些图片")
    wait(lambda: find("local-goal-note"))
    shutil.copy2(home / "03.png", replacement)
    os.replace(replacement, home / "03.png")
    wait(lambda: not find("local-goal-note"))
    assert not find("task-authorize") and not find("task-item-0") and not find("task-save")
    if run()["panel"] == "assistant":
        type_request("整理这些图片")
        assert not find("local-goal-note") and not find("task-authorize")
        tap("local-assistant-close")
    print("PASS a same-name replacement invalidates the plan before selection approval", flush=True)
    tap("fm-side-recent")
    wait(lambda: run()["files"]["folder"] == "@recent" and not run()["files"]["reading"])
    print("PASS file query, selected index and folder rows, replacement closes bound draft", flush=True)
