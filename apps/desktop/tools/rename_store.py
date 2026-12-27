"""Linux prefix and same-device move transactions. A preview is never a durable grant."""
from contextlib import contextmanager
import ctypes
import fcntl
import hmac
import json
import os
from pathlib import Path
import re
import secrets
import stat
import time
import unicodedata
import uuid

_DIR = os.O_DIRECTORY | os.O_NOFOLLOW | os.O_RDONLY
_PREFIX = re.compile(r"[\u3400-\u4dbf\u4e00-\u9fffA-Za-z0-9_-]{1,24}")
_LIMIT = 8 * 1024 * 1024
_BOOK = "rename-v1"


def _require(ok, code="invalid selection"):
    if not ok:
        raise ValueError(code)


def _clock():
    # Include machine suspend in the lifetime of the approval.
    return time.clock_gettime(time.CLOCK_BOOTTIME)


def _identity(st):
    return st.st_dev, st.st_ino


def _version(st, parent):
    return ":".join(map(str, (*_identity(st), st.st_size, st.st_mtime_ns, st.st_ctime_ns, *parent)))


def _visible(name):
    return (name and not name.startswith(".") and "/" not in name and "\\" not in name
            and len(name.encode()) <= 255
            and not any(unicodedata.category(c) in ("Cc", "Cf", "Cs", "Zl", "Zp") for c in name))


def _absolute(path):
    _require(path.is_absolute() and path.anchor == "/" and ".." not in path.parts and path != Path("/"))
    return path


@contextmanager
def _directory(path, *, home=None, create=False):
    """Traverse every component without following symlinks, including the home itself."""
    fd = os.open("/", _DIR)
    try:
        current = Path("/")
        for part in _absolute(path).parts[1:]:
            current /= part
            if create:
                try:
                    os.mkdir(part, 0o700, dir_fd=fd)
                except FileExistsError:
                    pass
                else:
                    os.fsync(fd)
            nxt = os.open(part, _DIR, dir_fd=fd)
            os.close(fd)
            fd = nxt
            st = os.fstat(fd)
            if home is not None and current.is_relative_to(home):
                _require(st.st_uid == os.geteuid() and not st.st_mode & 0o022, "unsafe folder")
            else:
                # Permit root-owned system ancestors, including sticky /tmp in tests.
                _require(st.st_uid in (0, os.geteuid()) and
                         (not st.st_mode & 0o022 or st.st_mode & stat.S_ISVTX), "unsafe ancestor")
        if create:
            _require(st.st_uid == os.geteuid() and stat.S_IMODE(st.st_mode) == 0o700,
                     "private state directory required")
        yield fd
    finally:
        os.close(fd)


def _move(fd, old, new, destination=None):
    rename = getattr(ctypes.CDLL(None, use_errno=True), "renameat2", None)
    if rename is None:
        raise RuntimeError("renameat2 unavailable")
    rename.argtypes = (ctypes.c_int, ctypes.c_char_p, ctypes.c_int, ctypes.c_char_p, ctypes.c_uint)
    out = fd if destination is None else destination
    if rename(fd, os.fsencode(old), out, os.fsencode(new), 1):  # RENAME_NOREPLACE
        number = ctypes.get_errno()
        raise OSError(number, os.strerror(number))


def _read(fd, name):
    handle = os.open(name, os.O_RDONLY | os.O_NONBLOCK | os.O_NOFOLLOW, dir_fd=fd)
    with os.fdopen(handle, "rb") as stream:
        st = os.fstat(handle)
        _require(stat.S_ISREG(st.st_mode) and st.st_nlink == 1 and st.st_uid == os.geteuid()
                 and stat.S_IMODE(st.st_mode) == 0o600 and 0 < st.st_size <= _LIMIT, "unsafe journal")
        data = stream.read(_LIMIT + 1)
        _require(len(data) == st.st_size, "incomplete journal")
        return data


def _write(fd, name, payload):
    handle = os.open(name, os.O_CREAT | os.O_EXCL | os.O_WRONLY | os.O_NOFOLLOW, 0o600, dir_fd=fd)
    with os.fdopen(handle, "wb") as stream:
        stream.write(payload)
        stream.flush()
        os.fsync(handle)
    _require(_read(fd, name) == payload, "journal stage changed")


