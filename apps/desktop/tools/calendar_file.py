"""One calendar event, one local iCalendar file and a private ACI approval."""
import asyncio
from contextlib import ExitStack
from datetime import date, datetime, timezone
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import select
import stat
import sys
import tempfile
import uuid

HERE = Path(__file__).resolve()
sys.path.insert(0, str(HERE.parent))
from private_aci import discover, private_apps, require
from markdown_tasks import _directory, _exists, _match, _move, _stage
from tandem_aci import Session
from workflow import Workflow, signature

APP = "org.tandem.CalendarFile"
TEXT = {"type": "string"}


def record(**fields):
    return {"type": "object", "properties": fields, "required": list(fields),
            "additionalProperties": False}


MANIFEST = {
    "id": APP, "name": "日历文件", "description": "核对、导出或归档一条选定提醒的 iCalendar 文件。",
    "actions": [
        {"id": name, "name": label, "version": 1, "scope": "global",
         "effect": "read" if name == "get_status" else "write",
         "input": record(scope_id=TEXT) if name == "get_status" else record(scope_id=TEXT, op_id=TEXT),
         "output": record(op_id=TEXT, status={"type": "string", "enum": [
             "draft", "created", "undone", "changed", "interrupted"]})}
        for name, label in [("get_status", "核对日历文件"), ("export", "确认导出"), ("archive", "撤销导出")]
    ],
}


def validate(event):
    require(isinstance(event, dict) and event.keys() == {"date", "time", "text", "source"}
            and all(isinstance(v, str) for v in event.values()))
    require(date.fromisoformat(event["date"]).isoformat() == event["date"])
    require(not event["time"] or re.fullmatch(r"(?:[01][0-9]|2[0-3]):[0-5][0-9]", event["time"]))
    require(re.fullmatch("[0-9a-f]{64}", event["source"]))
    text = event["text"]
    require(0 < len(text) <= 140 and text.strip() == text and
            not re.search(r"[\x00-\x1f\x7f-\x9f\u200b-\u200f\u2028-\u202e\u2066-\u2069\ufeff]", text))


def icalendar(event, op):
    # Preserve the calendar's floating local time. Untimed entries use a
    # whole-day DATE and intentionally have no alarm or invented hour.
    validate(event)
    require(str(uuid.UUID(op, version=4)) == op)
    text = event["text"].replace("\\", "\\\\").replace(",", "\\,").replace(";", "\\;")
    day, clock = event["date"].replace("-", ""), event["time"].replace(":", "")
    lines = ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//Tandem//Local Calendar//ZH",
             "BEGIN:VEVENT", "UID:"+op+"@tandem.invalid",
             "DTSTAMP:"+datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ"),
             "DTSTART:"+day+"T"+clock+"00" if clock else "DTSTART;VALUE=DATE:"+day,
             "SUMMARY:"+text, "TRANSP:TRANSPARENT"]
    if clock:
        lines += ["BEGIN:VALARM", "ACTION:DISPLAY", "TRIGGER:PT0S", "DESCRIPTION:"+text, "END:VALARM"]
    lines += ["END:VEVENT", "END:VCALENDAR"]
    # RFC 5545 folds at 75 octets, including the continuation space.
    output = bytearray()
    for line in lines:
        used = 0
        for char in line:
            raw = char.encode()
            if used+len(raw) > 75:
                output.extend(b"\r\n ")
                used = 1
            output.extend(raw)
            used += len(raw)
        output.extend(b"\r\n")
    return bytes(output)


def read_meta(state, name):
    fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=state)
    with os.fdopen(fd, "rb") as f:
        info = os.fstat(fd)
        require(stat.S_ISREG(info.st_mode) and stat.S_IMODE(info.st_mode) == 0o600 and
                info.st_uid == os.geteuid() and info.st_nlink == 1 and info.st_size <= 2048)
        return json.loads(f.read(2049))


def publish_meta(state, name, data):
    temp = secrets.token_hex(16)+".tmp"
    _stage(state, temp, json.dumps(data).encode(), 0)
    _move(state, temp, state, name)


