"""Offline integration test. Only disposable binaries and synthetic records are used."""
import asyncio
from contextlib import asynccontextmanager, closing
import hashlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
from uuid import uuid4

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import inbox
from inbox import APP, MANIFEST
from tandem_aci import CallError, Session

SCRIPT = HERE / "inbox.py"


async def rejected(request, code, detail=None):
    try:
        await request
    except CallError as error:
        assert error.code == code, error.code
        if detail:
            assert error.suberr == {"code": detail}
        return
    raise AssertionError("Expected a rejected operation")


def console(command, directory, *args, body=None, ok=True):
    result = subprocess.run([sys.executable, "-IB", SCRIPT, command, directory, *args],
                            env={"LANG": "C.UTF-8", "PATH": os.defpath},
                            input=json.dumps(body).encode() if body is not None else b"",
                            capture_output=True, timeout=5)
    assert (result.returncode == 0) == ok, result.stderr
    if not ok:
        assert not result.stdout
        return
    return [json.loads(line) for line in result.stdout.splitlines()]


@asynccontextmanager
async def provider(client, directory):
    process = await asyncio.create_subprocess_exec(
        Path.cwd() / "provider", "-IB", SCRIPT, "serve", directory, stdin=subprocess.DEVNULL)
    try:
        async with asyncio.timeout(8):
            while not any(a["id"] == APP for a in await client.search_apps(APP)):
                assert process.returncode is None, "Inbox exited before registration"
                await asyncio.sleep(.02)
        actions = await client.list_actions(APP)
        assert {a["id"]: a["effect"] for a in actions} == {
            "create": "write", "get_status": "read", "undo": "write"}
        details = {}
        for action in MANIFEST["actions"]:
            detail = await client.describe_action(APP, action["id"])
            for key in ("input", "output", "version", "effect", "scope"):
                assert detail[key] == action[key]
            details[action["id"]] = detail
        assert len({d["generation"] for d in details.values()}) == 1
        yield details
    finally:
        if process.returncode is None:
            process.kill()  # Abrupt exit. No application shutdown hook can flush the DB.
        await process.wait()
        async with asyncio.timeout(8):
            while await client.search_apps(APP):
                await asyncio.sleep(.02)


async def fresh(directory, draft):
    op_id = draft["op_id"]
    async with Session() as client, provider(client, directory) as methods:
        grant = await client.access()
        assert grant["can_read"] and grant["can_write"] and grant["source"] == "executable"
        assert directory.stat().st_mode & 0o777 == 0o700
        assert (directory / "inbox.sqlite3").stat().st_mode & 0o777 == 0o600
        missing = {"op_id": op_id, "status": "missing", "receipt": "", "version": 0, "count": 0}
        assert await client.call_action(methods["get_status"], {"op_id": op_id}) == missing
        assert await client.call_action(methods["undo"], {"op_id": op_id, "receipt": "fake",
                                                          "expected_version": 1}) == missing
        await rejected(client.call_action(methods["create"], dict(draft, extra="not allowed")),
                       "InvalidArguments")
        for key, values, error in (
            ("op_id", ["a" * 32, "ABCDEF01-2345-6789-abcd-1234567890ab"], "InvalidOperationId"),
            ("title", ["", "   ", "a\nb", "题" * 73], "InvalidTitle"),
            ("items", [[], [" "], ["a\u2028b"], ["a" * 91], ["a"] * 151], "InvalidItems"),
        ):
            for value in values:
                await rejected(client.call_action(methods["create"], {**draft, key: value}),
                               "ProviderFailed", error)
        assert console("list", directory, "--all") == []
        one, two = await asyncio.gather(*(client.call_action(methods["create"], draft) for _ in range(2)))
        assert one == two
        receipt = one["receipt"]
        assert len(receipt) == 32 and one == {"op_id": op_id, "status": "created", "receipt": receipt,
                                               "version": 1, "count": len(draft["items"])}
        assert len(console("list", directory)) == 1
        print("PASS private ACI Inbox discovery, validation, concurrent deduplication and durable receipt")
        return methods, one


