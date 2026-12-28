"""Selected note lines to a local task receipt, then an independently approved Markdown copy."""
import os
import subprocess
from task_handoff import markdown_bytes


def check_notes(run, tap, find, wait, capture, start, stop, sleep_fixture, home):
    assert os.environ["TANDEM_WINDOW_TEST"] == "isolated"
    assert os.environ["DBUS_SESSION_BUS_ADDRESS"] == os.environ["DBUS_SYSTEM_BUS_ADDRESS"]
    subprocess.run(["dbus-send", "--session", "--print-reply", "--dest=org.freedesktop.login1",
                    "/session", "org.tandem.Test.SetState", "string:active"],
                   check=True, stdout=subprocess.DEVNULL, timeout=4)
    directory = home/"Documents/Tandem"
    text = "保留在手记\n  确认车票  \n\n联系酒店\n确认车票"
    items = ["确认车票", "联系酒店", "确认车票"]
    title = "手记清单 · "+items[0]
    command = "把手记选中的文字交给 Markdown 清单"
    target = "org.tandem.Markdown"

    def assistant():
        run("key", key=75, mod=0x06000000)
        wait(lambda: find("local-assistant-input"))

    def select():
        tap("noteBody")
        run("key", key=0x01000010, mod=0x04000000)  # Ctrl+Home
        run("key", key=0x01000015)  # Down
        run("key", key=0x01000011, mod=0x06000000)  # Ctrl+Shift+End
        assistant()
        assert find("local-task-note-list")
        assert not find("local-task-resume") and not directory.exists()

    def resume():
        assistant()
        tap("local-task-resume")
        tap("local-assistant-submit")
        wait(lambda: find("task-review-inbox"))
        assert find("task-review-inbox")[1] == "核对 Markdown"
        assert find("task-receipt-title")[1] == title and not find("inbox-create")

    tap("dock-notes")
    tap("menu-file")
    tap("新建手记")
    wait(lambda: run()["focus"] == "noteTitle")
    run("text", text="内部会议纪要")
    run("key", key=0x01000004)
    run("text", text=text)
    assert find("noteBody")[1] == text
    assistant()
    run("text", text="把手记选中的文字整理成清单")
    tap("local-assistant-submit")
    assert not find("local-goal-list") and not find("note-list-read")
    assert "选中" in find("local-assistant-hint")[1]
    tap("local-assistant-close")

    for mode in ("cancel", "suspend", "save"):
        select()
        if mode == "save":
            run("text", text=command)
            choice = "local-goal-app-"+target
        else:
            tap("local-task-note-list")
            choice = "local-goal-list"
        tap("local-assistant-submit")
        tap(choice)
        wait(lambda: find("note-list-read"))
        assert not find("note-list-items") and not find("note-list-save") and not find("inbox-create")
        if mode == "cancel":
            run("key", key=87, mod=0x04000000)  # Ctrl+W closes only this review.
            wait(lambda: not run()["panel"] and run()["active"] == "notes")
            continue
        capture("note-list-read")
        tap("note-list-read")
        wait(lambda: find("note-list-save"), 15)
        assert find("note-list-heading")[1] == title
        assert find("note-list-items")[1] == "\n".join("□  "+item for item in items)
        assert not directory.exists() and not find("inbox-create")
        if mode == "suspend":
            sleep_fixture(True)
            try:
                wait(lambda: not find("note-list-save"))
            finally:
                sleep_fixture(False)
            if run()["panel"]:
                tap("local-assistant-close")
            continue
        capture("note-list-review")
        tap("note-list-save")
    wait(lambda: find("task-review-inbox"), 15)
    assert find("task-open-list") and not find("task-open-note") and not find("inbox-create")
    assert find("noteBody")[1] == text and not directory.exists()
    stop()
    start()
    resume()
    assert not directory.exists() and not find("note-list-read")
    tap("task-review-inbox")
    wait(lambda: find("inbox-create"))
    assert target in find("inbox-app")[1] and find("inbox-title")[1] == title
    assert [find("inbox-item-"+str(i))[1] for i in range(3)] == items
    assert not find("inbox-item-3") and not directory.exists()
    capture("note-list-handoff")
    tap("inbox-create")
    wait(lambda: find("inbox-undo"))
    path, = directory.glob("*.md")
    assert path.read_bytes() == markdown_bytes(title, items)
    tap("inbox-close")
    resume()
    tap("task-review-inbox")
    wait(lambda: find("inbox-undo"))
    assert not find("inbox-create") and list(directory.glob("*.md")) == [path]
    tap("inbox-undo")
    wait(lambda: not path.exists())
    archived = directory/"archive"/path.name
    assert archived.read_bytes() == markdown_bytes(title, items)
    tap("inbox-close")
    resume()
    tap("task-undo")
    wait(lambda: find("清单已归档"))
    assert not find("task-open-list") and not find("task-review-inbox")
    assert archived.read_bytes() == markdown_bytes(title, items)
    tap("task-finish")
    tap("dock-notes")
    wait(lambda: run()["active"] == "notes" and find("noteBody")[1] == text)
    print("PASS scoped note read, cancel and suspend, list receipt, restart, Markdown approval and both undos",
          flush=True)
