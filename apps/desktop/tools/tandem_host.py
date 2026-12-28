"""A small local host for the official MCP Python SDK. Run with python -I."""
import argparse
import asyncio
from datetime import timedelta
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from time import monotonic

APP = "org.tandem.Windows"
LAUNCHER = Path(__file__).resolve().with_name("tandem-agent")
ACTIONS = {"get_context": "read", "get_options": "read", "request_layout": "write", "request_album": "write", "request_undo": "write"}
APPS = {"settings", "studio", "files", "notes"}
LAYOUTS = {"left", "right", "max", "free"}
OPAQUE = re.compile("[a-f0-9]{32}")


class WindowBusy(Exception):
    """An open menu, resizing or an animation temporarily hides context."""


def require(ok):
    if not ok:
        raise RuntimeError("Unexpected grant, stale selection or incomplete response")


def report(stage, **public):
    # Do not log prompts, revisions, receipts, errors from external tools or paths.
    print(json.dumps(dict(stage=stage, **public), ensure_ascii=False), flush=True)


async def run_task(session, task, hold):
    handshake = await session.initialize()
    require(handshake.serverInfo.name == "aci-mcp")

    async def tool(name, **args):
        result = await session.call_tool(name, args, read_timeout_seconds=timedelta(seconds=20))
        if result.isError and name == "call_action" and args["action_id"] in ("get_context", "get_options"):
            error = json.loads(result.content[0].text)
            if error.get("code") == "ProviderFailed" and error.get("suberr") == {"reason":"Unavailable"}:
                raise WindowBusy
        require(not result.isError and isinstance(result.structuredContent, dict))
        return result.structuredContent

    async def discover():
        tools = (await session.list_tools()).tools
        require(len(tools) == 4 and
                {t.name for t in tools} == {"search_apps", "list_actions", "describe_action", "call_action"})
        annotations = next(t for t in tools if t.name == "call_action").annotations
        require(annotations and annotations.readOnlyHint is (task == "status"))
        catalog = await tool("search_apps")
        require([a["id"] for a in catalog["apps"]] == [APP])
        ids = await tool("list_actions", app_id=APP)
        names = {a["id"] for a in ids["actions"]}
        require(len(names) == len(ids["actions"]))
        return names

    async def check_action(name):
        detail = await tool("describe_action", app_id=APP, action_id=name)
        require(detail["app_id"] == APP and detail["action_id"] == name and detail["effect"] == ACTIONS[name]
                and detail["scope"] == "global" and detail["version"] == 1
                and detail["input"]["additionalProperties"] is False)

    allowed = await discover()
    photos = task in ("album", "split-album")
    split = task in ("split", "split-album")
    # Request the least grant necessary. A host must not silently pick a
    # more permissive session or follow an unexpected provider.
    expected = {"get_context"}
    if hold is None:
        if task != "status":
            expected.add("request_album" if photos else "request_layout")
    elif task != "status":
        expected.update(("request_layout", "request_undo"))
        # Older providers return the fixed get_context projection only.
        if "get_options" in allowed:
            expected.add("get_options")
        if photos:
            expected.add("request_album")
    require(allowed == expected)
    for name in sorted(allowed):
        await check_action(name)
    report("discovered", protocol=handshake.protocolVersion, actions=sorted(allowed))

    async def call(action, **args):
        require(action in allowed)
        return await tool("call_action", app_id=APP, action_id=action, args=args)

    async def context(*, until=0):
        while True:
            try:
                if "get_options" in allowed:
                    state = await call("get_options")
                    phase = state["options"]["phase"]
                    if phase == "busy":
                        raise WindowBusy
                    require(phase == ("undo_only" if state["undo_available"] else "ready"))
                else:
                    state = await call("get_context")
                break
            except WindowBusy:
                if monotonic() >= until:
                    raise
                await asyncio.sleep(.3)
        rows = state["windows"]
        modes = {w["app"]:w["layout"] for w in rows}
        require(0 < len(rows) == len(modes) and set(modes) <= APPS and set(modes.values()) <= LAYOUTS
                and state["active"] in modes and OPAQUE.fullmatch(state["revision"])
                and type(state["undo_available"]) is bool)
        require(photos == ("photo_count" in state) == ("album_visible" in state))
        if photos:
            require(type(state["photo_count"]) is int and 0 <= state["photo_count"] <= 4
                    and type(state["album_visible"]) is bool)
        return state, modes

    state, before = await context(until=monotonic()+3)
    if task == "status":
        report("verified", active=state["active"], windows=before)
        return
    if hold is not None:
        report("waiting-for-selection")
    deadline = monotonic() + 45
    while True:
        require(not state["undo_available"] and not state.get("album_visible"))
        if (state["active"] in ("files", "notes") and (not split or {"files","notes"} <= before.keys())
                and (not photos or state["active"] == "files" and state["photo_count"] > 0)):
            break
        if hold is None:
            report("missing-input")
            return
        require(monotonic() < deadline)
        await asyncio.sleep(.5)
        state, before = await context(until=deadline)

    # Never execute an arbitrary offered template. The desired arguments
    # come from the local task, not from the listing or a generated string.
    change = dict(split_notes=split) if photos else dict(app="files", layout="left", pair="notes")
    if not photos and before["files"] == "left" and before["notes"] == "right":
        report("unchanged", windows=before)
        return
    if "get_options" in allowed:
        templates = state["options"]["albums" if photos else "splits"]
        require(isinstance(templates,list) and any(t == change and
                (not photos or t["split_notes"] is split) for t in templates))
    # No loop around a write, including a write with an uncertain outcome.
    report("confirm-apply")
    result = await call("request_album" if photos else "request_layout", revision=state["revision"], **change)
    require(result["status"] == "applied" and OPAQUE.fullmatch(result["receipt"]))
    after, actual = await context()
    wanted = dict(before, files="left", notes="right") if split else before
    require(actual == wanted and after["revision"] == result["revision"] != state["revision"]
            and after["undo_available"] and (not photos or after["album_visible"]))
    report("applied", windows=actual, album=photos)
    if hold is None:
        # Local requests leave undo to the user. Never send another write.
        until = monotonic() + 61
        while monotonic() < until:
            await asyncio.sleep(.45)
            try:
                current, modes = await context()
            except WindowBusy:
                break
            if current["revision"] != result["revision"] or not current["undo_available"]:
                if modes == before and not current.get("album_visible"):
                    report("original-layout", windows=modes, album=False)
                    return
                break
        report("released")
        return
    await asyncio.sleep(hold)
    # A previous receipt does not grant another write. Check the same profile
    # again, then read the latest state once, without downgrading to legacy.
    if await discover() != allowed:
        report("released")
        return
    await check_action("request_undo")
    await check_action("get_options" if "get_options" in allowed else "get_context")
    try:
        current, modes = await context()
    except WindowBusy:
        report("released")
        return
    if not (current["revision"] == result["revision"] and modes == actual and current["undo_available"]
            and current["active"] == after["active"] == state["active"]
            and current.get("album_visible") == after.get("album_visible")
            and current.get("photo_count") == after.get("photo_count") == state.get("photo_count")):
        report("user-took-over")
        return
    report("confirm-undo")
    undo = await call("request_undo", revision=result["revision"], receipt=result["receipt"])
    restored, modes = await context()
    require(undo["status"] == "undone" and not undo["receipt"]
            and undo["revision"] == restored["revision"] != result["revision"]
            and modes == before and not restored["undo_available"] and not restored.get("album_visible"))
    report("restored", windows=modes)


