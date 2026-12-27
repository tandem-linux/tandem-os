"""Exercise the installed Python hosts through a private Rust manager in a synthetic home."""
from contextlib import contextmanager
import json
from pathlib import Path
import os
import select
import subprocess
import sys
import tempfile
import uuid

APP = (Path(sys.argv[1]) if len(sys.argv) > 1 else
       Path(__file__).resolve().parents[2]/"apps/desktop").resolve()


@contextmanager
def host(home, script="rename_host.py"):
    env = {"HOME": str(home), "PATH": "/usr/bin:/bin", "LANG": "C.UTF-8"}
    proc = subprocess.Popen(["/usr/bin/python3", "-IB", APP/"tools"/script],
                            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                            text=True, env=env, cwd="/")

    def call(msg, *, rejected=False):
        print(json.dumps(msg), file=proc.stdin, flush=True)
        assert select.select([proc.stdout], [], [], 15)[0], "no reply"
        line = proc.stdout.readline()
        if rejected:
            assert not line and proc.wait(timeout=5) != 0
        else:
            assert line, "host closed before verification"
            return json.loads(line)

    try:
        yield call
    finally:
        proc.stdin.close()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
            raise
        errors = proc.stderr.read()
        assert str(home) not in errors and "凭证" not in errors
        proc.stderr.close()
        proc.stdout.close()


def bind(path):
    info = path.lstat()
    parent = path.parent.lstat()
    version = (info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns,
               info.st_ctime_ns, parent.st_dev, parent.st_ino)
    return {"path": str(path), "version": ":".join(map(str, version))}


def exercise(home):
    folder = home/"图片"
    folder.mkdir(mode=0o700)
    a, b, c = (folder/name for name in ("交通凭证.png", "住宿凭证.png", "other.txt"))
    for path in (a, b, c):
        path.write_text(path.stem)
    aa, bb = (folder/("差旅-"+x.name) for x in (a, b))
    initial = {f.name: (f.stat().st_ino, f.read_bytes()) for f in folder.iterdir()}
    draft = {"mode": "preview", "refs": [bind(a), bind(b)], "prefix": "差旅-"}
    latest = {"mode": "latest"}
    with host(home) as call:
        assert call(latest)["status"] == "empty"
    with host(home) as call:
        old = call(draft)
        assert old["status"] == "draft" and old["count"] == 0 and not aa.exists()
    with host(home) as call:
        assert call(draft)["op_id"] != old["op_id"]
        call({"op_id": old["op_id"], "confirm": "apply"}, rejected=True)
    with host(home) as call:
        row = call(draft)
        call({"op_id": row["op_id"], "confirm": "undo"}, rejected=True)
    with host(home) as call:
        call(dict(draft, path=str(c)), rejected=True)
    with host(home) as call:
        row = call(draft)
        bb.write_text("conflict")
        assert call({"op_id": row["op_id"], "confirm": "apply"})["status"] == "conflict"
        assert a.exists() and b.exists() and not aa.exists() and bb.read_text() == "conflict"
        bb.unlink()
    print("PASS private ACI preview, cancel, stale/wrong/extended approvals and collision")
    with host(home) as call:
        row = call(draft)
        op = row["op_id"]
        assert row["folder"] == str(folder)
        assert row["items"] == [dict(before=a.name, after=aa.name), dict(before=b.name, after=bb.name)]
        done = call({"op_id": op, "confirm": "apply"})
        assert done["status"] == "applied" and done["count"] == 2
        assert not a.exists() and not b.exists() and aa.exists() and bb.exists() and c.exists()
    with host(home) as call:
        assert call(latest) == done
        call({"op_id": op, "confirm": "apply"}, rejected=True)
    with host(home) as call:
        assert call(latest) == done
        assert call({"op_id": op, "confirm": "undo"})["status"] == "undone"
    with host(home) as call:
        assert call(latest)["status"] == "empty"
    assert initial == {f.name: (f.stat().st_ino, f.read_bytes()) for f in folder.iterdir()}
    with host(home) as call:
        d = call(dict(draft, refs=[bind(a)]))
        a.write_text("本机修改")
        assert call({"op_id": d["op_id"], "confirm": "apply"})["status"] == "changed"
        assert a.read_text() == "本机修改" and not aa.exists()
    print("PASS selected-only write, fresh host, inverse approval, inode equality and external edit")
    exercise_moves(home, folder, a, b, c)
    # Both adapters use the same launcher, but separate grants, manifests and stores.
    request = {"op_id": str(uuid.uuid4()), "title": "行程", "items": ["凭证"]}
    with host(home, "inbox_host.py") as call:
        assert call(request)["status"] == "draft"
        assert call({"op_id": request["op_id"], "confirm": "create"})["status"] == "created"
    with host(home, "inbox_host.py") as call:
        assert call(request)["status"] == "created"
        assert call({"op_id": request["op_id"], "confirm": "undo"})["status"] == "undone"
    print("PASS Inbox review and archive with the shared launcher")


