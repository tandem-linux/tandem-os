"""Read-only runtime for isolated checklist providers on Debian/Ubuntu amd64."""
import os
from pathlib import Path
import stat
import sys


# System CPython, its asyncio/SSL, hashlib, sqlite3, ctypes, uuid and
# compression extensions, and their transitive ELF dependencies. Keep this
# list explicit so a new dependency requires review before it is mounted.
_LIBDIR = Path("/usr/lib/x86_64-linux-gnu")
_LOADER = "ld-linux-x86-64.so.2"
_LIBS = (
    _LOADER, "libc.so.6", "libm.so.6", "libz.so.1", "libexpat.so.1",
    "libssl.so.3", "libcrypto.so.3", "libsqlite3.so.0", "libffi.so.8",
    "libuuid.so.1", "libbz2.so.1.0", "liblzma.so.5", "libzstd.so.1",
)


def _trusted(path, kind):
    info = path.lstat()
    if not kind(info.st_mode) or info.st_uid != 0 or info.st_mode & 0o6022:
        raise ValueError("Invalid system Python runtime")


def python_runtime() -> list[str]:
    """Bubblewrap arguments for the system interpreter's -ISB runtime only."""
    if (sys.platform != "linux" or os.uname().machine != "x86_64"
            or sys.implementation.name != "cpython" or sys.base_prefix != "/usr"
            or sys.version_info.major != 3 or sys.version_info.minor < 11):
        raise ValueError("Unsupported checklist Python runtime")
    stdlib = Path(f"/usr/lib/python3.{sys.version_info.minor}")
    for directory in (Path("/usr"), stdlib.parent, stdlib, _LIBDIR):
        _trusted(directory, stat.S_ISDIR)
    # Debian's dist-packages lives outside this versioned directory.
    if any(os.path.lexists(stdlib / name) for name in ("dist-packages", "site-packages")):
        raise ValueError("Expected a standalone Python standard library")
    args = ["--ro-bind", str(stdlib), str(stdlib)]
    for name in _LIBS:
        source = (_LIBDIR / name).resolve(strict=True)
        if source.parent != _LIBDIR:
            raise ValueError("Unexpected system library location")
        _trusted(source, stat.S_ISREG)
        destination = "/lib64/" if name == _LOADER else "/lib/x86_64-linux-gnu/"
        args.extend(["--ro-bind", str(source), destination + name])
    return args