async def recovered(directory, draft, old, created):
    op_id = draft["op_id"]
    lookup = {"op_id": op_id}
    undo = {**lookup, "receipt": created["receipt"], "expected_version": created["version"]}
    async with Session() as client, provider(client, directory) as methods:
        assert methods["create"]["generation"] != old["create"]["generation"]
        await rejected(client.call_action(old["create"], draft), "StaleProvider")
        # Only a stable business operation ID is necessary to recover a lost response.
        assert await client.call_action(methods["get_status"], lookup) == created
        assert await client.call_action(methods["create"], draft) == created
        await rejected(client.call_action(methods["create"], dict(draft, title="conflict")),
                       "ProviderFailed", "OperationConflict")
        await rejected(client.call_action(methods["undo"], dict(undo, receipt="wrong")),
                       "ProviderFailed", "ReceiptMismatch")
        await rejected(client.call_action(methods["undo"], dict(undo, expected_version=2)),
                       "ProviderFailed", "VersionMismatch")
        assert await client.call_action(methods["get_status"], lookup) == created
        print("PASS fresh client and provider, stale registration, recovered status and conflict guards")

        edit = {"title": "人工接管", "items": ["更新的安排"]}
        console("edit", directory, op_id, "--if-version", "1", body=edit)
        console("edit", directory, op_id, "--if-version", "1", body=edit, ok=False)
        changed = await client.call_action(methods["undo"], undo)
        assert changed == dict(created, status="changed", version=2, count=1)
        assert await client.call_action(methods["create"], draft) == changed
        assert console("list", directory) == [dict(edit, op_id=op_id, status="changed", version=2, count=1)]
        console("edit", directory, op_id, "--if-version", "2",
                body={"title": draft["title"], "items": draft["items"]})
        changed = await client.call_action(methods["undo"], undo)
        assert changed == dict(created, status="changed", version=3)
        print("PASS separate editor process, optimistic conflict and permanent user takeover")

        second = {"op_id": str(uuid4()), "title": "题" * 72, "items": ["项" * 90] * 150}
        approved = await client.call_action(methods["create"], second)
        assert approved["count"] == 150
        archive = {"op_id": second["op_id"], "receipt": approved["receipt"], "expected_version": 1}
        undone = await client.call_action(methods["undo"], archive)
        assert undone == dict(approved, status="undone", version=2)
        assert await client.call_action(methods["undo"], archive) == undone
        assert await client.call_action(methods["create"], second) == undone
        console("edit", directory, second["op_id"], body=edit, ok=False)
        assert len(console("list", directory)) == 1
        assert [item["status"] for item in console("list", directory, "--all")] == ["changed", "undone"]
    async with Session() as client, provider(client, directory) as methods:
        assert await client.call_action(methods["get_status"], lookup) == changed
        assert await client.call_action(methods["get_status"], {"op_id": second["op_id"]}) == undone
        assert await client.call_action(methods["undo"], archive) == undone
        assert len(console("list", directory, "--all")) == 2
        print("PASS versioned undo, archive retention and no resurrection after a second restart")


async def drop_client():
    # Stop pumping the client event loop just after sending the request. The
    # manager and provider run in other processes and can commit independently.
    draft = json.loads(sys.stdin.buffer.readline())
    async with Session() as client:
        detail = await client.describe_action(APP, "create")
        pending = asyncio.create_task(client.call_action(detail, draft))
        await asyncio.sleep(0)
        assert not pending.done()
        print("waiting", flush=True)
        sys.stdin.buffer.read(1)
        raise AssertionError("Expected the test driver to end this connection")