class CalendarFile:
    def __init__(self, home, event, active):
        validate(event)
        require(home.is_absolute() and home != Path("/"))
        self.base = home/"Documents/Tandem/Calendar"
        self.event = event
        self.active = active
        self.op = str(uuid.uuid4())
        # Manual calendar rows have no IDs. Identical manual rows are rejected
        # in the desktop, and recreating one resolves to its prior receipt.
        self.key = hashlib.sha256(json.dumps(event, sort_keys=True).encode()).hexdigest()

    def check(self, root, state, archive):
        if state is None or not _exists(state, self.key+".json"):
            return "draft", None
        meta = read_meta(state, self.key+".json")
        op = meta["op"]
        require(meta["key"] == self.key and str(uuid.UUID(op, version=4)) == op
                and 0 < meta["size"] < 4096)
        self.op = op
        name = op+".ics"
        if meta["dev"] != os.fstat(root).st_dev:
            return "changed", None
        if not _exists(state, self.key+".published"):
            # There is no definitive post-rename ctime. Do not infer a new
            # write grant, even if the file still looks exactly the same.
            return "interrupted", None
        meta["ctime"] = read_meta(state, self.key+".published")
        if not _exists(root, name) and _match(archive, name, meta, renamed=True) is not None:
            return "undone", None
        if _exists(archive, name) or _match(root, name, meta) is None:
            return "changed", None
        return "created", meta

    def run(self, action, expected=None):
        create = action == "export"
        require(action in ("export", "archive", "get_status") and self.active())
        with ExitStack() as stack:
            root = stack.enter_context(_directory(self.base, create))
            if root is None:
                require(action == "get_status")
                return "draft"
            fcntl.flock(root, fcntl.LOCK_EX | fcntl.LOCK_NB)
            state = stack.enter_context(_directory(self.base/".state", create))
            archive = stack.enter_context(_directory(self.base/"archive", action == "archive"))
            status, meta = self.check(root, state, archive)
            if action == "get_status":
                return status
            require(self.op == expected and self.active())
            name = expected+".ics"
            if create:
                require(status == "draft" and not _exists(root, name) and not _exists(archive, name)
                        and not _exists(state, self.key+".published"))
                pending = expected+".pending"
                meta = _stage(state, pending, icalendar(self.event, expected), 1)
                meta.update(op=expected, key=self.key, dev=os.fstat(state).st_dev)
                require(meta["dev"] == os.fstat(root).st_dev and self.active())
                publish_meta(state, self.key+".json", meta)
                require(_match(state, pending, meta) is not None and self.active())
                _move(state, pending, root, name)
                stamp = _match(root, name, meta, renamed=True)
                require(stamp is not None)
                publish_meta(state, self.key+".published", stamp)
            else:
                require(status == "created" and _match(root, name, meta) is not None and self.active())
                _move(root, name, archive, name)
                if _match(archive, name, meta, renamed=True) is None:
                    _move(archive, name, root, name)
                    return "changed"
            return self.check(root, state, archive)[0]


async def serve(fd, life):
    with os.fdopen(fd, "rb") as stream:
        scope = json.load(stream)
    poll = select.poll()
    poll.register(life, select.POLLHUP | select.POLLERR | select.POLLNVAL)
    store = CalendarFile(Path(scope["home"]), scope["event"], lambda: not poll.poll(0))
    expected = "get_status"
    committed = False

    async def handle(req):
        nonlocal expected, committed
        action, args = req["action"], req["args"]
        require(action == expected and args["scope_id"] == scope["id"])
        expected = None
        status = store.run(action, args.get("op_id"))
        if action != "get_status":
            committed = True
            expected = "get_status"
        elif not committed:
            expected = {"draft": "export", "created": "archive"}.get(status)
        return {"status": status, "op_id": store.op}

    async with Session() as provider:
        await provider.register(MANIFEST, handle)
        await provider.closed.wait()


def receive():
    raw = sys.stdin.buffer.readline(4097)
    require(raw and len(raw) <= 4096 and raw.endswith(b"\n"))
    return json.loads(raw)


async def drive(root, grant, scope):
    async with Session() as client:
        await client.authenticate(grant)
        actions = await discover(client, MANIFEST)
        ref = {"scope_id": scope}
        row = await client.call_action(actions["get_status"], ref, timeout_ms=5000)
        write = {"draft": "export", "created": "archive"}.get(row["status"])
        if not write:
            print(json.dumps(row), flush=True)
            return
        op = row["op_id"]
        args = dict(ref, op_id=op)
        step = dict(id="commit", app=APP, action=write, effect="write", version=1,
                    signature=signature(actions[write]), timeout_ms=8000,
                    args={"$from": "input", "path": ["request"]})
        with Workflow(client, {"version": 1, "steps": [step]}, {"request": args},
                      root/"workflow", secrets.token_bytes(32)) as flow:
            require(await flow.advance() == "approval")
            approval = flow.review
            require(approval.args == args and approval.generation == actions[write]["generation"])
            print(json.dumps(row), flush=True)
            require(receive() == {"op_id": op, "confirm": write})
            require(await flow.advance(approval=approval) == "completed")
            result = await client.call_action(actions["get_status"], ref, timeout_ms=5000)
            require(result == flow.outputs["commit"] and result["op_id"] == op)
            print(json.dumps(result), flush=True)


def main():
    os.umask(0o077)
    if len(sys.argv) == 4 and sys.argv[1] == "serve":
        asyncio.run(serve(int(sys.argv[2]), int(sys.argv[3])))
        return
    require(len(sys.argv) == 1)
    event = receive()
    validate(event)
    with tempfile.TemporaryDirectory(prefix="td-ical-", dir="/tmp") as tmp, ExitStack() as stack:
        root = Path(tmp)
        scope = secrets.token_hex(24)
        fd, out = os.pipe()
        stack.callback(os.close, fd)
        raw = json.dumps({"home": str(Path.home()), "event": event, "id": scope}, ensure_ascii=False).encode()
        with os.fdopen(out, "wb") as stream:
            require(len(raw) <= 4096)
            stream.write(raw)
        life = os.dup(sys.stdin.fileno())
        stack.callback(os.close, life)
        grant = private_apps(stack, root, APP, HERE, str(fd), str(life), pass_fds=(fd, life))
        asyncio.run(drive(root, grant, scope))


if __name__ == "__main__":
    try:
        main()
    except Exception:
        sys.exit("Calendar file operation not verified")
