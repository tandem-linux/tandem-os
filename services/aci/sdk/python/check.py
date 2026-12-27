"""Isolated end-to-end checks against the real ACI manager, CLI and Rust provider."""
import asyncio
from contextlib import ExitStack
import hashlib
import json
import os
from pathlib import Path
import secrets
import shutil
import subprocess
import sys
import tempfile
import time

from groups import APP
from tandem_aci import CallError, Session

HERE = Path(__file__).resolve().parent
PROBE = "org.example.IntegrationProbe"
RUST = "org.example.Normalizer"
SAMPLE = {"lines": ["计划：订票", "资料：清单", "计划：确认酒店"]}
EXPECTED = [{"label": "计划", "items": ["订票", "确认酒店"]}, {"label": "资料", "items": ["清单"]}]


async def rejected(code, request):
    try:
        await request
    except CallError as error:
        assert error.code == code, error.data
        return error
    raise AssertionError(f"Expected {code}")


async def discover(reader, app):
    async with asyncio.timeout(8):
        while not await reader.search_apps(app):
            await asyncio.sleep(.03)


async def interoperability(reader, binaries):
    for name in APP, RUST:
        await discover(reader, name)
    actions = await reader.list_actions(APP)
    assert [a["id"] for a in actions] == ["group"]
    detail = await reader.describe_action(APP, "group")
    assert detail["effect"] == "read" and detail["scope"] == "global"
    assert await reader.call_action(detail, SAMPLE) == EXPECTED
    assert await reader.call_action(detail, {"lines": ["A=1"], "separator": "="}) == [
        {"label": "A", "items": ["1"]}]
    await rejected("InvalidArguments", reader.call_action(detail, {}))
    await rejected("InvalidArguments", reader.call_action(detail, {"lines": [3]}))
    error = await rejected("ProviderFailed", reader.call_action(detail, {"lines": ["bad"]}))
    assert error.suberr == {"code": "MissingLabelOrItem", "line": 1}
    async with Session() as guest:
        assert await guest.search_apps(APP) == []
        await rejected("AccessDenied", guest.describe_action(APP, "group"))
        await rejected("AccessDenied", guest.call_action(detail, SAMPLE))

    # Python client → native Rust SDK provider.
    normalizer = await reader.describe_action(RUST, "normalize")
    assert await reader.call_action(normalizer, {"text": "  tandem  ACI  "}) == "tandem ACI"
    # Native Rust SDK caller → Python process running the actual example.
    cli = await asyncio.create_subprocess_exec(
        binaries / "aci-cli", "invoke", APP, "group", json.dumps(SAMPLE, ensure_ascii=False),
        stdout=asyncio.subprocess.PIPE)
    output, _ = await asyncio.wait_for(cli.communicate(), 8)
    assert cli.returncode == 0 and json.loads(output) == EXPECTED
    print("PASS Python ↔ Rust SDK discovery, registration, defaults, invocation and denial")


async def exercise(reader, provider):
    # These test-only actions never touch data or make external changes.
    empty = {"type": "object", "properties": {}, "required": [], "additionalProperties": False}
    manifest = {
        "id": PROBE, "name": "Integration test", "actions": [
            {"id": method, "name": method, "input": empty, "output": {"type": "boolean"},
             "effect": "write" if method == "write" else "read",
             "scope": "instance" if method == "observe" else "global"}
            for method in ("observe", "slow", "private", "wrong", "write")],
        "instances": [{"id": "pane", "label": "Sample", "revision": 3}],
    }
    started, cancelled = asyncio.Event(), asyncio.Event()

    async def handler(call):
        if call["action"] == "private":
            raise RuntimeError("internal diagnostic from fixture")
        if call["action"] == "wrong":
            return {"wrong": True}
        if call["action"] == "slow":
            started.set()
            try:
                await asyncio.sleep(10)
            except asyncio.CancelledError:
                cancelled.set()
                raise
        return call["action"] == "observe" and call["instance"] == "pane" and call["revision"] == 3

    unlisted = dict(manifest, id="org.example.Unlisted")
    await provider.register(unlisted, handler)
    assert not await reader.search_apps(unlisted["id"])
    await rejected("ProviderNotAllowed", reader.describe_action(unlisted["id"], "slow"))
    await provider.unregister(unlisted["id"])
    await provider.register(manifest, handler)
    assert not any(a["id"] == "write" for a in await reader.list_actions(PROBE))
    error = await rejected("AccessDenied", reader.describe_action(PROBE, "write"))
    assert error.outcome == "not_started"
    observe = await reader.describe_action(PROBE, "observe")
    assert await reader.call_action(observe, {}, instance="pane") is True
    private = await reader.describe_action(PROBE, "private")
    error = await rejected("ProviderFailed", reader.call_action(private, {}))
    assert "suberr" not in error.data and "internal diagnostic" not in str(error)
    wrong = await reader.describe_action(PROBE, "wrong")
    await rejected("InvalidResult", reader.call_action(wrong, {}))
    slow = await reader.describe_action(PROBE, "slow")
    await rejected("Timeout", reader.call_action(slow, {}, timeout_ms=300))
    await asyncio.wait_for(cancelled.wait(), 2)
    started.clear()
    cancelled.clear()
    pending = asyncio.create_task(reader.call_action(slow, {}, request_id="pending"))
    await asyncio.wait_for(started.wait(), 2)
    assert await reader.call_action(observe, {}, instance="pane")
    assert await reader.cancel("pending")
    await rejected("Cancelled", pending)
    await asyncio.wait_for(cancelled.wait(), 2)
    started.clear()
    cancelled.clear()
    pending = asyncio.create_task(reader.call_action(slow, {}))
    await asyncio.wait_for(started.wait(), 2)
    pending.cancel()
    try:
        await pending
    except asyncio.CancelledError:
        pass
    else:
        raise AssertionError("A cancelled client operation returned a response")
    await asyncio.wait_for(cancelled.wait(), 2)
    await provider.unregister(PROBE)
    assert not await reader.search_apps(PROBE)
    await provider.register(manifest, handler)
    await rejected("StaleProvider", reader.call_action(observe, {}, instance="pane"))
    print("PASS admission, instance binding, private errors, result schema, timeout, cancellation and stale generation")


