"""Exercise the workflow runner against a private manager and three real providers."""
import asyncio
from contextlib import contextmanager
from dataclasses import replace
import json
import os
from pathlib import Path
import secrets
import sys
import tempfile

from check import APP, HERE, PROBE, RUST, check, discover
from tandem_aci import Session
from workflow import PlanError, Workflow, signature
from workflow_example import NORMALIZE_GROUP, run

TEXT = {"type": "string"}
KEY = secrets.token_bytes(32)
DATA = {"line": "  计划：   workshop   sample  "}
ROOT = Path("runs")


def fields(**props):
    return {"type": "object", "properties": props, "additionalProperties": False,
            "required": [k for k, v in props.items() if "default" not in v]}


class Board:
    """Test-only in-memory application. Every change has a provider-owned receipt."""

    def __init__(self):
        self.entries = {}
        self.rollback = []
        self.accept_undo = True
        self.started = asyncio.Event()
        self.manifest = {
            "id": PROBE, "name": "Board", "instances": [{"id": "pane", "label": "One", "revision": 9}],
            "actions": [
                {"id": name, "name": name, "effect": "write", "scope": "instance",
                 "input": fields(text=TEXT, meta=fields(tag=dict(TEXT, default="demo"))),
                 "output": fields(receipt=TEXT)} for name in ("save", "delay")
            ] + [
                {"id": "undo", "name": "undo", "effect": "write", "scope": "instance",
                 "input": fields(receipt=TEXT), "output": {"type": "boolean"}},
                {"id": "latest", "name": "latest", "effect": "read", "scope": "instance",
                 "input": fields(), "output": fields(receipt=TEXT)},
            ],
        }

    async def __call__(self, req):
        assert req["instance"] == "pane" and req["revision"] == 9
        if req["action"] == "latest":
            return {"receipt": next(reversed(self.entries))}
        if req["action"] == "undo":
            if not self.accept_undo:
                return False
            receipt = req["args"]["receipt"]
            del self.entries[receipt]
            self.rollback.append(receipt)
            return True
        assert req["args"]["meta"]["tag"] == "demo"
        receipt = secrets.token_hex(16)
        self.entries[receipt] = req["args"]["text"]
        if req["action"] == "delay":
            self.started.set()
            await asyncio.sleep(10)
        return {"receipt": receipt}


def save(name, *, action="save", text="synthetic", timeout=3000):
    return {
        "id": name, "app": PROBE, "action": action, "instance": "pane", "version": 1,
        "effect": "write", "args": {"text": text, "meta": {}}, "timeout_ms": timeout,
        "compensate": {
            "app": PROBE, "action": "undo", "version": 1, "effect": "write", "instance": "pane",
            "args": {"receipt": {"$from": name, "path": ["receipt"]}},
            "expect": {"path": [], "equals": True},
        },
    }


def plan(*steps):
    return {"version": 1, "steps": list(steps)}


@contextmanager
def refused(code):
    try:
        yield
    except PlanError as exc:
        assert str(exc) == code
    else:
        raise AssertionError("Unsafe transition accepted")


