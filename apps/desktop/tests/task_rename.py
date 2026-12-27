"""Real file selection, foreground review and independent undo through the desktop."""
import os
import subprocess
import time


def check_rename(run, tap, find, wait, home, capture, sleep_fixture):
    source = home/"差旅报销.txt"
    dest = home/"差旅-差旅报销.txt"
    original = (source.stat().st_ino, source.read_bytes())

    def ask(text):
        run("key", key=75, mod=0x06000000)
        tap("local-assistant-input")
        run("key", key=65, mod=0x04000000)
        run("text", text=text)
        tap("local-assistant-submit")

    def review():
        wait(lambda: find(source.name) and not run()["files"]["reading"])
        tap(source.name)
        wait(lambda: run()["files"]["selected"] == [str(source)])
        ask("给选中的文件加上前缀「差旅-」")
        wait(lambda: find("rename-apply"))
        assert find("rename-before-0")[1] == source.name
        assert find("rename-after-0")[1] == dest.name and not find("rename-before-1")
        assert source.exists() and not dest.exists()

    tap("fm-side-home")
    wait(lambda: run()["files"]["folder"] == str(home) and not run()["files"]["reading"])
    assert os.environ["TANDEM_WINDOW_TEST"] == "isolated"
    assert os.environ["DBUS_SESSION_BUS_ADDRESS"] == os.environ["DBUS_SYSTEM_BUS_ADDRESS"]

    def session(mode):
        subprocess.run(["dbus-send", "--session", "--print-reply", "--dest=org.freedesktop.login1",
                        "/session", "org.tandem.Test.SetState", "string:"+mode],
                       check=True, stdout=subprocess.DEVNULL, timeout=4)
        time.sleep(.7)

    session("unknown")
    tap(source.name)
    ask("给选中的文件加上前缀「差旅-」")
    wait(lambda: find("无法确认本机登录状态"))
    assert not find("rename-apply") and source.exists() and not dest.exists()
    tap("rename-close")
    session("active")
    print("PASS unknown login status denies even the preparation of a rename", flush=True)
    review()
    capture("rename-review")
    tap("rename-close")
    assert source.exists() and not dest.exists()
    review()
    sleep_fixture(True)
    try:
        wait(lambda: not run()["panel"])
    finally:
        sleep_fixture(False)
    time.sleep(.7)
    assert source.exists() and not dest.exists() and not find("rename-apply")
    review()
    time.sleep(.5)
    tap("rename-apply")
    wait(lambda: find("rename-review-undo") and dest.exists())
    assert not source.exists() and (dest.stat().st_ino, dest.read_bytes()) == original
    tap("rename-close")
    ask("撤销上次批量改名")
    wait(lambda: find("rename-undo"))
    assert find("rename-before-0")[1] == dest.name and find("rename-after-0")[1] == source.name
    capture("rename-undo")
    time.sleep(.5)
    tap("rename-undo")
    wait(lambda: find("已撤销批量改名") and source.exists())
    tap("rename-close")
    assert not dest.exists() and (source.stat().st_ino, source.read_bytes()) == original
    tap("fm-side-recent")
    wait(lambda: run()["files"]["folder"] == "@recent" and not run()["files"]["reading"])
    tap("fm-side-home")
    wait(lambda: not run()["files"]["selected"] and not run()["files"]["reading"] and
         not run()["files"]["indexBusy"])
    print("PASS foreground file review, close/sleep revoke approval, versioned rename and separate undo", flush=True)
