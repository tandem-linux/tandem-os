"""Exercise the offline builder and installed zipapp against a tiny local archive."""
import hashlib
import io
from pathlib import Path
from runpy import run_path
import stat
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
import zipfile


def run(*args, expect=0):
    result = subprocess.run([sys.executable, "-IB", *args], cwd=root, capture_output=True,
                            timeout=15, text=True)
    assert result.returncode == expect, (args, result.stdout, result.stderr)
    return result


def contents(folder):
    return {f.relative_to(folder).as_posix(): (f.read_bytes(), stat.S_IMODE(f.stat().st_mode))
            for f in folder.rglob("*") if f.is_file()}


if not __debug__:
    raise SystemExit("Python assertions required")
source = Path(__file__).with_name("search-update.py")
config = run_path(str(source))
base = config["BASE"]
with TemporaryDirectory() as tmp:
    root = Path(tmp)
    original = root / (base + ".tar.gz")
    updates = {}
    for name in config["FILES"]:
        folder = "docs" if name in {"AGENT.md", "SERVICES.md", "ROADMAP.md"} else "apps/desktop"
        file = root / folder / name
        file.parent.mkdir(parents=True, exist_ok=True)
        updates[name] = ("updated " + name).encode()
        file.write_bytes(updates[name])

    expected = {}
    with tarfile.open(original, "w:gz") as archive:
        for folder in (base, base + "/qml", base + "/tools"):
            entry = tarfile.TarInfo(folder)
            entry.type = tarfile.DIRTYPE
            archive.addfile(entry)
        for name in (*updates, "tools/helper", "qml/Unchanged.qml"):
            data = ("original " + name).encode()
            entry = tarfile.TarInfo(base + "/" + name)
            executable = name in {"run.sh", "tandem-os", "tandem-indexd", "tools/helper"}
            entry.mode = 0o755 if executable else 0o644
            entry.size = len(data)
            archive.addfile(entry, io.BytesIO(data))
            expected[name] = (updates.get(name, data), 0o700 if executable else 0o600)

    # Only the temporary builder and its zipapps trust this test fixture.
    data = original.read_bytes()
    builder = root / "scripts/search-update.py"
    builder.parent.mkdir()
    builder.write_text(source.read_text().replace(config["SHA256"], hashlib.sha256(data).hexdigest())
                       .replace(str(config["SIZE"]), str(len(data))))
    first, second = root / "first.pyz", root / "second.pyz"
    run(builder, first)
    run(builder, second)
    payload = first.read_bytes()
    assert payload == second.read_bytes()
    with zipfile.ZipFile(first) as archive:
        assert archive.testzip() is None and len(archive.namelist()) == 1 + len(updates)
        assert archive.read("__main__.py") == builder.read_bytes()
        for name, content in updates.items():
            assert archive.read("overlay/" + name) == content

    target = root / "new desktop"
    wrong = root / "wrong.tar.gz"
    wrong.write_bytes(data[:-1])
    assert "大小" in run(first, wrong, target, expect=1).stderr and not target.exists()
    wrong.write_bytes(data[:-1] + bytes([data[-1] ^ 1]))
    assert "SHA-256" in run(first, wrong, target, expect=1).stderr and not target.exists()
    run(first, original, target)
    assert contents(target) == expected
    (target / "run.sh").write_bytes(b"local changes")
    before = contents(target)
    assert "已存在" in run(first, original, target, expect=1).stderr
    assert contents(target) == before
    assert original.read_bytes() == data and first.read_bytes() == payload
    print("PASS reproducible search update, preserved originals, bad size/hash and existing target refused,",
          len(expected), "files and modes")
