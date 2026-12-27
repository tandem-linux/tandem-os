#!/usr/bin/env python3
"""Exercise the real service using a private activation socket. No user manager is touched."""
import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time

DEFAULT = Path(__file__).resolve().parents[2] / "apps/desktop/tandem-indexd"


def activate(binary, listener, env):
    """Keep the manager's listening socket open and pass a duplicate as fd 3."""
    child = """
import os, sys
fd = int(sys.argv[1])
if fd != 3:
    os.dup2(fd, 3)
    os.close(fd)
os.set_inheritable(3,True)
os.environ.update(LISTEN_PID=str(os.getpid()),LISTEN_FDS="1")
os.execv(sys.argv[2], [sys.argv[2]])
"""
    fd = listener.fileno()
    return subprocess.Popen([sys.executable, "-I", "-S", "-c", child, str(fd), str(binary)],
                            env=env, pass_fds=(fd,), stdin=subprocess.DEVNULL,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE)


@contextmanager
def running(binary, listener, env):
    proc = activate(binary, listener, env)
    try:
        yield proc.pid
    finally:
        proc.terminate()
        try:
            out, err = proc.communicate(timeout=8)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
            raise
        assert proc.returncode == 0 and not out and not err, (proc.returncode, out, err)


def line(obj):
    return (json.dumps(obj, ensure_ascii=False) + "\n").encode()


def directory_key(path):
    # GNU stat exposes device major/minor and nanosecond birth time. Only
    # the isolated test client uses this helper. Production uses statx.
    result = subprocess.run(["stat", "-Lc", "%Hd:%Ld:%i:%W:%w", "--", str(path)],
                            capture_output=True, text=True, env={"LC_ALL": "C", "PATH": "/usr/bin:/bin"})
    if result.returncode:
        return ""
    major, minor, ino, seconds, stamp = result.stdout.strip().split(":", 4)
    key = f"{major}:{minor}:{ino}"
    if stamp != "-":
        nanos = int(stamp.partition(".")[2].split()[0])
        key += f":{seconds}:{nanos}"
    return key


class Client:
    def __init__(self, path, hello):
        self.path = path
        self.hello = hello

    def __enter__(self):
        self.socket = socket.socket(socket.AF_UNIX)
        self.socket.settimeout(8)
        self.socket.connect(str(self.path))
        self.stream = self.socket.makefile("rb")
        self.send(self.hello)
        self.state = self.wait("state")
        return self

    def __exit__(self, *args):
        self.stream.close()
        self.socket.close()

    def frame(self, obj):
        msg = dict(obj)
        if self.hello["version"] == 2 and msg["op"] != "hello":
            msg.setdefault("revision", self.state["revision"])
            if msg["op"] == "apply" and msg["path"] and "selection" not in msg:
                msg["selection"] = directory_key(msg["path"])
        return line(msg)

    def send(self, *messages):
        self.socket.sendall(b"".join(map(self.frame, messages)))

    def wait(self, op, **expected):
        for _ in range(200):
            packet = self.stream.readline(1024 * 1024 + 1)
            assert packet.endswith(b"\n") and len(packet) <= 1024 * 1024
            obj = json.loads(packet)
            if obj["op"] == "state":
                self.state = obj
            if obj["op"] == op and all(obj[k] == v for k, v in expected.items()):
                return obj
            assert obj["op"] in ("state", "refreshed"), obj
        raise AssertionError(op)

    def apply(self, path, ok=True):
        self.send(dict(op="apply", path=str(path), id=4, ocr=False))
        self.wait("applied", id=4, ok=ok)
        if ok:
            assert self.state["root"] == str(path)


def rejected(path, payload):
    with socket.socket(socket.AF_UNIX) as s:
        s.settimeout(4)
        s.connect(str(path))
        try:
            s.sendall(payload)
            assert not s.recv(1)
        except (ConnectionResetError, BrokenPipeError):
            pass


def fds(pid):
    return len(list(Path(f"/proc/{pid}/fd").iterdir()))


def stats(pid):
    return dict((field, int(value)) for field, value in
                (s.split(": ") for s in Path(f"/proc/{pid}/io").read_text().splitlines()))


