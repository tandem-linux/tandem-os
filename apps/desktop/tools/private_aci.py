"""Short-lived, per-task ACI manager for trusted desktop adapters."""
import asyncio
import ctypes
import hashlib
import json
import os
from pathlib import Path
import secrets
import shutil
import signal
import subprocess
import sys
import time

APP = Path(__file__).resolve().parents[1]
SDK = APP / "sdk/python"
if not SDK.is_dir():
    SDK = APP.parents[1] / "services/aci/sdk/python"
sys.path.insert(0, str(SDK))
from workflow import signature
from checklist_apps import BUILTINS, resolve


def require(condition):
    if not condition:
        raise ValueError("Invalid private session")


def stop(proc):
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=.65)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()


def private_apps(stack, root, provider, program, *args, pass_fds=(), binding=None, read_only=False,
                 status_only=False):
    require(not status_only or read_only)
    # Only the child process executing this specific local adapter ever has
    # the private manager's temporary client grant. No change to the login ACI.
    local = {"org.tandem.Files": "rename_host.py", "org.tandem.CalendarFile": "calendar_file.py"}
    if provider in local:
        require(program == APP / "tools" / local[provider] and binding is None and not read_only)
    else:
        require(program is None and not pass_fds and len(args) == 1)
        app = resolve(SDK, provider, binding)
        require(not read_only or status_only or app.read_copy)
        program = app.stage(root)
    runner = root / "app-python"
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
    access = '["read"]' if read_only else '["read","write"]'
    policy.write_text(
        f'[[providers]]\nid="{provider}"\nexecutable={json.dumps(str(runner))}\n'
        f'sha256="{hashlib.sha256(runner.read_bytes()).hexdigest()}"\n'
        f'[[clients]]\nname="desktop-review"\naccess={access}\ntoken="{grant}"\n')
    # Create both children before entering asyncio or starting any threads.
    # On an abrupt host exit Linux also terminates the private processes.
    libc = ctypes.CDLL(None)
    parent = os.getpid()

    def lifetime():
        if libc.prctl(1, signal.SIGTERM, 0, 0, 0) or os.getppid() != parent:
            os._exit(1)

    def launch(*args, fds=()):
        proc = subprocess.Popen(args, env=env, cwd=root, stdin=subprocess.DEVNULL,
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                preexec_fn=lifetime, pass_fds=fds)
        stack.callback(stop, proc)
        return proc

    manager = launch(APP / "aci-manager", "--uds-only")
    endpoint = root / "XDG_RUNTIME_DIR/aci/manager.sock"
    deadline = time.monotonic() + 5
    while not endpoint.is_socket() or endpoint.stat().st_mode & 0o777 != 0o600:
        require(manager.poll() is None and time.monotonic() < deadline)
        time.sleep(.02)
    if status_only and provider in BUILTINS:
        # The stock Inbox service initializes its database on startup and
        # Markdown may checkpoint a takeover. This adapter does neither.
        launch(runner, "-IB", APP / "tools/checklist_apps.py", "status", *args)
    elif provider in local or provider in BUILTINS:
        launch(runner, "-IB", program, "serve", *args, fds=pass_fds)
    else:
        # Missing runtime support disables only external providers. Never
        # retry an external provider directly as the logged-in user.
        from checklist_sandbox import launch_provider
        child = launch_provider(launch, root, runner, endpoint, app, args[0], read_only)
        try:
            child.wait(timeout=.06)
        except subprocess.TimeoutExpired:
            pass
        else:
            raise ValueError("Isolated checklist provider exited")
    return grant


def fingerprint(provider, action):
    return signature(dict(action, app_id=provider, action_id=action["id"]))


async def discover(client, manifest, *, match_name=False):
    provider = manifest["id"]
    async with asyncio.timeout(5):
        while True:
            matches = [row for row in await client.search_apps(provider) if row["id"] == provider]
            if matches:
                require(not match_name or matches[0]["name"] == manifest["name"])
                break
            await asyncio.sleep(.03)
    expected = {a["id"]: a for a in manifest["actions"]}
    visible = await client.list_actions(provider)
    require(len(visible) == len(expected) and {a["id"] for a in visible} == set(expected))
    actions = {}
    for name, spec in expected.items():
        detail = await client.describe_action(provider, name)
        require(signature(detail) == fingerprint(provider, spec))
        actions[name] = detail
    require(len({a["generation"] for a in actions.values()}) == 1)
    return actions