def _encode(state, key):
    body = json.dumps(state, ensure_ascii=False, separators=(",", ":")).encode()
    _require(len(body) + 32 <= _LIMIT, "history full")
    return hmac.digest(key, body, "sha256") + body


class _History:
    """The directory lock serializes cooperating processes, not arbitrary file managers."""

    def __init__(self, root, store):
        self.root, self.store = root, store
        binding = [*store._home_id, *store._data_id]
        try:
            self.fd = os.open(_BOOK, _DIR, dir_fd=root)
        except FileNotFoundError:
            # Publish the key and an empty authenticated history as a unit.
            stage = ".init-" + secrets.token_hex(16)
            os.mkdir(stage, 0o700, dir_fd=root)
            temp = os.open(stage, _DIR, dir_fd=root)
            try:
                key = secrets.token_bytes(32)
                _write(temp, "key", key)
                _write(temp, "history", _encode({"binding": binding, "stack": [], "intent": None,
                                                "serial": 0}, key))
                os.fsync(temp)
            finally:
                os.close(temp)
            _move(root, stage, _BOOK)
            os.fsync(root)
            self.fd = os.open(_BOOK, _DIR, dir_fd=root)
        try:
            self.key = _read(self.fd, "key")
            self.raw = _read(self.fd, "history")
            self.check()
            _require(len(self.key) == 32 and hmac.compare_digest(
                self.raw[:32], hmac.digest(self.key, self.raw[32:], "sha256")), "invalid history")
            self.state = json.loads(self.raw[32:])
            _require(self.state["binding"] == binding, "history moved")
            _validate_history(self.state)
        except BaseException:
            os.close(self.fd)
            raise

    def check(self):
        self.store._check_root(self.root)
        st = os.fstat(self.fd)
        named = os.stat(_BOOK, dir_fd=self.root, follow_symlinks=False)
        _require(_identity(st) == _identity(named) and st.st_uid == os.geteuid()
                 and stat.S_IMODE(st.st_mode) == 0o700 and _read(self.fd, "key") == self.key
                 and _read(self.fd, "history") == self.raw, "history changed")

    @property
    def token(self):
        return self.raw[:32]

    def save(self):
        self.state["serial"] += 1
        raw = _encode(self.state, self.key)
        stage = ".commit-" + secrets.token_hex(16)
        _write(self.fd, stage, raw)
        self.check()
        _require(_read(self.fd, stage) == raw, "journal stage changed")
        os.replace(stage, "history", src_dir_fd=self.fd, dst_dir_fd=self.fd)
        os.fsync(self.fd)
        self.raw = raw


def _kind(batch):
    # The original version-one rename rows have no destination field.
    return "move" if "target" in batch else "rename"


def _result(batch=None, status="empty", *, remaining=False, kind="rename"):
    if not batch:
        result = {"op_id": "", "status": status, "folder": "", "items": [], "count": 0}
        if kind == "move":
            result["target"] = ""
        return result
    items = batch["items"][:batch["count"]] if remaining else batch["items"]
    result = {"op_id": batch["op_id"], "status": status, "folder": batch["folder"],
              "items": [{"before": row["before"], "after": row["after"]} for row in items],
              "count": batch["count"]}
    if _kind(batch) == "move":
        result["target"] = batch["target"]
    return result


def _directory_version(fd):
    st = os.fstat(fd)
    return f"{st.st_dev}:{st.st_ino}:{st.st_ctime_ns}"


def _check_pair(source, target):
    a, b = os.fstat(source), os.fstat(target)
    _require(a.st_dev == b.st_dev and a.st_ino != b.st_ino, "distinct same-device folders required")
    modes = [stat.S_IMODE(st.st_mode) for st in (a, b)]
    _require(all(mode & 0o700 == 0o700 for mode in modes), "folder permissions changed")
    return modes


def _stamp(fd, file):
    st = os.fstat(file)
    _require(stat.S_ISREG(st.st_mode) and st.st_uid == os.geteuid() and st.st_nlink == 1
             and not st.st_mode & (stat.S_ISUID | stat.S_ISGID | 0o022), "unsafe file")
    return _version(st, _identity(os.fstat(fd)))


