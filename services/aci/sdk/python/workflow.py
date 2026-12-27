"""Resumable, serial ACI plans. The trusted host owns credentials, approvals and data."""
import asyncio
from dataclasses import dataclass, field
import fcntl
import hmac
import json
import os
from pathlib import Path
import secrets
import stat

from _workflow_plan import (PlanError, checked, encode, require, resolve, signature,
                            snapshot, target, validate)
from tandem_aci import CallError, LIMIT

__all__ = ["Workflow", "Review", "PlanError", "signature"]


@dataclass(frozen=True, slots=True)
class Review:
    """A one-use in-memory snapshot. Show args and target to the user as plain data."""
    step: str
    compensating: bool
    app: str
    action: str
    version: int
    effect: str
    signature: str
    generation: str
    instance: str | None
    revision: int | None
    timeout_ms: int
    _payload: bytes = field(repr=False)

    @property
    def args(self):
        return json.loads(self._payload)


class _Journal:
    """One private directory per execution, one writer, no plaintext inputs or receipts."""

    def __init__(self, folder, key, restoring):
        require(type(key) is bytes and len(key) == 32, "ExpectedPrivateKey")
        folder = Path(folder)
        if not restoring:
            folder.mkdir(mode=0o700, exist_ok=False)
        self.fd = os.open(folder, os.O_DIRECTORY | os.O_NOFOLLOW | os.O_RDONLY)
        try:
            info = os.fstat(self.fd)
            require(info.st_uid == os.geteuid() and stat.S_IMODE(info.st_mode) == 0o700,
                    "PrivateDirectoryRequired")
            fcntl.flock(self.fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            self.key = key
        except BaseException:
            self.close()
            raise

    def tag(self, value):
        return hmac.digest(self.key, encode(value), "sha256").hex()

    def read(self):
        fd = os.open("record", os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=self.fd)
        with os.fdopen(fd, "rb") as f:
            require(stat.S_ISREG(os.fstat(fd).st_mode), "InvalidRecord")
            try:
                data = json.loads(f.read(LIMIT))
                require(isinstance(data, dict) and isinstance(data.get("state"), dict)
                        and isinstance(data.get("tag"), str) and data["tag"].isascii(), "InvalidRecord")
            except (ValueError, RecursionError):
                raise PlanError("InvalidRecord") from None
        require(hmac.compare_digest(self.tag(data["state"]), data["tag"]), "InvalidRecord")
        return data["state"]

    def save(self, state):
        tmp = ".next-" + secrets.token_hex(8)
        try:
            fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600, dir_fd=self.fd)
            with os.fdopen(fd, "wb") as f:
                f.write(encode({"state": state, "tag": self.tag(state)}))
                f.flush()
                os.fsync(f.fileno())
            os.replace(tmp, "record", src_dir_fd=self.fd, dst_dir_fd=self.fd)
            os.fsync(self.fd)
        except BaseException:
            # A failed flush might have happened after dispatch. Stop this run.
            self.close()
            raise

    def close(self):
        if self.fd is not None:
            os.close(self.fd)
            self.fd = self.key = None