async def normal(client, board):
    assert await run(client, ROOT / "groups", KEY, DATA["line"]) == [
        {"label": "计划", "items": ["workshop sample"]}]
    assert await run(client, ROOT / "blank", KEY, "   ") == []
    # Two writes followed by a structurally valid call that the provider refuses.
    first = save("first", text={"$from": "groups", "path": [0, "items", 0]})
    first["signature"] = signature(await client.describe_action(PROBE, "save"))
    wrong = {"id": "bad", "app": APP, "action": "group", "effect": "read", "version": 1,
             "args": {"lines": ["no label"]}}
    recipe = plan(*NORMALIZE_GROUP["steps"], first, save("second"), wrong)
    path = ROOT / "main"
    with Workflow(client, recipe, DATA, path, KEY) as flow:
        assert await flow.advance() == "ready" and await flow.advance() == "ready"
        assert await flow.advance() == "approval" and not board.entries
        preview = flow.review
        assert preview.args == {"text": "workshop sample", "meta": {"tag": "demo"}}
        assert preview.instance == "pane" and preview.revision == 9 and preview.generation
        assert "workshop" not in repr(preview)
        preview.args["text"] = "changed"  # snapshots are independent
        for fake in (None, replace(preview, action="undo"), replace(preview, generation="old"),
                     replace(preview, revision=4), replace(preview, _payload=b"{}")):
            with refused("WrongApproval"):
                await flow.advance(approval=fake)
        assert not board.entries
        assert await flow.advance(approval=preview) == "ready"
        assert list(board.entries.values()) == ["workshop sample"]
        assert await flow.advance() == "approval"
        stale = flow.review
        saved = flow.outputs
        record = (path / "record").read_bytes()
        assert all(x not in record for x in (b"workshop", b"receipt", preview.generation.encode(),
                                              saved["first"]["receipt"].encode(), KEY))
        assert (path / "record").stat().st_mode & 0o777 == 0o600
        try:
            Workflow(client, recipe, DATA, path, KEY, restore=saved)
        except BlockingIOError:
            pass
        else:
            raise AssertionError("Two simultaneous drivers")
    with refused("WrongPlanOrInputs"):
        Workflow(client, recipe, {"line": "other"}, path, KEY, restore=saved)
    with refused("WrongReceipt"):
        Workflow(client, recipe, DATA, path, KEY, restore=dict(saved, clean="changed"))
    with refused("InvalidRecord"):
        Workflow(client, recipe, DATA, path, secrets.token_bytes(32), restore=saved)
    with Workflow(client, recipe, DATA, path, KEY, restore=saved) as flow:
        assert flow.step == "second" and flow.review is None
        with refused("WrongApproval"):
            await flow.advance(approval=stale)
        assert await flow.advance() == "approval"
        assert await flow.advance(approval=flow.review) == "ready"
        assert await flow.advance() == "failed" and flow.error == "CallRejected"
        expected = list(reversed(board.entries))
        assert flow.compensate() == "ready"
        for index, receipt in enumerate(expected):
            assert await flow.advance() == "approval"
            assert flow.review.compensating and flow.review.args == {"receipt": receipt}
            want = "compensated" if index == 1 else "ready"
            assert await flow.advance(approval=flow.review) == want
        assert board.rollback == expected and not board.entries
    print("PASS Rust normalization → Python grouping → approved writes, private recovery and reverse undo")


async def delayed(client, board):
    recipe = plan(save("slow", action="delay", timeout=300))
    path = ROOT / "slow"
    with Workflow(client, recipe, DATA, path, KEY) as flow:
        assert await flow.advance() == "approval"
        assert await flow.advance(approval=flow.review) == "uncertain"
        assert len(board.entries) == 1
    with Workflow(client, recipe, DATA, path, KEY, restore={}) as flow:
        assert flow.status == "uncertain" and flow.review is None
        for operation in (flow.retry, flow.cancel, flow.compensate):
            with refused("InvalidTransition"):
                operation()
        with refused("InvalidTransition"):
            await flow.advance()
        latest = await client.describe_action(PROBE, "latest")
        result = await client.call_action(latest, {}, instance="pane")
        assert await flow.reconcile(applied=True, result=result) == "completed"
        assert flow.compensate() == "ready"
        assert await flow.advance() == "approval"
        board.accept_undo = False
        assert await flow.advance(approval=flow.review) == "uncertain"
        assert flow.compensating and result["receipt"] in board.entries
        assert await flow.reconcile(applied=False) == "cancelled"
        board.accept_undo = True
        assert flow.retry() == "ready" and await flow.advance() == "approval"
        assert await flow.advance(approval=flow.review) == "compensated"
    assert not board.entries
    board.started.clear()
    with Workflow(client, plan(save("stop", action="delay")), DATA, ROOT / "stop", KEY) as flow:
        assert await flow.advance() == "approval"
        assert flow.cancel() == "cancelled" and not board.entries
        assert flow.retry() == "ready" and await flow.advance() == "approval"
        task = asyncio.create_task(flow.advance(approval=flow.review))
        await asyncio.wait_for(board.started.wait(), 2)
        flow.cancel()
        try:
            await task
        except asyncio.CancelledError:
            pass
        else:
            raise AssertionError("Client cancellation was ignored")
        assert flow.status == "uncertain" and len(board.entries) == 1
    print("PASS timeout, explicit reconciliation, negative undo receipt, denial and cancellation")