@contextmanager
def _pin(fd, name):
    file = os.open(name, os.O_PATH | os.O_NOFOLLOW, dir_fd=fd)
    try:
        yield file
    finally:
        os.close(file)


def _absent(fd, name):
    try:
        os.stat(name, dir_fd=fd, follow_symlinks=False)
    except FileNotFoundError:
        return True
    return False


def _names(item, reverse):
    if reverse:
        return item["after"], item["before"], item["result"]
    return item["before"], item["after"], item["version"]


def _validate_history(state):
    """Recheck path confinement and the active prefix before using saved rows."""
    stack = state["stack"]
    intent = state["intent"]
    _require(len(stack) <= 128 and intent in (None, "apply", "undo"))
    _require(intent is None or stack)
    identifiers = set()
    for batch in stack:
        key = batch["op_id"]
        _require(key not in identifiers and str(uuid.UUID(key, version=4)) == key)
        identifiers.add(key)
        moving = _kind(batch) == "move"
        if moving:
            _require(batch["folder"] != batch["target"] and len(batch["modes"]) == 2
                     and re.fullmatch(r"[0-9]+:[0-9]+:[0-9]+", batch["target_version"]))
        rows, count = batch["items"], batch["count"]
        _require(1 <= len(rows) <= 32 and type(count) is int and 0 <= count <= len(rows))
        if batch is stack[-1] and intent == "apply":
            _require(count < len(rows))
        else:
            _require(count > 0)
        names = set()
        for index, row in enumerate(rows):
            old, new, version = _names(row, False)
            _require(_visible(old) and _visible(new) and not names.intersection((old, new)))
            if moving:
                _require(old == new)
            else:
                _require(new.endswith(old) and _PREFIX.fullmatch(new[:-len(old)]))
            names.update((old, new))
            _require(re.fullmatch(r"[0-9]+(?::[0-9]+){6}", version))
            if index < count:
                _require(re.fullmatch(r"[0-9]+(?::[0-9]+){6}", row["result"]))


def _inspect(fd, dest, item, reverse):
    old, new, expected = _names(item, reverse)
    try:
        with _pin(fd, old) as file:
            if _stamp(fd, file) != expected:
                return "changed"
        if not _absent(dest, new):
            return "conflict"
    except (ValueError, OSError):
        return "changed"
    return None


def _status(batch):
    return "applied" if batch["count"] == len(batch["items"]) else "partial"


