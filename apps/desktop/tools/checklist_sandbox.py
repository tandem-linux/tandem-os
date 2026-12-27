"""A private Linux execution environment for an installed checklist app."""
from contextlib import ExitStack
import os
from pathlib import Path
import resource
import stat

from checklist_apps import BUILTINS
from checklist_runtime import python_runtime


BWRAP = "/usr/bin/bwrap"


def _limits():
    cmd = ["/usr/bin/prlimit"]
    for name, limit, maximum in (("as", resource.RLIMIT_AS, 384 << 20),
                                 ("cpu", resource.RLIMIT_CPU, 45),
                                 ("nofile", resource.RLIMIT_NOFILE, 64),
                                 ("core", resource.RLIMIT_CORE, 0)):
        cap = min([maximum] + [n for n in resource.getrlimit(limit) if n != resource.RLIM_INFINITY])
        cmd.append(f"--{name}={cap}")
    return cmd + ["--"]


def _directory(root, key, folder, read_only):
    # Discovery never mounts the installed app's live database. A missing
    # app on a read-only query must not initialize even its parent folder.
    if (not isinstance(folder, Path) or not folder.is_absolute() or
            (folder != root/"probe" and folder.name != "tandem-checklist-"+key)):
        raise ValueError("Unexpected checklist directory")
    if read_only and not os.path.lexists(folder):
        folder = root/"empty"
        folder.mkdir(mode=0o700)
    if not read_only:
        folder.mkdir(mode=0o700, exist_ok=True)
    if folder.parent.resolve(strict=True) != folder.parent:
        raise ValueError("Expected a local application directory")
    return folder


def launch_provider(launch, root, runner, endpoint, app, folder, read_only):
    """Grant this provider exactly one manager socket and one data directory."""
    if (app.key in BUILTINS or not os.access(BWRAP, os.X_OK)
            or set(app.files) != {"provider.py", "inbox.py", "tandem_aci.py"}):
        raise ValueError("Isolated checklist provider unavailable")
    command = _limits() + [
        BWRAP, "--unshare-all", "--unshare-user", "--disable-userns",
        "--new-session", "--die-with-parent", "--cap-drop", "ALL", "--clearenv",
        "--setenv", "HOME", "/home/user", "--setenv", "LANG", "C.UTF-8",
        "--setenv", "ACI_TRANSPORT", "uds", "--setenv", "XDG_RUNTIME_DIR", "/r",
        "--perms", "0700", "--dir", "/home/user",
        "--perms", "0700", "--dir", "/r", "--perms", "0700", "--dir", "/r/aci",
        "--perms", "0700", "--dir", "/app", *python_runtime(),
    ]
    with ExitStack() as stack:
        descriptors = []

        def bind(path, target, kind, modes, *, writable=False):
            fd = os.open(path, os.O_PATH | os.O_NOFOLLOW)
            stack.callback(os.close, fd)
            info = os.fstat(fd)
            if (info.st_uid != os.geteuid() or not kind(info.st_mode)
                    or stat.S_IMODE(info.st_mode) not in modes
                    or (stat.S_ISREG(info.st_mode) and info.st_nlink != 1)):
                raise ValueError("Invalid private checklist resource")
            descriptors.append(fd)
            command.extend(["--bind-fd" if writable else "--ro-bind-fd", str(fd), str(target)])

        # The manager verifies the executable by path, inode and hash. Keep
        # the same absolute path but never expose the surrounding control files.
        bind(runner, runner, stat.S_ISREG, {0o700})
        bind(endpoint, "/r/aci/manager.sock", stat.S_ISSOCK, {0o600})
        for name in app.files:
            bind(root/name, "/app/"+name, stat.S_ISREG, {0o600, 0o644})
        data = _directory(root, app.key, folder, read_only)
        bind(data, "/data", stat.S_ISDIR, {0o700}, writable=not read_only)
        command += ["--remount-ro", "/", "--chdir", "/app",
                    "--", str(runner), "-ISB", "/app/provider.py", "serve", "/data"]
        return launch(*command, fds=tuple(descriptors))
