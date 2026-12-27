#!/usr/bin/env python3
"""Offline run_task checks only. Fake SDK replies, no MCP transport or desktop session."""
import asyncio
from contextlib import redirect_stdout
from io import StringIO
import json
from pathlib import Path
import runpy
from types import SimpleNamespace as Obj

run_task = runpy.run_path(str(Path(__file__).resolve().parents[1] / "tools/tandem_host.py"))["run_task"]
APP = "org.tandem.Windows"
SPLIT = dict(app="files", layout="left", pair="notes")
TOOLS = ("search_apps", "list_actions", "describe_action", "call_action")


class Session:
    def __init__(self, task, template=SPLIT, *, legacy=False, tiled=False, lost=None, local=False, change=None):
        self.photos = task in ("album", "split-album")
        self.split = task in ("split", "split-album")
        self.actions = {"get_context": "read"}
        if local:
            if task == "split":
                self.actions["request_layout"] = "write"
        elif task != "status":
            self.actions.update(request_layout="write", request_undo="write")
            if not legacy:
                self.actions["get_options"] = "read"
        if self.photos:
            self.actions["request_album"] = "write"
        self.template, self.tiled, self.lost = template, tiled, lost
        self.reads, self.writes = [], []
        self.local, self.change = local, change

    @property
    def held(self):
        # Only after the host has verified the initial application.
        return len(self.writes) == 1 and len(self.reads) == 2

    async def initialize(self):
        return Obj(serverInfo=Obj(name="aci-mcp"), protocolVersion="2025-06-18")

    async def list_tools(self):
        assert not (self.local and self.held), "local undo belongs to the user"
        hints = Obj(readOnlyHint=len(self.actions) == 1 or (self.held and self.change == "read-only"))
        return Obj(tools=[Obj(name=name, annotations=hints) for name in TOOLS])

    async def call_tool(self, name, args, *, read_timeout_seconds):
        if name == "search_apps":
            result = {"apps": [{"id": APP}]}
        elif name == "list_actions":
            assert args == {"app_id": APP}
            omitted = self.change if self.held else None
            result = {"actions": [{"id": a} for a in self.actions if a != omitted]}
        else:
            key = args["action_id"]
            assert args["app_id"] == APP and key in self.actions
            if name == "describe_action":
                result = dict(**args, effect=self.actions[key], scope="global", version=1,
                              input={"additionalProperties": False})
                if self.held and self.change == "schema-" + key:
                    result["version"] = 2
            else:
                assert name == "call_action"
                result = self.invoke(key, args["args"])
        return Obj(isError=False, structuredContent=result)

    def invoke(self, key, args):
        n = len(self.writes)
        change = self.change if self.held else None
        if self.local and self.held:
            n = 2  # User already restored the original layout in the desktop.
        revision = "abc"[n] * 32
        if self.actions[key] == "read":
            assert args == {}
            self.reads.append(key)
            left, right = ("left", "right") if self.tiled or (n == 1 and self.split) else ("free", "free")
            state = dict(active="files", revision=revision, undo_available=n == 1,
                         windows=[dict(app="files", layout=left), dict(app="notes", layout=right)])
            if self.photos:
                state.update(photo_count=2, album_visible=n == 1)
            if change == "layout":
                state["windows"][0]["layout"] = "max"
            elif isinstance(change, dict):
                state.update(change)
            if key == "get_options":
                choices = [] if n == 1 else [self.template]
                phase = "undo_only" if state["undo_available"] else "ready"
                if change in ("busy", "unavailable"):
                    phase = change
                state["options"] = dict(phase=phase,
                                        splits=[] if self.photos else choices)
                if self.photos:
                    state["options"]["albums"] = choices
            return state
        self.writes.append(key)
        if n == 0:
            request = {"split_notes": self.split} if self.photos else SPLIT
            assert key == ("request_album" if self.photos else "request_layout")
            assert args == dict(request, revision=revision)
            if self.lost == "timeout":
                raise TimeoutError("simulated dropped response")
            return dict(status="applied", receipt="" if self.lost else "d"*32, revision="b"*32)
        assert n == 1 and key == "request_undo" and args == dict(revision=revision, receipt="d"*32)
        return dict(status="undone", receipt="", revision="c"*32)


async def check(task, expected, writes=(), **options):
    session = Session(task, **options)
    stream = StringIO()
    with redirect_stdout(stream):
        try:
            await run_task(session, task, None if session.local else 0)
        except (RuntimeError, TimeoutError) as error:
            assert type(error) is expected, error
        else:
            assert json.loads(stream.getvalue().splitlines()[-1])["stage"] == expected
    assert session.writes == list(writes)
    stages = [json.loads(line)["stage"] for line in stream.getvalue().splitlines()]
    assert stages.count("confirm-undo") == writes.count("request_undo"), stages
    read = "get_options" if "get_options" in session.actions else "get_context"
    assert session.reads and set(session.reads) == {read}


async def main():
    for template in (dict(SPLIT, pair="settings"), dict(SPLIT, extra=True)):
        await check("split", RuntimeError, template=template)
    for task, flag in (("album", 0), ("split-album", 1)):
        await check(task, RuntimeError, template={"split_notes": flag})
        await check(task, RuntimeError, template={"split_notes": bool(flag), "extra": True})
        await check(task, "restored", ("request_album", "request_undo"), template={"split_notes": bool(flag)})
    await check("split", "unchanged", tiled=True)
    await check("status", "verified", legacy=True)
    for legacy in (True, False):
        await check("split", "restored", ("request_layout", "request_undo"), legacy=legacy)
        await check("split", "released", ("request_layout",), legacy=legacy, change="request_undo")
        for change in ("layout", {"active": "notes"}, {"revision": "f"*32}, {"undo_available": False}):
            await check("split", "user-took-over", ("request_layout",), legacy=legacy, change=change)
    for change in ("get_options", "busy"):
        await check("split", "released", ("request_layout",), change=change)
    for change in ("schema-request_undo", "schema-get_options", "read-only", "unavailable"):
        await check("split", RuntimeError, ("request_layout",), change=change)
    for change in ({"photo_count": 3}, {"album_visible": False}):
        await check("split-album", "user-took-over", ("request_album",),
                    template={"split_notes": True}, change=change)
    for task in ("split", "album", "split-album"):
        write = "request_layout" if task == "split" else "request_album"
        await check(task, "original-layout", (write,), local=True)
    await check("split", RuntimeError, ("request_layout",), lost="empty-receipt")
    await check("split", TimeoutError, ("request_layout",), lost="timeout")
    print("PASS offline host: strict templates, unchanged, legacy and options, no write retry")
    print("PASS undo: recheck grants, phase, focus, photos, layout and revision, local manual restore only")


if __name__ == "__main__":
    asyncio.run(main())
