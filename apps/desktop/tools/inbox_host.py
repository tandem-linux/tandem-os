"""Foreground adapter for the packaged Inbox provider. Private pipe, no public listener."""
import asyncio
from contextlib import ExitStack
import ctypes
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import signal
import subprocess
import sys
import tempfile
import time

APP = Path(__file__).resolve().parents[1]
SDK = APP / "sdk/python"
if not SDK.is_dir():
    SDK = APP.parents[1] / "services/aci/sdk/python"
sys.path.insert(0, str(SDK))
from inbox import APP as PROVIDER, MANIFEST
from tandem_aci import Session
from workflow import Workflow, signature


def require(condition):
    if not condition:
        raise ValueError("Invalid Inbox state")


def receive():
    line = sys.stdin.buffer.readline(98305)
    if not line:
        raise EOFError
    require(len(line) <= 98304 and line.endswith(b"\n"))
    return json.loads(line)


def send(op_id, state, count):
    print(json.dumps(dict(op_id=op_id, status=state, count=count)), flush=True)


def stop(proc):
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=.65)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()


def private_apps(stack, root, data):
    # Only the child process executing this specific local adapter ever has
    # the private manager's temporary client grant. No change to the login ACI.
    require(PROVIDER == "org.example.Inbox")
    runner = root / "inbox-python"
    shutil.copyfile(Path(sys.executable).resolve(), runner)
    runner.chmod(0o700)
    env = dict(PATH="/usr/bin:/bin", LANG="C.UTF-8", ACI_LOG="error", ACI_TRANSPORT="uds")
    for name in ("HOME", "XDG_CONFIG_HOME", "XDG_RUNTIME_DIR", "XDG_STATE_HOME"):
        (root/name).mkdir(mode=0o700)
        env[name] = str(root/name)
    os.environ["XDG_RUNTIME_DIR"] = env["XDG_RUNTIME_DIR"]
    policy = root / "XDG_CONFIG_HOME/aci/config.toml"
    policy.parent.mkdir(mode=0o700)
    grant = secrets.token_hex(32)
    policy.write_text(
        f'[[providers]]\nid="{PROVIDER}"\nexecutable={json.dumps(str(runner))}\n'
        f'sha256="{hashlib.sha256(runner.read_bytes()).hexdigest()}"\n'
        f'[[clients]]\nname="inbox-review"\naccess=["read","write"]\ntoken="{grant}"\n')
    # Create both children before entering asyncio or starting any threads.
    # On an abrupt host exit Linux also terminates the private processes.
    libc = ctypes.CDLL(None)
    parent = os.getpid()

    def lifetime():
        if libc.prctl(1, signal.SIGTERM, 0, 0, 0) or os.getppid() != parent:
            os._exit(1)

    def launch(*args):
        proc = subprocess.Popen(args, env=env, cwd=root, stdin=subprocess.DEVNULL,
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                preexec_fn=lifetime)
        stack.callback(stop, proc)
        return proc

    manager = launch(APP / "aci-manager", "--uds-only")
    endpoint = root / "XDG_RUNTIME_DIR/aci/manager.sock"
    deadline = time.monotonic() + 5
    while not endpoint.is_socket() or endpoint.stat().st_mode & 0o777 != 0o600:
        require(manager.poll() is None and time.monotonic() < deadline)
        time.sleep(.02)
    launch(runner, "-IB", SDK / "inbox.py", "serve", data)
    return grant


def fingerprint(action):
    return signature(dict(action, app_id=PROVIDER, action_id=action["id"]))


async def discover(client):
    async with asyncio.timeout(5):
        while not any(row["id"] == PROVIDER for row in await client.search_apps(PROVIDER)):
            await asyncio.sleep(.03)
    expected = {a["id"]: a for a in MANIFEST["actions"]}
    require({a["id"] for a in await client.list_actions(PROVIDER)} == set(expected))
    actions = {}
    for name, spec in expected.items():
        detail = await client.describe_action(PROVIDER, name)
        require(signature(detail) == fingerprint(spec))
        actions[name] = detail
    require(len({a["generation"] for a in actions.values()}) == 1)
    return actions


