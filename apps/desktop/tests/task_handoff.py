"""Exercise a multi-application plan on a private Wayland desktop with real ACI."""
import json
import os
from pathlib import Path
import string
import subprocess
import sys
from task_review_copy import APP_ID, check_review_copy


def markdown_bytes(title, items):
    """Expected UTF-8 bytes from the visible approval, independent of the provider."""
    entities = {"&": "&amp;", "<": "&lt;", ">": "&gt;"}

    def escape(text):
        return "".join(entities.get(c, "\\"+c if c in string.punctuation else c) for c in text)

    return ("# "+escape(title)+"\n\n"+"".join("- [ ] "+escape(item)+"\n" for item in items)).encode()


def check_handoff(run, tap, find, wait, capture, start, stop, inbox):
    provider = Path(__file__).resolve().parents[3]/"services/aci/sdk/python/inbox.py"
    # task-center.py uses its disposable Pictures directory as the guest HOME.
    markdown = inbox.parents[1]/"Pictures/Documents/Tandem"
    inbox_id, markdown_id = "org.example.Inbox", "org.tandem.Markdown"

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

    def choose_markdown(text, screenshot, existing):
        target = "local-goal-app-"+markdown_id
        files = set(markdown.glob("*.md"))
        assistant()
        run("text", text=text)
        assert find("local-assistant-input")[1] == text
        tap("local-assistant-submit")
        wait(lambda: find("local-goal-question") and find(target))
        assert run()["panel"] == "assistant"
        assert not any(find(name) for name in ("task-authorize", "task-save", "inbox-create", "inbox-undo"))
        assert rows() == list(existing) and set(markdown.glob("*.md")) == files
        capture(screenshot)
        tap(target)

    def check_inbox_draft(existing=()):
        wait(lambda: find("inbox-create"))
        assert "02.png" in find("inbox-item-0")[1] and "01.png" in find("inbox-item-1")[1]
        assert not find("inbox-item-2") and not find("task-authorize") and rows() == list(existing)
        return find("inbox-title")[1], [find("inbox-item-"+str(i))[1] for i in range(2)]

    def switch(target, screenshot=False):
        tap("inbox-switch")
        wait(lambda: find("inbox-target-"+inbox_id) and find("inbox-target-"+markdown_id))
        assert not find("inbox-create") and not find("inbox-undo")
        for ident in (inbox_id, markdown_id):
            assert "仅可核对副本状态" in find("inbox-target-"+ident)[1]
        if target == APP_ID:
            assert "可核对副本内容" in find("inbox-target-"+target)[1]
        if screenshot:
            capture("handoff-targets")
        tap("inbox-target-"+target)
        wait(lambda: (header := find("inbox-app")) and target in header[1])

    def markdown_draft(existing):
        preview = check_inbox_draft(existing)
        assert markdown_id in find("inbox-app")[1] and not find("inbox-undo")
        assert not find("inbox-reveal")
        assert find("inbox-path")[1].startswith((str(markdown)+"/")[:48])
        return preview

    def create_markdown(preview, existing=(), previous=()):
        assert set(markdown.glob("*.md")) == set(previous)
        assert markdown_draft(existing) == preview
        shown = find("inbox-path")[1]
        tap("inbox-create")
        wait(lambda: find("inbox-undo") and find("已创建 Markdown 清单"))
        path, = set(markdown.glob("*.md")) - set(previous)
        assert str(path)[:48] == shown  # The inspector truncates text at 48 characters.
        assert path.resolve() == path and path.stat().st_nlink == 1
        assert path.read_bytes() == markdown_bytes(*preview)
        assert rows() == list(existing)
        return path

    def show_file(path, name):
        before = path.stat()
        tap("inbox-reveal")
        wait(lambda: run()["active"] == "files" and run()["files"]["located"] == str(path))
        state = run()["files"]
        assert state["folder"] == str(path.parent) and not state["selected"]
        assert not state["taskRefs"] and not state["renameRefs"]
        assert not run()["panel"] and not state["overlay"]
        assert (path.stat().st_ino, path.stat().st_mtime_ns) == (before.st_ino, before.st_mtime_ns)
        capture("handoff-reveal-"+name)
        resume()
        tap("task-review-inbox")
        wait(lambda: find("inbox-app"))

    def markdown_roundtrip():
        preview = check_inbox_draft()
        assert not markdown.exists()
        switch(markdown_id, screenshot=True)
        assert check_inbox_draft() == preview and not markdown.exists()
        capture("handoff-markdown-review")
        tap("inbox-close")
        assert not markdown.exists() and not rows()
        tap("wish-inbox")
        assert check_inbox_draft() == preview and inbox_id in find("inbox-app")[1]
        switch(markdown_id)
        path = create_markdown(preview)
        capture("handoff-markdown-created")
        stat = path.stat()
        show_file(path, "created")
        assert check_inbox_draft() == preview
        switch(markdown_id)
        wait(lambda: find("inbox-undo") and find("已创建 Markdown 清单"))
        assert not find("inbox-create") and not rows()
        assert list(markdown.glob("*.md")) == [path]
        assert (path.stat().st_ino, path.stat().st_mtime_ns) == (stat.st_ino, stat.st_mtime_ns)
        tap("inbox-undo")
        wait(lambda: find("Markdown 清单已归档"))
        archived = markdown/"archive"/path.name
        assert not path.exists() and archived.read_bytes() == markdown_bytes(*preview)
        assert not find("inbox-create") and not find("inbox-undo") and not rows()
        capture("handoff-markdown-archived")
        show_file(archived, "archived")
        print("PASS locate created and archived Markdown without selecting or granting access", flush=True)
        assert check_inbox_draft() == preview
        print("PASS provider selection, cancel, Markdown creation, reopen and independent archive", flush=True)
        return archived

    def resume():
        request("resume", "继续上次任务")
        wait(lambda: find("task-review-inbox"))
        assert find("task-open-list") and find("task-open-note")
        assert not find("task-authorize") and not find("inbox-create")

    def check_deliveries(expected):
        tap("task-center-launch")
        tap("task-deliveries")
        for ident in expected:
            assert find("delivery-status-"+ident)[1] == "尚未核对"
        for ident, label in expected.items():
            tap("delivery-check-"+ident)
            wait(lambda: find("delivery-status-"+ident)[1] == label, 15)
            assert not any(find(name) for name in ("inbox-create", "inbox-undo", "inbox-read-copy",
                                                   "task-review-inbox", "task-undo"))
        capture("delivery-status-"+str(len(expected)))
        run("key", key=0x01000000)
        wait(lambda: not find("task-delivery-list"))
        assert run()["panel"] == "taskCenter"
        tap("task-close")

    def read(existing=(), target=None):
        wait(lambda: find("task-authorize"))
        assert not find("task-item-0") and rows() == list(existing)
        if target:
            assert target in find("task-grant-detail")[1]
            capture("goal-markdown-grant")
        tap("task-authorize")
        # Qt Quick can create the ListView delegates across multiple frames.
        def photo_items():
            items = {row[0]: row[1] for row in run("items") if row[0].startswith("task-")}
            if "task-item-0" in items and "task-item-1" in items:
                return items

        items = wait(photo_items, 15)
        assert items["task-result-heading"].startswith("2 张图片 · "), items["task-result-heading"]
        assert "task-item-2" not in items
        tap("task-preview")
        wait(lambda: find("task-save"))
        if target:
            assert target in find("task-save-detail")[1]
            assert rows() == list(existing)
            capture("goal-markdown-save")

    def direct_markdown(existing, previous):
        def receipt():
            wait(lambda: find("task-review-inbox"), 15)
            assert find("task-review-inbox")[1] == "核对 Markdown"
            assert find("task-open-list") and not find("task-open-note")
            assert not find("inbox-create") and not find("task-authorize")
            assert rows() == list(existing) and set(markdown.glob("*.md")) == {previous}

        def retry():
            hint = wait(lambda: find("task-retry-target"))
            assert "Markdown 清单" in hint[1] and markdown_id in hint[1]
            assert find("task-submit") and not find("task-authorize") and not find("task-save")
            assert not find("inbox-create") and rows() == list(existing)
            assert set(markdown.glob("*.md")) == {previous}

        # A failed search can be retried in this panel, never after restart.
        choose_markdown("把荒漠蜥蜴图鉴截图保存为 Markdown 清单", "goal-markdown-empty", existing)
        tap("task-authorize")
        retry()
        stop()
        start()
        tap("task-center-launch")
        wait(lambda: find("task-prompt"))
        assert not find("task-retry-target") and not find("task-authorize")
        assert "荒漠蜥蜴图鉴" not in find("task-prompt")[1]
        tap("task-close")

        choose_markdown("把差旅报销截图保存为 Markdown 清单", "goal-markdown-search", existing)
        tap("task-authorize")
        wait(lambda: find("task-item-0"), 15)
        tap("task-restart")
        retry()
        tap("task-submit")
        read(existing, target="Markdown 清单")
        assert find("确认保存清单") and set(markdown.glob("*.md")) == {previous}
        tap("task-save")
        receipt()
        tap("task-review-inbox")
        preview = markdown_draft(existing)
        current = run()["active"]
        assert current.startswith("generated:") and set(markdown.glob("*.md")) == {previous}
        capture("goal-markdown-review")
        tap("inbox-close")
        assert rows() == list(existing) and set(markdown.glob("*.md")) == {previous}
        # Restart Qt so the target must come from the saved receipt.
        stop()
        start()
        request("resume", "继续上次任务")
        receipt()
        capture("goal-markdown-resumed")
        tap("task-review-inbox")
        wait(lambda: find("inbox-create"))
        assert run()["active"] == current
        create_markdown(preview, existing, [previous])
        capture("goal-markdown-created")
        tap("inbox-close")
        print("PASS explicit Markdown goal, separate approvals, restart, same target and unchanged Inbox", flush=True)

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
    if os.environ.get("TANDEM_TEST_REVIEW_COPY") == "1" or os.environ.get("TANDEM_TEST_SAVE_COPY") == "1":
        # This fixture has one v2 app alongside two status-only built-ins.
        # Even a single match still needs a choice and a separate approval.
        tap("inbox-close")
        assistant()
        run("text", text="把当前清单交给能核对副本的清单应用")
        tap("local-assistant-submit")
        target = "local-goal-app-"+APP_ID
        wait(lambda: find("local-goal-question") and find(target))
        assert not any(find("local-goal-app-"+ident) for ident in (inbox_id, markdown_id))
        assert not find("inbox-create") and not find("inbox-read-copy") and not rows()
        capture("goal-reviewable-app")
        tap(target)
        check_inbox_draft()
        assert APP_ID in find("inbox-app")[1] and not find("inbox-read-copy")
        tap("inbox-close")
        tap("wish-inbox")
        check_review_copy(tap, find, wait, capture, inbox, switch, check_inbox_draft, provider)
        return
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
    archived_file = markdown_roundtrip()
    original_bytes = archived_file.read_bytes()
    tap("inbox-create")
    wait(lambda: find("已创建 2 项待办"))
    row, = rows()
    assert row["status"] == "created" and row["count"] == 2
    assert archived_file.name == row["op_id"]+".md"
    assert original_bytes == markdown_bytes(row["title"], row["items"])
    assert all("/" not in label and "报销" not in label for label in row["items"])
    tap("inbox-close")
    request("inbox", "把当前清单的未完成项加入本机待办")
    wait(lambda: find("inbox-undo"))
    assert not find("inbox-create") and rows() == [row]
    tap("inbox-close")
    # An open checklist can show its own local delivery log. Opening it
    # never grants a write session, reads a copy or resumes another task.
    for via_agent in (False, True):
        if via_agent:
            assistant()
            run("text", text="这份清单交给了哪些应用？")
            tap("local-assistant-submit")
        else:
            tap("wish-deliveries")
        wait(lambda: find("task-delivery-list"))
        for ident in (inbox_id, markdown_id):
            assert find("delivery-status-"+ident)[1] == "尚未核对"
        assert not any(find(name) for name in ("task-undo","task-open-list","task-authorize",
                                               "inbox-create","inbox-read-copy","inbox-undo"))
        tap("delivery-check-"+inbox_id)
        wait(lambda: find("delivery-status-"+inbox_id)[1]=="副本存在 · 2 项",15)
        assert find("delivery-status-"+markdown_id)[1] == "尚未核对"
        capture("delivery-via-"+("agent" if via_agent else "list"))
        run("key", key=0x01000000)
        wait(lambda: not run()["panel"])
        assert run()["active"] == current and rows() == [row] and archived_file.read_bytes()==original_bytes
    print("PASS direct and assistant delivery history scoped to active list, explicit status only",flush=True)
    stop()
    start()
    check_deliveries({inbox_id:"副本存在 · 2 项", markdown_id:"已归档"})
    assert archived_file.read_bytes() == original_bytes and rows() == [row]
    print("PASS two verified destinations after restart, status only, no shared write session",flush=True)
    resume()
    tap("task-review-inbox")
    wait(lambda: find("inbox-undo"))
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
    assert archived_file.read_bytes() == original_bytes
    print("PASS handoff plan, independent confirmation, restart, current list, original ID and reverse actions", flush=True)

    # A second operation leaves the first pair of archived copies intact.
    assistant()
    run("text", text="把差旅报销截图加入本机待办")
    tap("local-assistant-submit")
    tap("local-goal-inbox")
    read([archived])
    assert find("确认保存清单")
    tap("task-save")
    wait(lambda: find("task-review-inbox"), 15)
    tap("task-review-inbox")
    preview = check_inbox_draft([archived])
    switch(markdown_id)
    assert markdown_draft([archived]) == preview
    tap("inbox-close")
    current = run()["active"]
    choose_markdown("把当前清单保存为 Markdown 清单", "goal-markdown-current", [archived])
    edited = create_markdown(preview, [archived])
    assert run()["active"] == current and edited.name != archived_file.name
    addition = "\n用户追加的核对说明\n".encode()
    with edited.open("ab") as f:
        f.write(addition)
    tap("inbox-recheck")
    wait(lambda: find("Markdown 文件已修改，无法撤销"))
    assert not find("inbox-create") and not find("inbox-undo")
    capture("handoff-markdown-edited")
    tap("inbox-close")
    check_deliveries({markdown_id:"副本已修改"})
    assert edited.read_bytes() == markdown_bytes(*preview)+addition
    print("PASS current checklist to Markdown and protection after manual edits", flush=True)
    direct_markdown([archived], edited)
    assert edited.read_bytes() == markdown_bytes(*preview)+addition
    assert archived_file.read_bytes() == original_bytes and rows() == [archived]
    print("PASS manual Markdown changes protected, archived copies unchanged", flush=True)