def run(binary, root):
    home, cache, cfg, runtime, folder = [root / n for n in ("home", "cache", "config", "run", "Work")]
    for directory in (home, cache, cfg, runtime, folder):
        directory.mkdir(mode=0o700)
    (folder / "白崖海岸.md").write_text("晨光 海岸 旅行")
    (folder / "笔记.txt").write_text("星空")
    (folder / ".hidden").write_text("晨光")
    env = dict(HOME=str(home), XDG_CONFIG_HOME=str(cfg), XDG_CACHE_HOME=str(cache),
               XDG_RUNTIME_DIR=str(runtime), PATH="/usr/bin:/bin", LANG="C.UTF-8")
    qt = os.getenv("TANDEM_QT_RUNTIME")
    if qt:
        env.update(LD_LIBRARY_PATH=f"{qt}/lib", QT_PLUGIN_PATH=f"{qt}/plugins")
    elif (binary.parent / "runtime").is_dir():
        env.update(LD_LIBRARY_PATH=str(binary.parent/"runtime/lib"),
                   QT_PLUGIN_PATH=str(binary.parent/"runtime/plugins"))
    hello = dict(op="hello", version=2, store=str(cache), config=str(cfg))
    path = runtime / "index.sock"
    q1 = dict(op="search", tag="same-tag", query="晨光", scope="", image="")
    q2 = dict(q1, query="星空")
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(path))
        listener.listen()
        inode = path.stat().st_ino
        path.chmod(0o666)
        bad = activate(binary, listener, env)
        assert bad.wait(timeout=5) == 64
        bad.communicate()
        path.chmod(0o600)
        with running(binary, listener, env) as pid:
            for packet in (line(q1), line(dict(hello, version=1)), line(dict(hello, version=3)), line(dict(hello, store=str(home))),
                           line(dict(hello, config=str(home))), b"not-json\n", b"x"*65537):
                rejected(path, packet)
            with Client(path, hello) as a, Client(path, hello) as b:
                assert a.state["root"] == b.state["root"] == ""
                other = activate(binary, listener, env)
                assert other.wait(timeout=5) == 73
                other.communicate()
                a.apply(folder / "missing", ok=False)
                a.apply(folder)
                a.wait("refreshed")
                b.wait("refreshed")
                assert b.state["count"] == 2 and b.state["root"] == str(folder)
                a.send(q1)
                b.send(q2)
                for peer, target in [(b, "笔记.txt"), (a, "白崖海岸.md")]:
                    result = peer.wait("results", tag="same-tag")
                    assert [e["name"] for e in result["entries"]] == [target], result
                a.send(dict(q1, scope=str(home)))
                assert a.wait("results")["error"]
                a.send(q1, dict(op="pause", value=True))
                assert a.wait("results")["error"]
                b.wait("state", paused=True)
                b.send(dict(op="pause", value=False))
                a.wait("refreshed")
                a.send(dict(op="refresh"))
                a.wait("refreshed")
                print("PASS private FD3, owner lock, handshake, pause, refresh, scope and per-client tags")
                count = fds(pid)
                for _ in range(75):
                    with Client(path, hello) as temporary:
                        temporary.send(q1)
                        assert temporary.wait("results")["entries"]
                time.sleep(.4)
                after = fds(pid)
                assert after == count, (count, after)
                start = stats(pid)
                time.sleep(2)
                end = stats(pid)
                assert end["write_bytes"] == start["write_bytes"] and fds(pid) == count
                print(f"PASS 75 connections and queries, fd {count} -> {after}, "
                      f"2s idle file write_bytes +0, syscw +{end['syscw']-start['syscw']}")
        assert path.stat().st_ino == inode
        with running(binary, listener, env):
            with Client(path, hello) as c:
                assert c.state["root"] == str(folder)
                c.send(q1)
                assert c.wait("results")["entries"]
                c.apply("")
        assert path.stat().st_ino == inode and not (cache / "tandem/file-index/local-v1.sqlite").exists()
        print("PASS SIGTERM, socket retained, cache restored then purged, empty stdout/stderr")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, default=DEFAULT)
    with tempfile.TemporaryDirectory(prefix="indexd-") as directory:
        run(parser.parse_args().binary.resolve(), Path(directory))