async def main(task, hold):
    # Only a live connection needs the SDK. Reject, busy, check-only and
    # cancelled requests never load it, even when started directly.
    from mcp import ClientSession, StdioServerParameters
    from mcp.client.stdio import stdio_client

    params = StdioServerParameters(command=str(LAUNCHER), args=["--current"] + ([] if hold is None else ["--wait"]),
        env={key:os.environ[key] for key in ("WAYLAND_DISPLAY", "XDG_RUNTIME_DIR")})
    async with stdio_client(params) as streams:
        async with ClientSession(*streams, read_timeout_seconds=timedelta(seconds=90)) as session:
            await run_task(session, task, hold)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("task", choices=["status", "split", "album", "split-album", "ask"], default="status", nargs="?")
    parser.add_argument("--runtime", type=Path)
    parser.add_argument("--node", type=Path)
    parser.add_argument("--prepared", choices=["split","split-album"],
                        help="A specific desktop button selected this layout. No prompt or model.")
    parser.add_argument("--check", action="store_true", help="Classify only, without discovering any windows.")
    parser.add_argument("--hold", type=int, choices=range(1, 31), default=5,
                        help="Seconds to wait before checking whether to propose undo.")
    opts = parser.parse_args()
    if opts.check and opts.task != "ask":
        parser.error("--check requires ask")
    try:
        desktop = opts.task == "ask"
        if opts.prepared:
            require(desktop and not opts.check and opts.runtime is None and opts.node is None)
            opts.task = opts.prepared
        elif desktop:
            # Private QProcess pipes. Inference must exit before discovery.
            sys.path.insert(0, str(LAUNCHER.parent))
            try:
                from local_plan import ModelBusy, classify
            finally:
                sys.path.pop(0)
            line = sys.stdin.buffer.readline(1024)
            require(line.endswith(b"\n") and opts.runtime.is_absolute() and opts.node.is_absolute())
            try:
                opts.task = classify(line[:-1].decode("utf-8"), opts.runtime, opts.node)
            except ModelBusy:
                report("stopped", reason="model-busy")
                sys.exit(75)
            except (TimeoutError, subprocess.TimeoutExpired):
                report("stopped", reason="inference-timeout")
                sys.exit(1)
            del line
        if desktop:
            report("planned", task=opts.task)
            if opts.task == "reject" or opts.check:
                sys.exit(0)
            require(sys.stdin.buffer.readline(8) == b"start\n")
            opts.hold = None
        asyncio.run(main(opts.task, opts.hold))
    except Exception:
        report("stopped")
        sys.exit("授权、会话或核对失败。请在本机检查当前状态，宿主不会重发操作。")