class Workflow:
    """Drive a workflow with advance(), once per step. Use as a context manager.

    New runs require a fresh directory and a private 32-byte key. Pass restore={}
    (or the original outputs) to resume an existing run; never supply a token here.
    """

    def __init__(self, session, plan, inputs, directory, key, *, restore=None):
        plan, inputs = snapshot(plan), snapshot(inputs)
        validate(plan)
        self._steps = plan["steps"]
        self._session = session
        self._values = {"input": inputs}
        self._review = self._active = None
        self._journal = log = _Journal(directory, key, restore is not None)
        try:
            identity = log.tag(["aci-workflow-v1", plan, inputs])
            if restore is None:
                self._state = {"plan": identity, "status": "ready", "error": None,
                               "bindings": [], "results": [], "writes": [], "reverse": False}
                log.save(self._state)
            else:
                self._state = data = log.read()
                require(hmac.compare_digest(identity, data["plan"]), "WrongPlanOrInputs")
                expected = {self._steps[i]["id"]: tag for i, tag in enumerate(data["results"])
                            if tag is not None}
                require(isinstance(restore, dict) and restore.keys() == expected.keys(), "MissingReceipts")
                for name, tag in expected.items():
                    result = snapshot(restore[name])
                    require(hmac.compare_digest(self._receipt(name, result), tag), "WrongReceipt")
                    self._values[name] = result
        except BaseException:
            log.close()
            raise

    def __enter__(self):
        return self

    def __exit__(self, *_):
        require(self._active is None, "StillRunning")
        self._review = None
        self._journal.close()

    @property
    def status(self):
        return "approval" if self._review is not None else self._state["status"]

    @property
    def error(self):
        return self._state["error"]

    @property
    def review(self):
        return self._review

    @property
    def outputs(self):
        return {k: snapshot(v) for k, v in self._values.items() if k != "input"}

    @property
    def compensating(self):
        return self._state["reverse"]

    @property
    def step(self):
        index = self._index()
        return self._steps[index]["id"] if index is not None else None

    def _receipt(self, name, value):
        return self._journal.tag(["receipt", self._state["plan"], name, value])

    def _index(self):
        if self.compensating:
            stack = self._state["writes"]
            return stack[-1] if stack else None
        count = len(self._state["results"])
        return count if count < len(self._steps) else None

    def _idle(self, *states):
        require(self._journal.fd is not None, "Closed")
        require(self._active is None and self.status in states, "InvalidTransition")

    def _mark(self, status, error=None):
        self._review = None
        self._state.update(status=status, error=error)
        self._journal.save(self._state)
        return status

    def cancel(self):
        """Cancel an in-flight task or decline an unstarted step."""
        if self._active is not None:
            self._active.cancel()
            return
        self._idle("ready", "approval")
        return self._mark("cancelled")

    def retry(self):
        """Explicitly resume a stopped run. A new approval is required for each write."""
        self._idle("failed", "cancelled")
        return self._mark("ready")

    def compensate(self):
        """Start a one-way unwind. Never skip a write without a declared inverse."""
        self._idle("failed", "cancelled", "completed", "ready")
        require(not self.compensating and self._state["writes"], "NoWrites")
        self._state["reverse"] = True
        return self._after_step()

    def _after_step(self):
        i = self._index()
        if i is None:
            return self._mark("compensated" if self.compensating else "completed")
        if self.compensating and "compensate" not in self._steps[i]:
            return self._mark("blocked", "Irreversible")
        return self._mark("ready")

    def _complete(self, result, *, skipped=False):
        index = self._index()
        step = self._steps[index]
        if self.compensating:
            self._state["writes"].pop()
        else:
            tag = None
            if not skipped:
                name = step["id"]
                tag = self._receipt(name, result)
                self._values[name] = result
                if step["effect"] == "write":
                    self._state["writes"].append(index)
            self._state["results"].append(tag)
        return self._after_step()

    async def _discover(self):
        """Bind the entire plan, including branches and inverses, before any call."""
        apps = {a["id"] for a in await self._session.search_apps()}
        actions, details, bindings, generations = {}, {}, [], {}
        for step in self._steps:
            pair = []
            for action in (step, step.get("compensate")):
                if action is None:
                    continue
                app, method = action["app"], action["action"]
                require(app in apps, "Unavailable")
                if app not in actions:
                    actions[app] = {a["id"] for a in await self._session.list_actions(app)}
                require(method in actions[app], "Unavailable")
                if (app, method) not in details:
                    details[app, method] = await self._session.describe_action(app, method)
                detail = details[app, method]
                bound = target(action, detail)
                require(generations.setdefault(app, bound["generation"]) == bound["generation"],
                        "StaleTarget")
                pair.append(self._journal.tag(bound))
            bindings.append(pair)
        self._state["bindings"] = bindings
        self._journal.save(self._state)

    async def _detail(self, action):
        detail = await self._session.describe_action(action["app"], action["action"])
        bound = target(action, detail)
        pinned = self._state["bindings"][self._index()][int(self.compensating)]
        require(hmac.compare_digest(self._journal.tag(bound), pinned), "StaleTarget")
        return detail, bound

    async def reconcile(self, *, applied, result=None):
        """Only after the host independently verified the operation at the provider."""
        self._idle("uncertain")
        require(type(applied) is bool, "ExpectedDecision")
        if not applied:
            require(result is None, "UnexpectedResult")
            return self._mark("cancelled")
        if self.compensating:
            require(result is None, "UnexpectedResult")
            return self._complete(None)
        self._active = asyncio.current_task()
        try:
            detail, _ = await self._detail(self._steps[self._index()])
            return self._complete(checked(result, detail["output"]))
        finally:
            self._active = None

    async def advance(self, *, approval=None):
        """Execute at most one action. Only the currently presented Review is valid."""
        self._idle("ready", "approval")
        require(approval is self._review, "WrongApproval")
        self._active = asyncio.current_task()
        prior, self._review = self._review, None
        try:
            if not self._state["bindings"]:
                await self._discover()
            step = self._steps[self._index()]
            if not self.compensating and "when" in step:
                test = resolve(step["when"], self._values)
                equal = encode(test["left"]) == encode(test["right"])
                if equal != (test["op"] == "eq"):
                    return self._complete(None, skipped=True)
            action = step["compensate"] if self.compensating else step
            detail, bound = await self._detail(action)
            args = checked(resolve(action["args"], self._values), detail["input"], defaults=True)
            # Reserve space for the JSON-RPC envelope, IDs and manager dispatch fields.
            require(len(encode(args)) <= LIMIT - 2048, "TooLarge")
            timeout = action.get("timeout_ms", 15000)
            if action["effect"] == "write":
                review = Review(self.step, self.compensating, timeout_ms=timeout,
                                _payload=encode(args), **bound)
                if prior is None:
                    self._review = review
                    return "approval"
                require(prior == review, "ApprovalChanged")
                # An interrupted process must never see a replayable write on disk.
                self._mark("uncertain", "VerifyWrite")
            result = await self._session.call_action(detail, args, instance=action.get("instance"),
                                                     timeout_ms=timeout)
            result = checked(result, detail["output"])
            if self.compensating:
                expected = action["expect"]
                value = resolve({"$from": "result", "path": expected["path"]}, {"result": result})
                require(encode(value) == encode(expected["equals"]), "UndoNotConfirmed")
            return self._complete(result)
        except asyncio.CancelledError:
            if self.status != "uncertain" and self._journal.fd is not None:
                self._mark("cancelled")
            raise
        except (CallError, PlanError, OSError, TimeoutError) as exc:
            if self._journal.fd is None:
                raise
            if self.status == "uncertain":
                if not isinstance(exc, CallError) or exc.outcome != "not_started":
                    return "uncertain"
            reason = "Transport"
            if isinstance(exc, PlanError):
                reason = str(exc)
            elif isinstance(exc, CallError):
                reason = "CallRejected"
            return self._mark("failed", reason)
        finally:
            self._active = None