class RenameStore:
    """One short-lived proposal per instance. Callers must independently collect consent."""

    def __init__(self, data: Path, home: Path):
        self.data = _absolute(Path(data))
        self.home = _absolute(Path(home))
        _require(not self.home.is_relative_to(self.data), "overlapping state directory")
        self.active = lambda: True
        self._pending = None
        with _directory(self.home, home=self.home) as fd:
            self._home_id = _identity(os.fstat(fd))
        with _directory(self.data, create=True) as fd:
            self._data_id = _identity(os.fstat(fd))

    def _check_root(self, root):
        with _directory(self.data) as current:
            st = os.fstat(current)
            _require(_identity(st) == self._data_id == _identity(os.fstat(root))
                     and st.st_uid == os.geteuid() and stat.S_IMODE(st.st_mode) == 0o700,
                     "state directory changed")
        with _directory(self.home, home=self.home) as home:
            _require(_identity(os.fstat(home)) == self._home_id, "home changed")

    @contextmanager
    def _history(self):
        with _directory(self.data) as root:
            self._check_root(root)
            fcntl.flock(root, fcntl.LOCK_EX | fcntl.LOCK_NB)
            log = _History(root, self)
            try:
                yield log
            finally:
                os.close(log.fd)

    @contextmanager
    def _folder(self, folder):
        path = _absolute(Path(folder))
        _require(path.is_relative_to(self.home) and not path.is_relative_to(self.data)
                 and all(_visible(part) for part in path.relative_to(self.home).parts), "outside home")
        with _directory(path, home=self.home) as fd:
            yield fd

    @contextmanager
    def _folders(self, batch, reverse):
        """Always validate both original directory identities, even on undo."""
        with self._folder(batch["folder"]) as source:
            original = batch["items"][0]["version"].split(":")[-2:]
            _require(_directory_version(source).split(":")[:2] == original, "source moved")
            if _kind(batch) == "rename":
                yield source, source
                return
            with self._folder(batch["target"]) as target:
                modes = _check_pair(source, target)
                _require(batch["target_version"].split(":")[:2] ==
                         _directory_version(target).split(":")[:2], "destination moved")
                _require(batch.setdefault("modes", modes) == modes, "folder permissions changed")
                yield (target, source) if reverse else (source, target)

    def _preflight(self, batch, reverse):
        try:
            with self._folders(batch, reverse) as (fd, dest):
                rows = batch["items"][:batch["count"]] if reverse else batch["items"]
                for row in rows:
                    failure = _inspect(fd, dest, row, reverse)
                    if failure:
                        return failure
                if not reverse and fd != dest and _directory_version(dest) != batch["target_version"]:
                    return "changed"
        except (ValueError, OSError):
            return "changed"
        return None

    def _recover(self, log):
        intent = log.state["intent"]
        if intent is None:
            return None
        batch = log.state["stack"][-1]
        reverse = intent == "undo"
        item = batch["items"][batch["count"] - int(reverse)]
        # A rename changes ctime; an unexpected new ctime alone cannot prove
        # who moved the file. Never infer success or retry an ambiguous intent.
        try:
            with self._folders(batch, reverse) as (fd, dest):
                if _inspect(fd, dest, item, reverse):
                    return _result(batch, "review")
        except (ValueError, OSError):
            return _result(batch, "review")
        self._settle(log, batch)
        return None

    def _prepare(self, batch, log, reverse):
        self._pending = (batch["op_id"], reverse, _clock() + 60, log.token, batch)
        return _result(batch, _status(batch) if reverse else "draft", remaining=reverse)

    def preview(self, refs: list[dict], prefix: str):
        self._pending = None
        _require(isinstance(prefix, str) and _PREFIX.fullmatch(prefix))
        return self._preview(refs, prefix)

    def preview_move(self, refs: list[dict], destination: dict):
        self._pending = None
        _require(type(destination) is dict and destination.keys() == {"path", "version"}
                 and isinstance(destination["path"], str) and isinstance(destination["version"], str))
        path = _absolute(Path(destination["path"]))
        _require(str(path) == destination["path"] and len(os.fsencode(path)) < 4096
                 and path.is_relative_to(self.home) and len(destination["version"]) <= 96
                 and re.fullmatch(r"[0-9]+:[0-9]+:[0-9]+", destination["version"]))
        return self._preview(refs, "", destination)

    def _preview(self, refs, prefix, destination=None):
        _require(type(refs) is list and 1 <= len(refs) <= 32)
        folder, names, identities, items = None, set(), set(), []
        for ref in refs:
            _require(type(ref) is dict and ref.keys() == {"path", "version"}
                     and isinstance(ref["path"], str) and isinstance(ref["version"], str))
            path = _absolute(Path(ref["path"]))
            _require(str(path) == ref["path"] and path.parent.is_relative_to(self.home))
            _require(folder is None or path.parent == folder)
            folder = path.parent
            _require(len(os.fsencode(folder)) < 4096)
            old, new = path.name, prefix + path.name
            _require(_visible(old) and _visible(new) and not names.intersection((old, new)))
            names.update((old, new))
            version = ref["version"]
            _require(len(version) <= 160 and re.fullmatch(r"[0-9]+(?::[0-9]+){6}", version))
            identity = tuple(version.split(":")[:2])
            _require(identity not in identities)
            identities.add(identity)
            items.append({"before": old, "after": new, "version": version, "result": ""})
        batch = {"op_id": str(uuid.uuid4()), "folder": str(folder), "items": items, "count": 0}
        if destination is not None:
            batch.update(target=destination["path"], target_version=destination["version"])
        with self._history() as log:
            blocked = self._recover(log)
            if blocked:
                return blocked if _kind(blocked) == _kind(batch) else _result(status="other", kind=_kind(batch))
            failure = self._preflight(batch, False)
            if failure:
                return _result(batch, failure)
            return self._prepare(batch, log, False)

    def latest(self, kind="rename"):
        self._pending = None
        _require(kind in ("move", "rename"), "unknown operation kind")
        with self._history() as log:
            blocked = self._recover(log)
            if not log.state["stack"]:
                return _result(kind=kind)
            batch = log.state["stack"][-1]
            if _kind(batch) != kind:
                return _result(status="other", kind=kind)
            if blocked:
                return blocked
            failure = self._preflight(batch, True)
            if failure:
                return _result(batch, failure, remaining=True)
            return self._prepare(batch, log, True)

    @staticmethod
    def _settle(log, batch):
        if not batch["count"]:
            log.state["stack"].pop()
        log.state["intent"] = None
        log.save()

    @staticmethod
    def _record(log, batch, row, reverse, observed):
        if reverse:
            batch["count"] -= 1
            # Undo changes ctime. Only transfer the new stamp to the identical
            # prior object that had exactly the version this batch took over.
            for older in reversed(log.state["stack"][:-1]):
                if older.get("target", older["folder"]) == batch["folder"]:
                    for prev in older["items"][:older["count"]]:
                        if prev["after"] == row["before"] and prev["result"] == row["version"]:
                            prev["result"] = observed
                            return
        else:
            row["result"] = observed
            batch["count"] += 1

    def _step(self, log, batch, row, reverse, expiry):
        old, new, expected = _names(row, reverse)
        log.state["intent"] = "undo" if reverse else "apply"
        log.save()
        attempted = False
        try:
            with self._folders(batch, reverse) as (fd, dest), _pin(fd, old) as file:
                if not self.active():
                    return "changed"
                log.check()
                # A cancellation check may itself yield to the host. Reopen
                # the original path and verify that the pinned parent is live.
                with self._folders(batch, reverse) as (live, output):
                    failure = _inspect(live, output, row, reverse)
                    if failure or _clock() >= expiry or _stamp(fd, file) != expected:
                        return failure or "changed"
                    if (not reverse and fd != dest and not batch["count"]
                            and _directory_version(output) != batch["target_version"]):
                        return "changed"
                try:
                    attempted = True
                    if fd == dest:
                        _move(fd, old, new)
                    else:
                        _move(fd, old, new, dest)
                except FileExistsError:
                    return "conflict"
                except OSError:
                    return "review" if _inspect(fd, dest, row, reverse) else "changed"
                os.fsync(fd)
                if dest != fd:
                    os.fsync(dest)
                observed = _stamp(dest, file)
                # Only ctime and, for a move, the verified parent can change.
                fields, prior = observed.split(":"), expected.split(":")
                with self._folders(batch, reverse) as (current, out), _pin(out, new) as moved:
                    if (fields[:4] != prior[:4] or not _absent(current, old)
                            or _stamp(out, moved) != observed):
                        return "review"
                self._record(log, batch, row, reverse, observed)
        except (OSError, ValueError):
            return "review" if attempted else "changed"
        return None

    def _run(self, op_id, reverse):
        approval, self._pending = self._pending, None
        _require(approval is not None and approval[:2] == (op_id, reverse), "fresh approval required")
        _, _, expiry, token, draft = approval
        with self._history() as log:
            _require(log.token == token and _clock() < expiry, "stale approval")
            stack = log.state["stack"]
            batch = stack[-1] if reverse else draft
            failure = self._preflight(batch, reverse)
            if failure:
                return _result(batch, failure, remaining=reverse)
            if not reverse:
                _require(len(stack) < 128, "undo history full")
                stack.append(batch)
            rows = batch["items"]
            start = batch["count"]
            selected = rows[:start] if reverse else rows
            order = reversed(selected) if reverse else iter(selected)

            def answer(status):
                return _result({**batch, "items": selected}, status)

            for row in order:
                failure = self._step(log, batch, row, reverse, expiry)
                if failure == "review":
                    return answer("review")
                self._settle(log, batch)
                if failure:
                    return answer("partial" if start != batch["count"] else failure)
            return answer("undone" if reverse else "applied")

    def apply(self, op_id: str):
        return self._run(op_id, False)

    def undo(self, op_id: str):
        return self._run(op_id, True)
