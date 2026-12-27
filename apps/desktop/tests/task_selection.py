"""File-window handoff for the isolated task-center.py fixture, in either index mode."""

import os
import shutil


def check_selection(run, tap, find, wait, home):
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
    preview_only("01.png")
    tap("task-close")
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
