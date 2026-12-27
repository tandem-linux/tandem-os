"""Python 3.11+ asyncio bindings for the Linux ACI v1 Unix socket protocol.

One Session is one connection. Explicitly close it on shutdown. An interrupted
connection never reuses a grant, rebinds an action, or replays a write.
"""
import asyncio
import contextlib
import json
import os
from pathlib import Path
import socket
import stat
import struct
from uuid import uuid4

LIMIT = 1024 * 1024
MAX_PENDING = 128


class CallError(Exception):
    """The manager's structured error, including optional outcome and suberr."""

    def __init__(self, data):
        self.data = data
        self.code = data["code"]
        self.outcome = data.get("outcome")
        self.suberr = data.get("suberr")
        super().__init__(data["message"])


class PublicError(Exception):
    """Provider errors are private unless explicitly wrapped in this class."""

    def __init__(self, detail):
        self.detail = detail
        super().__init__("The provider declined the request.")


def _encode(obj):
    return json.dumps(obj, ensure_ascii=False, allow_nan=False, separators=(",", ":")).encode()


def _socket_path():
    root = Path(os.environ["XDG_RUNTIME_DIR"])
    folder = root / "aci"
    path = folder / "manager.sock"
    if not root.is_absolute():
        raise ValueError("XDG_RUNTIME_DIR must be absolute")
    for item, kind, mode in ((root, stat.S_ISDIR, None), (folder, stat.S_ISDIR, 0o700),
                             (path, stat.S_ISSOCK, 0o600)):
        info = item.lstat()
        if (not kind(info.st_mode) or info.st_uid != os.geteuid()
                or info.st_mode & 0o022 or (mode and stat.S_IMODE(info.st_mode) != mode)):
            raise PermissionError("Expected the private ACI runtime and socket")
    return path


def _error(code, detail=None):
    message = "The provider could not complete the action."
    data = {"code": code, "message": message}
    if detail is not None:
        data["suberr"] = detail
    return {"error": {"code": -32000, "message": message, "data": data}}