async def interrupted(directory):
    op_id = str(uuid4())
    draft = {"op_id": op_id, "title": "中断演练", "items": ["待核验"]}
    async with Session() as observer, provider(observer, directory) as methods:
        child = await asyncio.create_subprocess_exec(
            sys.executable, "-IB", Path(__file__).resolve(), "--drop",
            stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE)
        try:
            child.stdin.write(json.dumps(draft).encode() + b"\n")
            await child.stdin.drain()
            async with asyncio.timeout(6):
                assert await child.stdout.readline() == b"waiting\n"
                while True:
                    saved = await observer.call_action(methods["get_status"], {"op_id": op_id})
                    if saved["status"] == "created":
                        break
                    await asyncio.sleep(.02)
                assert child.returncode is None
        finally:
            if child.returncode is None:
                child.kill()
            await child.wait()
        async with Session() as fresh_client:
            status = await fresh_client.describe_action(APP, "get_status")
            assert await fresh_client.call_action(status, {"op_id": op_id}) == saved
        assert sum(item["op_id"] == op_id for item in console("list", directory)) == 1
        print("PASS client lost before consuming the reply, status recovered without replay")


def paused_start():
    """Only in a disposable child, pause exactly between commit and publication."""
    publish = inbox._publish

    def gate(temp, target):
        assert temp.parent == target.parent
        with closing(sqlite3.connect(temp.as_uri() + "?mode=ro", uri=True)) as db:
            assert db.execute("SELECT count(*) FROM lists").fetchone()[0] == 0
        print("ready", flush=True)
        assert sys.stdin.buffer.readline() == b"publish\n"
        publish(temp, target)

    inbox._publish = gate
    with inbox._store(Path.cwd() / "first-start", initialize=True) as db:
        print(db.execute("SELECT count(*) FROM lists").fetchone()[0], flush=True)


@asynccontextmanager
async def candidate():
    child = await asyncio.create_subprocess_exec(
        sys.executable, "-IB", Path(__file__).resolve(), "--paused-start",
        stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE)
    try:
        assert await asyncio.wait_for(child.stdout.readline(), 6) == b"ready\n"
        yield child
    finally:
        if child.returncode is None:
            child.kill()
        await child.wait()


async def release(child, expected):
    stdout, _ = await asyncio.wait_for(child.communicate(b"publish\n"), 6)
    assert child.returncode == 0 and int(stdout) == expected


async def publication():
    directory = Path.cwd() / "first-start"
    target = directory / "inbox.sqlite3"
    async with candidate():
        # Kill the first initializer before it publishes its fully committed DB.
        assert not target.exists()
    assert not target.exists()
    async with candidate() as first, candidate() as second:
        assert not target.exists()
        await release(first, 0)
        inode = target.stat().st_ino
        # The losing initializer must open the winner's DB, even if it now
        # contains changes committed by a separate running ACI provider.
        async with Session() as client, provider(client, directory) as methods:
            draft = {"op_id": str(uuid4()), "title": "先写入的清单", "items": ["保留"]}
            receipt = await client.call_action(methods["create"], draft)
            await release(second, 1)
            assert target.stat().st_ino == inode and target.stat().st_nlink == 1
            assert await client.call_action(methods["get_status"], {"op_id": draft["op_id"]}) == receipt
    print("PASS interrupted initialization and two simultaneous first starts preserve the winning database")


async def exercise():
    await publication()
    directory = Path.cwd() / "inbox"
    assert not directory.exists()
    console("list", directory, ok=False)
    assert not directory.exists()
    draft = {"op_id": str(uuid4()), "title": "离线行程", "items": ["synthetic-first", "synthetic-second"]}
    old, created = await fresh(directory, draft)
    await recovered(directory, draft, old, created)
    await interrupted(directory)
    # This host accepts explicit private stores only. Never initialize a foreign file.
    for name in ("shared", "foreign", "empty", "alias"):
        location = Path.cwd() / name
        if name == "alias":
            location.symlink_to(directory, target_is_directory=True)
        else:
            location.mkdir(mode=0o700)
            if name == "shared":
                location.chmod(0o755)
            else:
                foreign = location / "inbox.sqlite3"
                original = b"" if name == "empty" else b"untouched"
                foreign.write_bytes(original)
                foreign.chmod(0o600)
                inode = foreign.stat().st_ino
        proc = await asyncio.create_subprocess_exec(Path.cwd() / "provider", "-IB", SCRIPT,
                                                    "serve", location, stderr=subprocess.PIPE)
        try:
            await asyncio.wait_for(proc.wait(), 4)
            assert proc.returncode != 0
        finally:
            if proc.returncode is None:
                proc.kill()
                await proc.wait()
        if name in ("foreign", "empty"):
            assert foreign.stat().st_ino == inode and foreign.read_bytes() == original
    assert not (Path.cwd() / "shared/inbox.sqlite3").exists()
    print("PASS private location, existing empty file and unrelated data left untouched")