def exercise_moves(home, folder, a, b, c):
    target = home/"工作 资料"
    target.mkdir()
    latest = {"mode": "latest_move"}
    other = {"mode": "latest"}
    before = {f.name: (f.stat().st_ino, f.read_bytes()) for f in (a, b, c)}

    def proposal():
        st = target.stat()
        dest = dict(path=str(target), version=f"{st.st_dev}:{st.st_ino}:{st.st_ctime_ns}")
        return dict(mode="move", refs=[bind(a), bind(b)], destination=dest)

    with host(home) as call:
        assert call(latest)["status"] == "empty"
    with host(home) as call:
        call(dict(proposal(), prefix="偷偷改名-"), rejected=True)
    with host(home) as call:
        row = call(proposal())
        assert row["status"] == "draft" and row["target"] == str(target)
        call(dict(confirm="apply", op_id=row["op_id"], destination=str(home)), rejected=True)
    with host(home) as call:
        row = call(proposal())
        duplicate = target/b.name
        duplicate.write_text("keep")
        assert call(dict(confirm="apply", op_id=row["op_id"]))["status"] == "conflict"
        assert duplicate.read_text() == "keep" and a.exists() and b.exists()
        duplicate.unlink()
    with host(home) as call:
        row = call(proposal())
        target.rename(home/"old")
        target.mkdir()
        assert call(dict(confirm="apply", op_id=row["op_id"]))["status"] == "changed"
        assert not list(target.iterdir()) and not list((home/"old").iterdir())
    print("PASS private move refusal on extended request, redirected approval, collision and replaced folder")
    with host(home) as call:
        row = call(proposal())
        assert row["folder"] == str(folder) and row["target"] == str(target)
        assert row["items"] == [dict(before=f.name, after=f.name) for f in (a, b)]
        move = call(dict(confirm="apply", op_id=row["op_id"]))
        assert move["status"] == "applied" and move["count"] == 2
    assert list(folder.iterdir()) == [c]
    assert sorted(f.name for f in target.iterdir()) == sorted((a.name, b.name))
    with host(home) as call:
        wrong = call(other)
        assert wrong["status"] == "other" and not wrong["items"] and not wrong["folder"]
    with host(home) as call:
        draft = call(dict(mode="preview", refs=[bind(target/a.name)], prefix="出差-"))
        renamed = call(dict(confirm="apply", op_id=draft["op_id"]))
        assert renamed["status"] == "applied"
    with host(home) as call:
        wrong = call(latest)
        assert wrong["status"] == "other" and not wrong["items"] and not wrong["target"]
    with host(home) as call:
        assert call(other) == renamed
        assert call(dict(confirm="undo", op_id=renamed["op_id"]))["status"] == "undone"
    with host(home) as call:
        assert call(latest) == move
        assert call(dict(confirm="undo", op_id=move["op_id"]))["status"] == "undone"
    assert not list(target.iterdir())
    assert before == {f.name: (f.stat().st_ino, f.read_bytes()) for f in folder.iterdir()}
    print("PASS ordered restore across move and rename via separate hosts, untouched bystander")


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix="td-files-test-") as tmp:
        exercise(Path(tmp))
