"""Private Wayland exercise for XDG and dual-pane moves in a disposable HOME."""
import time


def check_move(run, tap, find, wait, home, capture):
    documents = home/"Documents"
    documents.mkdir(mode=0o700, exist_ok=True)
    source = home/"差旅报销.txt"
    target = documents/source.name
    identity = (source.stat().st_ino, source.read_bytes())

    def ask(text):
        run("key", key=75, mod=0x06000000)
        tap("local-assistant-input")
        run("key", key=65, mod=0x04000000)
        run("text", text=text)
        tap("local-assistant-submit")

    def choose(path):
        wait(lambda: find(path.name) and not run()["files"]["reading"])
        tap(path.name)
        wait(lambda: run()["files"]["selected"] == [str(path)])

    def expect(before, after, button="rename-apply"):
        wait(lambda: find(button), 12)
        assert find("rename-folder")[1] == str(before.parent)
        assert find("move-target")[1] == str(after.parent)
        assert find("rename-before-0")[1] == before.name and not find("rename-before-1")
        assert (before.stat().st_ino, before.read_bytes()) == identity
        assert not after.exists()
        time.sleep(.5)

    def undo(before, after):
        ask("撤销上次移动")
        expect(before, after, "rename-undo")
        capture("move-undo")
        tap("rename-undo")
        wait(lambda: find("已撤销移动") and after.exists())
        assert not before.exists() and (after.stat().st_ino, after.read_bytes()) == identity
        tap("rename-close")

    wait(lambda: find("Documents"))
    choose(source)
    tap("fm-more")
    tap("fm-action-move")
    tap("move-target-documents")
    expect(source, target)
    capture("move-menu")
    # A file arriving in the destination must invalidate the open approval.
    conflict = documents/"另一项.txt"
    conflict.write_text("手工新建")
    wait(lambda: not run()["panel"])
    assert source.exists() and not target.exists() and not find("rename-apply")
    choose(source)
    ask("把选中的文件移到文稿")
    expect(source, target)
    capture("move-review")
    tap("rename-apply")
    wait(lambda: find("rename-review-undo") and target.exists())
    assert not source.exists()
    tap("rename-close")
    ask("撤销上次批量改名")
    wait(lambda: find("请先撤销上次移动"))
    assert not find("rename-undo") and target.exists()
    tap("rename-close")
    print("PASS move menu, live destination invalidation, XDG approval and wrong undo type refused", flush=True)

    # The secondary pane starts at HOME. Move from Documents back to HOME,
    # then undo both moves in order, still under separate approvals.
    tap("fm-side-documents")
    wait(lambda: run()["files"]["folder"] == str(documents) and find(target.name))
    run("key", key=0x01000035)  # F6
    wait(lambda: run()["files"]["split"] and run()["files"]["folder2"] == str(home))
    time.sleep(.6)
    choose(target)
    ask("把选中的文件移到另一栏")
    expect(target, source)
    capture("move-other")
    tap("rename-apply")
    wait(lambda: find("rename-review-undo") and source.exists())
    tap("rename-close")
    run("key", key=0x01000035)
    wait(lambda: not run()["files"]["split"])
    undo(source, target)
    undo(target, source)
    assert list(documents.iterdir()) == [conflict] and conflict.read_text() == "手工新建"
    tap("fm-side-home")
    wait(lambda: run()["files"]["folder"] == str(home) and not run()["files"]["reading"] and
         not run()["files"]["indexBusy"] and not run()["files"]["selected"])
    print("PASS real dual-pane move, successive inverse approvals and unrelated document preserved", flush=True)