async def interrupted(client, board, token):
    board.started.clear()
    path = ROOT / "crash"
    worker = await asyncio.create_subprocess_exec(
        sys.executable, "-Bs", Path(__file__).resolve(), "--worker", stdin=asyncio.subprocess.PIPE)
    try:
        worker.stdin.write(json.dumps([token, KEY.hex()]).encode())
        await worker.stdin.drain()
        worker.stdin.close()
        await asyncio.wait_for(board.started.wait(), 3)
    finally:
        if worker.returncode is None:
            worker.kill()
        await worker.wait()
    with Workflow(client, plan(save("slow", action="delay")), {}, path, KEY, restore={}) as flow:
        assert flow.status == "uncertain" and flow.error == "VerifyWrite"
        with refused("InvalidTransition"):
            await flow.advance()
        assert token.encode() not in (path / "record").read_bytes()
    print("PASS client killed after dispatch, private recovery on a separate connection, replay blocked")


async def boundaries(client, provider, board):
    writes = len(board.entries)
    for recipe in (
        plan(save("fwd", text={"$from": "future"})), plan(save("input")),
        plan(dict(save("a"), compensate=dict(save("a")["compensate"], app=APP))),
        plan(dict(save("a"), compensate=dict(save("a")["compensate"], args={"receipt": "other"}))),
        plan(dict(save("a"), when={"left": 1, "op": "eval", "right": "code"})),
    ):
        with refused("InvalidPlan"):
            Workflow(client, recipe, DATA, ROOT / "invalid", KEY)
    async with Session() as guest:
        with Workflow(guest, plan(save("w")), {}, ROOT / "guest", KEY) as flow:
            assert await flow.advance() == "failed" and flow.error == "Unavailable"
    unpaired = save("irreversible")
    del unpaired["compensate"]
    for i, wrong in enumerate(({"signature": "0" * 64}, {"version": 2}, {"instance": "other"},
                               {"args": {"text": 1, "meta": {}}}, {"action": "latest"})):
        with Workflow(client, plan(dict(unpaired, **wrong)), {}, ROOT / str(i), KEY) as flow:
            assert await flow.advance() == "failed" and flow.review is None
    assert len(board.entries) == writes
    with Workflow(client, plan(unpaired), {}, ROOT / "barrier", KEY) as flow:
        assert await flow.advance() == "approval"
        assert await flow.advance(approval=flow.review) == "completed"
        assert flow.compensate() == "blocked" and flow.error == "Irreversible"
        writes += 1
    with Workflow(client, plan(save("w")), {}, ROOT / "stale", KEY) as flow:
        assert await flow.advance() == "approval"
        original = flow.review
        await provider.unregister(PROBE)
        board.manifest["instances"][0]["revision"] += 1
        await provider.register(board.manifest, board)
        assert await flow.advance(approval=original) == "failed" and flow.error == "StaleTarget"
        assert len(board.entries) == writes
    print("PASS grant, plan, schema, signature, generation and instance revision checks")


async def main():
    async with Session() as client:
        if sys.argv[1] == "--worker":
            token, key = json.load(sys.stdin)
            await client.authenticate(token)
            with Workflow(client, plan(save("slow", action="delay")), {}, ROOT / "crash",
                          bytes.fromhex(key)) as flow:
                assert await flow.advance() == "approval"
                await flow.advance(approval=flow.review)
            return
        token = sys.stdin.read()
        grant = await client.authenticate(token)
        assert grant["can_read"] and grant["can_write"]
        ROOT.mkdir(mode=0o700)
        board = Board()
        async with Session() as provider:
            await provider.register(board.manifest, board)
            for app in RUST, APP, PROBE:
                await discover(client, app)
            await normal(client, board)
            await delayed(client, board)
            await interrupted(client, board, token)
            await boundaries(client, provider, board)


if __name__ == "__main__":
    if not __debug__:
        sys.exit("This test needs assertions")
    if len(sys.argv) > 1 and sys.argv[1] in ("--worker", "--client"):
        asyncio.run(main())
    else:
        binaries = Path(sys.argv[1] if len(sys.argv) > 1 else os.environ.get(
            "ACI_BIN_DIR", HERE.parents[1] / "target/release")).resolve()
        with tempfile.TemporaryDirectory(dir="/tmp", prefix="aci-flow-") as tmp:
            check(Path(tmp), binaries, workflow=True)