async def drive(root, grant, source):
    op_id = source["op_id"]
    count = len(source["items"])
    async with Session() as client:
        await client.authenticate(grant)
        actions = await discover(client)

        async def status():
            row = await client.call_action(actions["get_status"], {"op_id": op_id}, timeout_ms=3500)
            require(row["op_id"] == op_id)
            if row["status"] != "missing":
                require(row["count"] > 0 and row["version"] > 0 and
                        re.fullmatch(r"[a-f0-9]{32}", row["receipt"]))
            return row

        row = await status()
        while row["status"] in ("missing", "created"):
            fresh = row["status"] == "missing"
            if fresh and not count:
                send(op_id, "empty", 0)
                return
            name = "create" if fresh else "undo"
            args = source if fresh else dict(op_id=op_id, receipt=row["receipt"],
                                             expected_version=row["version"])
            step = dict(id="write", app=PROVIDER, action=name, effect="write", version=1,
                        timeout_ms=4500, signature=signature(actions[name]),
                        args={"$from": "input", "path": ["request"]})
            # A new Review is required even after a previous successful write.
            # The application retains the business receipt, not our transient grant.
            with Workflow(client, {"version": 1, "steps": [step]}, {"request": args},
                          root/name, secrets.token_bytes(32)) as flow:
                require(await flow.advance() == "approval")
                review = flow.review
                require(review.args == args and review.generation == actions[name]["generation"])
                send(op_id, "draft" if fresh else "created", count if fresh else row["count"])
                require(receive() == {"op_id": op_id, "confirm": name})
                before = await status()
                if before != row:
                    require(before["status"] in ("changed", "undone"))
                    row = before
                    break
                result = await flow.advance(approval=review)
                observed = await status()
                if result == "completed":
                    answer = flow.outputs["write"]
                    require(answer["op_id"] == op_id and answer["receipt"] == observed["receipt"])
                    require(answer == observed or observed["status"] in ("changed", "undone"))
                else:
                    # A transport error is not permission to replay a write.
                    # Reopen the app for an independent status-only query.
                    raise RuntimeError("Unverified write")
                require(observed["status"] in (("created", "changed", "undone") if fresh else
                                                ("changed", "undone")))
                if not fresh:
                    require(observed["receipt"] == args["receipt"])
                elif observed["status"] == "created":
                    require(observed["count"] == count)
                row = observed
        send(op_id, row["status"], row["count"])


def main():
    os.umask(0o077)
    source = receive()
    require(isinstance(source, dict) and source.keys() == {"op_id", "title", "items"})
    require(isinstance(source["op_id"], str) and re.fullmatch(
        r"[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}", source["op_id"]))
    require(isinstance(source["items"], list) and len(source["items"]) <= 150)
    for text, cap in [(source["title"], 72)] + [(s, 90) for s in source["items"]]:
        require(isinstance(text, str) and text.strip() and len(text) <= cap and
                not re.search(r"[\x00-\x1f\x7f-\x9f\u2028-\u202e\u2066-\u2069\ud800-\udfff]", text))
    base = Path(os.environ.get("XDG_DATA_HOME") or Path.home()/".local/share")
    require(base.is_absolute())
    base.mkdir(mode=0o700, parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="td-inbox-", dir="/tmp") as tmp, ExitStack() as stack:
        root = Path(tmp)
        grant = private_apps(stack, root, base.resolve()/"tandem-inbox")
        asyncio.run(drive(root, grant, source))


if __name__ == "__main__":
    try:
        main()
    except (EOFError, BrokenPipeError):
        pass
    except Exception:
        sys.exit("Inbox operation not verified")