def check(root, binaries):
    env = {"LANG": "C.UTF-8", "PATH": os.defpath, "ACI_TRANSPORT": "uds"}
    for key in ("HOME", "XDG_RUNTIME_DIR", "XDG_CONFIG_HOME", "XDG_STATE_HOME"):
        directory = root / key
        directory.mkdir(mode=0o700)
        env[key] = str(directory)
    provider_bin = root / "provider"
    client_bin = root / "client"
    for binary in (provider_bin, client_bin):
        shutil.copyfile(Path(sys.executable).resolve(), binary)
        binary.chmod(0o700)
    pin = hashlib.sha256(provider_bin.read_bytes()).hexdigest()
    policy = root / "XDG_CONFIG_HOME/aci/config.toml"
    policy.parent.mkdir(mode=0o700)
    policy.touch(mode=0o600)
    policy.write_text(f"""[[providers]]
id="{APP}"
executable={json.dumps(str(provider_bin))}
sha256="{pin}"
[[clients]]
name="inbox-test"
access=["read","write"]
executable={json.dumps(str(client_bin))}
sha256="{pin}"
""")
    diagnostic = root / "manager.log"
    with diagnostic.open("xb") as output:
        manager = subprocess.Popen([binaries / "aci-manager", "--uds-only"], cwd=root, env=env,
                                   stdin=subprocess.DEVNULL, stdout=output, stderr=subprocess.STDOUT)
    try:
        endpoint = root / "XDG_RUNTIME_DIR/aci/manager.sock"
        deadline = time.monotonic() + 8
        while not endpoint.is_socket() or endpoint.stat().st_mode & 0o777 != 0o600:
            if manager.poll() is not None or time.monotonic() >= deadline:
                raise RuntimeError("No private manager")
            time.sleep(.02)
        subprocess.run([client_bin, "-IB", Path(__file__).resolve(), "--exercise"], cwd=root,
                       env=env, stdin=subprocess.DEVNULL, check=True, timeout=40)
    finally:
        manager.terminate()
        try:
            manager.wait(timeout=3)
        except subprocess.TimeoutExpired:
            manager.kill()
            manager.wait()
    logs = [diagnostic, *(root / "XDG_STATE_HOME/aci/logs").glob("*.jsonl")]
    assert all(b"synthetic-first" not in path.read_bytes() for path in logs)
    assert any(b"capability.invoke" in path.read_bytes() for path in logs)


if __name__ == "__main__":
    if not __debug__:
        sys.exit("This test needs assertions")
    if sys.argv[1:] in (["--exercise"], ["--drop"], ["--paused-start"]):
        root = Path.cwd()
        assert root.parent == Path("/tmp") and root.name.startswith("aci-inbox-")
        assert Path(sys.executable) == root / "client" and Path(os.environ["XDG_RUNTIME_DIR"]) == root / "XDG_RUNTIME_DIR"
        if sys.argv[1] == "--paused-start":
            paused_start()
        else:
            asyncio.run(exercise() if sys.argv[1] == "--exercise" else drop_client())
    else:
        path = Path(sys.argv[1] if len(sys.argv) > 1 else os.environ.get(
            "ACI_BIN_DIR", HERE.parents[1] / "target/release")).resolve()
        with tempfile.TemporaryDirectory(dir="/tmp", prefix="aci-inbox-") as tmp:
            check(Path(tmp), path)