class Session:
    """Use 'async with Session() as client' or 'async with Session() as app'."""

    def __init__(self):
        self._reader = self._writer = self._pump = None
        self._pending = {}
        self._jobs = {}
        self._handlers = {}
        self._next = 0
        self.changed = asyncio.Event()
        self.closed = asyncio.Event()

    async def __aenter__(self):
        if self._writer is not None:
            raise RuntimeError("Create a fresh Session to reconnect")
        self._reader, self._writer = await asyncio.open_unix_connection(_socket_path())
        peer = self._writer.get_extra_info("socket")
        _, uid, _ = struct.unpack("iII", peer.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12))
        if uid != os.geteuid():
            self._writer.close()
            raise PermissionError("Unexpected ACI manager UID")
        self._pump = asyncio.create_task(self._receive())
        return self

    async def __aexit__(self, *_):
        self._writer.close()
        self._pump.cancel()
        with contextlib.suppress(asyncio.CancelledError):
            await self._pump
        with contextlib.suppress(OSError):
            await self._writer.wait_closed()
        await asyncio.gather(*self._jobs.values(), return_exceptions=True)

    async def _send(self, msg):
        if self._writer is None or self._writer.is_closing():
            raise ConnectionError("The ACI session is closed")
        payload = _encode({"jsonrpc": "2.0", **msg})
        if len(payload) > LIMIT:
            raise ValueError("ACI frame exceeds 1 MiB")
        # A single write keeps the prefix and body together across concurrent calls.
        self._writer.write(len(payload).to_bytes(4, "big") + payload)
        await self._writer.drain()

    async def _rpc(self, method, **params):
        if len(self._pending) >= MAX_PENDING:
            raise CallError({"code": "Busy", "message": "Too many pending calls."})
        self._next += 1
        rid = self._next
        future = asyncio.get_running_loop().create_future()
        self._pending[rid] = future
        try:
            async with asyncio.timeout(30):
                await self._send({"id": rid, "method": method, "params": params})
                reply = await future
        finally:
            self._pending.pop(rid, None)
        if "error" in reply:
            raise CallError(reply["error"]["data"])
        return reply["result"]

    async def _receive(self):
        try:
            while True:
                size = int.from_bytes(await self._reader.readexactly(4), "big")
                if not 1 <= size <= LIMIT:
                    raise ValueError("Invalid ACI frame length")
                msg = json.loads((await self._reader.readexactly(size)).decode("utf-8"))
                if not isinstance(msg, dict) or msg.get("jsonrpc") != "2.0":
                    raise ValueError("Expected JSON-RPC 2.0")
                method = msg.get("method")
                if method is None:
                    if ("result" in msg) == ("error" in msg):
                        raise ValueError("Ambiguous ACI response")
                    future = self._pending.get(msg["id"])
                    if future is not None and not future.done():
                        future.set_result(msg)
                elif method == "catalog.changed":
                    self.changed.set()
                elif method == "provider.cancel":
                    job = self._jobs.get(msg["params"]["dispatch_id"])
                    if job is not None:
                        job.cancel()
                elif method == "provider.execute":
                    dispatch = msg["params"]["dispatch_id"]
                    if dispatch in self._jobs or len(self._jobs) >= MAX_PENDING:
                        await self._send({"id": msg["id"], **_error("Busy")})
                        continue
                    job = asyncio.create_task(self._execute(msg["id"], msg["params"]))
                    self._jobs[dispatch] = job
                    job.add_done_callback(lambda _, key=dispatch: self._jobs.pop(key, None))
                elif "id" in msg:
                    await self._send({"id": msg["id"], **_error("MethodNotFound")})
        except (asyncio.IncompleteReadError, OSError, ValueError, KeyError, TypeError, RecursionError):
            pass
        finally:
            self._writer.close()
            for job in self._jobs.values():
                job.cancel()
            for future in self._pending.values():
                if not future.done():
                    future.set_exception(ConnectionError("ACI disconnected. Verify pending writes."))
            self.closed.set()

    async def _execute(self, rid, request):
        handler = self._handlers.get(request["app"])
        try:
            if handler is None:
                reply = _error("InvalidRequest")
            else:
                reply = {"result": await handler(request)}
        except PublicError as exc:
            reply = _error("ProviderFailed", exc.detail)
        except asyncio.CancelledError:
            reply = _error("Cancelled")
        except Exception:
            # No exception text, arguments, frames or filenames go to the caller.
            reply = _error("ProviderFailed")
        try:
            try:
                await self._send({"id": rid, **reply})
            except (ValueError, TypeError, RecursionError):
                await self._send({"id": rid, **_error("InvalidResult")})
        except OSError:
            self._writer.close()

    async def register(self, manifest, handler):
        """Register a resident async handler on this stream. Admission is separate."""
        app = manifest["id"]
        if app in self._handlers:
            raise ValueError("Unregister this app before replacing its handler")
        self._handlers[app] = handler
        try:
            await self._rpc("provider.register", manifest=manifest, on_demand=False)
        except BaseException:
            self._handlers.pop(app, None)
            raise

    async def unregister(self, app_id):
        await self._rpc("provider.unregister", app=app_id)
        self._handlers.pop(app_id, None)

    async def authenticate(self, token):
        return await self._rpc("session.authenticate", token=token)

    async def access(self):
        return await self._rpc("session.access")

    async def search_apps(self, query=""):
        return await self._rpc("app.search", query=query)

    async def list_actions(self, app_id):
        return await self._rpc("action.list", app_id=app_id)

    async def describe_action(self, app_id, action_id):
        return await self._rpc("action.describe", app_id=app_id, action_id=action_id)

    async def cancel(self, request_id):
        return await self._rpc("capability.cancel", request_id=request_id)

    async def call_action(self, detail, args, *, instance=None, timeout_ms=15000, request_id=None):
        """Use the target's original generation and selected instance revision."""
        if not isinstance(args, dict) or type(timeout_ms) is not int or not 1 <= timeout_ms <= 20000:
            raise ValueError("Expected an argument object and 1–20000 ms timeout")
        revision = None
        if detail["scope"] == "instance":
            selected = next((i for i in detail["instances"] if i["id"] == instance), None)
            if selected is None:
                raise ValueError("Select an instance from this action snapshot")
            revision = selected["revision"]
        elif instance is not None:
            raise ValueError("Global actions do not take an instance")
        rid = str(uuid4()) if request_id is None else request_id
        target = {"app": detail["app_id"], "action": detail["action_id"], "version": detail["version"]}
        try:
            return await self._rpc("capability.invoke", request_id=rid, target=target, args=args,
                                   instance=instance, revision=revision, generation=detail["generation"],
                                   timeout_ms=timeout_ms)
        except asyncio.CancelledError:
            with contextlib.suppress(CallError, OSError, TimeoutError):
                await asyncio.wait_for(self.cancel(rid), 1)
            raise
