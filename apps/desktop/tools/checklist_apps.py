"""System-installed checklist adapters. Never accept a command or a path from a request."""
from dataclasses import dataclass
import hashlib
import json
from pathlib import Path
import re
import stat
import unicodedata

INBOX = "org.example.Inbox"
MARKDOWN = "org.tandem.Markdown"
BUILTINS = {INBOX: ("本机待办", "inbox.py"), MARKDOWN: ("Markdown 清单", "markdown_tasks.py")}
REGISTRY = Path("/usr/lib/tandem/checklists")
APP_ID = re.compile(r"[A-Za-z][A-Za-z0-9]*(?:\.[A-Za-z][A-Za-z0-9]*){2,}")
V1 = "tandem.checklist.v1"
V2 = "tandem.checklist.v2"


def require(condition):
    if not condition:
        raise ValueError("Invalid checklist package")


def trusted(path, *, directory=False):
    info = path.lstat()
    require(info.st_uid == 0 and not info.st_mode & 0o022)
    require(stat.S_ISDIR(info.st_mode) if directory else stat.S_ISREG(info.st_mode))
    return info.st_size


def installed():
    # This is an administrator's opt-in to running local software as the user.
    # Check the whole path, including the registry, without following links.
    for parent in reversed(REGISTRY.parents):
        trusted(parent, directory=True)
    trusted(REGISTRY, directory=True)
    return sorted(REGISTRY.iterdir())


def read_package(folder):
    key = folder.name
    require(len(key) <= 80 and APP_ID.fullmatch(key))
    require(key not in BUILTINS and not key.startswith("org.tandem."))
    trusted(folder, directory=True)
    meta = folder / "app.json"
    require(trusted(meta) <= 2048)
    descriptor = json.loads(meta.read_bytes())
    require(isinstance(descriptor, dict) and descriptor.keys() == {"id", "name", "profile", "sha256"})
    require(descriptor["profile"] in (V1, V2) and descriptor["id"] == key)
    name = descriptor["name"]
    require(isinstance(name, str) and 1 <= len(name) <= 24 and name.strip() == name)
    require(name not in {title for title, _ in BUILTINS.values()})
    require(all(c not in "<>" and (c == " " or unicodedata.category(c)[0] not in "CZ") for c in name))
    program = folder / "provider.py"
    require(0 < trusted(program) <= 512 * 1024)
    source = program.read_bytes()
    require(hashlib.sha256(source).hexdigest() == descriptor["sha256"])
    return key, name, source, descriptor["profile"]


@dataclass(frozen=True)
class Checklist:
    key: str
    name: str
    files: dict
    profile: str = V1

    @property
    def read_copy(self):
        return self.profile == V2

    @property
    def binding(self):
        hashes = {name: hashlib.sha256(data).hexdigest() for name, data in self.files.items()}
        # V1 bindings are persisted in existing desktop receipts.
        fields = [self.key, self.name, self.profile, hashes] if self.read_copy else [self.key, self.name, hashes]
        value = json.dumps(fields, sort_keys=True)
        return hashlib.sha256(value.encode()).hexdigest()

    def stage(self, root):
        # Execute the verified bytes, even if the package is updated during launch.
        for filename, data in self.files.items():
            (root / filename).write_bytes(data)
        return root / "provider.py"


def candidates(sdk):
    shared = {file: (sdk / file).read_bytes() for file in ("inbox.py", "tandem_aci.py")}
    for key, (name, script) in BUILTINS.items():
        try:
            yield Checklist(key, name, {**shared, "provider.py": (sdk / script).read_bytes()})
        except OSError:
            continue
    try:
        folders = installed()
    except (ValueError, OSError):
        return
    accepted = 0
    for folder in folders:
        try:
            key, name, source, profile = read_package(folder)
        except (ValueError, OSError, RecursionError):
            continue
        yield Checklist(key, name, {**shared, "provider.py": source}, profile)
        accepted += 1
        if accepted == 6:
            return


def resolve(sdk, key, binding):
    for app in candidates(sdk):
        if app.key == key and (binding == app.binding or (binding is None and key == INBOX)):
            return app
    raise ValueError("Checklist package unavailable or changed")