def stop(proc):
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(3)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()


def check(root, binaries, *, workflow=False):
    python = root / "provider-python"
    # Scope the interpreter rule to a disposable copy in this isolated fixture.
    shutil.copyfile(Path(sys.executable).resolve(), python)
    python.chmod(0o700)
    env = {"LANG": "C.UTF-8", "PATH": os.defpath, "ACI_TRANSPORT": "uds", "ACI_LOG": "error"}
    for key in ("HOME", "XDG_RUNTIME_DIR", "XDG_CONFIG_HOME", "XDG_STATE_HOME"):
        (root / key).mkdir(mode=0o700)
        env[key] = str(root / key)
    cli = binaries / "aci-cli"
    normalizer = binaries / "cli-normalizer"
    grant = secrets.token_hex(24)
    policy = root / "XDG_CONFIG_HOME/aci/config.toml"
    policy.parent.mkdir(mode=0o700)
    policy.touch(mode=0o600)
    with policy.open("w") as stream:
        for app, exe in ((APP, python), (PROBE, python), (RUST, normalizer)):
            print("[[providers]]", f"id={json.dumps(app)}", f"executable={json.dumps(str(exe))}",
                  f'sha256="{hashlib.sha256(exe.read_bytes()).hexdigest()}"', sep="\n", file=stream)
        print('[[clients]]\nname="rust-cli"\naccess=["read"]', file=stream)
        print("executable=" + json.dumps(str(cli)), file=stream)
        access = ["read", "write"] if workflow else ["read"]
        print('[[clients]]\nname="python-fixture"\naccess=' + json.dumps(access), file=stream)
        print("token=" + json.dumps(grant), file=stream)

    with ExitStack() as jobs:
        def launch(*args):
            p = subprocess.Popen(args, cwd=root, env=env, stdin=subprocess.DEVNULL)
            jobs.callback(stop, p)
            return p

        manager = launch(binaries / "aci-manager", "--uds-only")
        deadline = time.monotonic() + 8
        endpoint = root / "XDG_RUNTIME_DIR/aci/manager.sock"
        while not endpoint.is_socket() or endpoint.stat().st_mode & 0o777 != 0o600:
            if manager.poll() is not None or time.monotonic() > deadline:
                raise RuntimeError("Private manager unavailable")
            time.sleep(.02)
        launch(python, "-Bs", HERE / "groups.py")
        launch(normalizer, "--aci-serve-uds")
        # Only the isolated test client receives this profile's temporary grant.
        script = HERE / ("check_workflow.py" if workflow else "check.py")
        subprocess.run([python, "-Bs", script, "--client", binaries],
                       cwd=root, env=env, input=grant, text=True, check=True, timeout=30)


async def client():
    async with Session() as reader, Session() as app:
        grant = await reader.authenticate(sys.stdin.read())
        assert grant["can_read"] and not grant["can_write"]
        await interoperability(reader, Path(sys.argv[2]))
        await exercise(reader, app)


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--client":
        asyncio.run(client())
    else:
        path = Path(sys.argv[1] if len(sys.argv) > 1 else os.environ.get(
            "ACI_BIN_DIR", HERE.parents[1] / "target/release")).resolve()
        with tempfile.TemporaryDirectory(dir="/tmp", prefix="aci-py-") as tmp:
            check(Path(tmp), path)
