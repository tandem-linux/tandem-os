"""Offline guest-agent, dpkg and systemd tests. No VM or installed package is touched."""
from contextlib import redirect_stderr, redirect_stdout
import base64
import fcntl
import hashlib
import importlib.util
import io
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location("vm", Path(__file__).resolve().parents[1] / "vm.py")
vm = importlib.util.module_from_spec(SPEC)
with patch.object(sys, "argv", ["vm.py", "-", "test"]):
    SPEC.loader.exec_module(vm)

PACKAGE = "tandem-desktop-vm"
OLD = "4.1.0~preview9+vm10"
NEW = "4.1.0~preview10+vm1"
VERIFY = ("dpkg", "--verify", PACKAGE)
AUDIT = ("dpkg", "--audit")
QUERY = ("dpkg-query", "-W", r"-f=${Package}\t${Architecture}\t${Status}\t${Version}\n", PACKAGE)
MANIFEST = ("dpkg-query", "--control-show", PACKAGE, "md5sums")
STOP = ("systemctl", "stop", "tandem-vm")
START = ("systemctl", "start", "tandem-vm")


def record(version, status="install ok installed", arch="amd64", package=PACKAGE):
    return f"{package}\t{arch}\t{status}\t{version}\n".encode()


class Trial(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="td-candidate-", dir="/tmp")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        vm.state = self.root
        self.sock = socket.socket(socket.AF_UNIX)
        self.addCleanup(self.sock.close)
        self.sock.bind(str(self.root / "qga.sock"))  # no listener
        self.src = self.root / "test package.deb"
        self.src.write_bytes(b"local fixture" * 14000)
        self.digest = hashlib.sha256(self.src.read_bytes()).hexdigest()
        self.mark = self.root / "candidate-only"
        self.mark.write_text(self.digest + "\n")
        self.mark.chmod(0o600)
        self.guest_file = self.root / "transfer.deb"
        self.dry = ("dpkg", "--no-act", "--install", self.guest_file)
        self.install = ("dpkg", "--install", self.guest_file)
        self.channel = self.enterContext(patch.object(vm, "Channel"))
        self.channel.return_value.call.side_effect = self.transfer
        self.agent = self.enterContext(patch.object(vm, "execute", side_effect=self.guest))
        self.short = self.corrupt = False
        self.reset()

    def reset(self):
        self.applied = False
        self.commands = []
        self.candidate = NEW
        self.results = {}
        self.updates = []

    def transfer(self, name, **kwargs):
        if name == "guest-file-open":
            self.remote = kwargs["path"]
            self.assertRegex(self.remote, r"^/root/tandem-[a-f0-9]{32}\.deb$")
            self.content = bytearray()
            return 11
        self.assertEqual(kwargs["handle"], 11)
        if name == "guest-file-write":
            data = base64.b64decode(kwargs["buf-b64"])
            self.content.extend(data)
            return {"count": len(data) - int(self.short)}
        self.assertEqual(name, "guest-file-close")

    def guest(self, args, *, user):
        self.assertFalse(user)
        self.assertEqual(args[:3], ["/usr/bin/python3", "-IB", "-c"])
        argv = ["-c"]
        if len(args) > 4:
            self.assertEqual(args[4:], [self.remote, self.digest])
            self.guest_file.write_bytes(self.content + (b"damage" if self.corrupt else b""))
            argv.extend([str(self.guest_file), self.digest])
        stream = io.StringIO()
        with patch.object(sys, "argv", argv), redirect_stdout(stream), \
                patch.object(Path, "iterdir", return_value=self.updates), \
                patch.object(subprocess, "run", self.command), patch.object(Path, "is_file", return_value=True):
            try:
                exec(compile(args[3], "<guest>", "exec"), {})
            except SystemExit as error:
                return 1, stream.getvalue().encode(), str(error).encode()
        return 0, stream.getvalue().encode(), b""

    def command(self, args, **kwargs):
        # Mock every subprocess, including version comparison. In Debian ordering
        # preview10 > preview9, while a lexicographical comparison says otherwise.
        self.commands.append(args)
        self.assertTrue(kwargs["capture_output"])
        self.assertEqual(kwargs["stdin"], subprocess.DEVNULL)
        if (self.applied, args) in self.results:
            return subprocess.CompletedProcess(args, *self.results[self.applied, args])
        values = {
            VERIFY: b"", AUDIT: b"", QUERY: record(self.candidate if self.applied else OLD),
            MANIFEST: b"0" * 32 + b"  opt/tandem/tandem-os\n",
            ("dpkg", "--print-architecture"): b"amd64\n",
            self.dry: b"Would install\n", self.install: b"Setting up desktop\n",
            STOP: b"", START: b"",
            ("dpkg-deb", "-f", self.guest_file, "Package"): PACKAGE.encode() + b"\n",
            ("dpkg-deb", "-f", self.guest_file, "Architecture"): b"amd64\n",
            ("dpkg-deb", "-f", self.guest_file, "Version"): self.candidate.encode() + b"\n",
        }
        if args[:2] == ("dpkg", "--validate-version"):
            return subprocess.CompletedProcess(args, 0, b"", b"")
        if args[:2] == ("dpkg", "--compare-versions"):
            self.assertEqual(args[2:], (self.candidate, "gt", OLD))
            return subprocess.CompletedProcess(args, int(self.candidate != NEW), b"", b"")
        self.assertIn(args, values)
        if args == self.install:
            self.applied = True
        return subprocess.CompletedProcess(args, 0, values[args], b"")

    def run_cli(self, *args, fails=False):
        vm.action, *vm.args = args
        with redirect_stdout(io.TextIOWrapper(io.BytesIO())) as out, \
                redirect_stderr(io.TextIOWrapper(io.BytesIO())):
            if fails:
                with self.assertRaises((SystemExit, OSError)) as caught:
                    vm.main()
                if isinstance(caught.exception, SystemExit):
                    self.assertNotEqual(caught.exception.code, 0)
                self.assertEqual(out.buffer.getvalue(), b"")
            else:
                vm.main()
            return out.buffer.getvalue()

    def candidate_cli(self, fails=False):
        return self.run_cli("install-candidate", str(self.src), self.digest, fails=fails)

    def test_install_and_read_only_verification(self):
        self.assertEqual(self.candidate_cli(), NEW.encode() + b"\n")
        self.assertEqual(self.content, self.src.read_bytes())
        self.assertFalse(self.guest_file.exists())
        self.assertEqual([c for c in self.commands if c in (AUDIT, VERIFY, self.dry, STOP, self.install, START)],
                         [AUDIT, VERIFY, self.dry, STOP, self.install, AUDIT, VERIFY, START])
        self.mark.unlink()
        self.commands.clear()
        self.assertEqual(self.run_cli("verify-desktop"), NEW.encode() + b"\n")
        self.assertEqual([c for c in self.commands if c in (VERIFY, AUDIT, STOP, START, self.install)],
                         [AUDIT, VERIFY])

    def test_bad_arguments_and_trial_boundary_never_connect(self):
        for args in (("verify-desktop", "extra"), ("install-candidate",),
                     ("install-candidate", self.src.name, self.digest),
                     ("install-candidate", str(self.src), self.digest + "\n")):
            self.run_cli(*args, fails=True)
        self.root.chmod(0o755)
        self.candidate_cli(fails=True)
        self.root.chmod(0o700)
        self.mark.chmod(0o644)
        self.candidate_cli(fails=True)
        self.mark.chmod(0o600)
        self.mark.write_text("0" * 64 + "\n")
        self.candidate_cli(fails=True)
        saved = self.mark.rename(self.root / "not-a-marker")
        self.candidate_cli(fails=True)
        saved.write_text(self.digest + "\n")
        self.mark.symlink_to(saved)
        self.candidate_cli(fails=True)
        self.mark.unlink()
        os.link(saved, self.mark)
        self.candidate_cli(fails=True)
        saved.unlink()
        actual = (self.root / "qga.sock").rename(self.root / "different.sock")
        (self.root / "qga.sock").symlink_to(actual)
        self.candidate_cli(fails=True)
        self.channel.assert_not_called()
        self.agent.assert_not_called()

    def test_digest_before_copy_and_before_guest_dpkg(self):
        self.src.write_bytes(b"changed")
        self.candidate_cli(fails=True)
        self.channel.assert_not_called()
        self.src.write_bytes(b"local fixture" * 14000)
        self.corrupt = True
        self.candidate_cli(fails=True)
        self.assertFalse(self.guest_file.exists())
        self.assertEqual(self.commands, [])

    def test_short_transfer_or_withdrawn_marker(self):
        self.short = True
        self.candidate_cli(fails=True)
        self.short = False
        transfer = vm.upload_package

        def revoke(src):
            result = transfer(src)
            self.mark.unlink()
            return result

        with patch.object(vm, "upload_package", revoke):
            self.candidate_cli(fails=True)
        self.agent.assert_not_called()

    def test_only_strict_upgrade_before_service_stop(self):
        for version in (OLD, "4.1.0~preview8"):
            self.reset()
            self.candidate = version
            self.candidate_cli(fails=True)
            self.assertNotIn(STOP, self.commands)
            self.assertNotIn(self.install, self.commands)
        for field, value in (("Package", b"other\n"), ("Architecture", b"all\n"),
                             ("Version", b"4.1\n4.2\n")):
            self.reset()
            self.results[False, ("dpkg-deb", "-f", self.guest_file, field)] = (0, value, b"")
            self.candidate_cli(fails=True)
            self.assertNotIn(STOP, self.commands)
        for command in (self.dry, STOP):
            self.reset()
            self.results[False, command] = (1, b"", b"failed")
            self.candidate_cli(fails=True)
            self.assertNotIn(self.install, self.commands)

    def test_incomplete_or_modified_desktop_before_and_after(self):
        failures = [
            (AUDIT, 0, b"interrupted\n", b""), (AUDIT, 0, b"", b"pending updates"),
            (QUERY, 0, record(OLD, "install ok unpacked"), b""),
            (QUERY, 0, record(OLD, "install reinstreq half-configured"), b""),
            (QUERY, 0, record(OLD, arch="arm64"), b""),
            (QUERY, 0, record(OLD, package="other"), b""),
            (QUERY, 0, record(OLD) * 2, b""),
            (MANIFEST, 0, b"", b""), (MANIFEST, 0, b"bad  opt/tandem/tandem-os\n", b""),
            (VERIFY, 0, b"??5?????? changed\n", b""),
            (VERIFY, 0, b"\n", b""), (VERIFY, 0, b"", b"warning"), (VERIFY, 1, b"", b""),
        ]
        for after in (False, True):
            for cmd, rc, out, err in failures:
                with self.subTest(after=after, command=cmd, output=out):
                    self.reset()
                    self.results[after, cmd] = (rc, out, err)
                    if not after:
                        self.run_cli("verify-desktop", fails=True)
                    self.candidate_cli(fails=True)
                    self.assertEqual(self.install in self.commands, after)
                    self.assertNotIn(START, self.commands)
                    self.assertFalse(self.guest_file.exists())

    def test_pending_dpkg_status_fragment(self):
        self.updates.append(Path("0000"))
        self.run_cli("verify-desktop", fails=True)
        self.candidate_cli(fails=True)
        self.assertNotIn(STOP, self.commands)
        self.assertNotIn(self.install, self.commands)

    def test_no_version_stdout_for_failed_or_malformed_guest_responses(self):
        self.agent.side_effect = None
        for result in ((1, b"4.1\n", b""), (0, b"4.1\n", b"warning"),
                       (0, b"4.1\nother\n", b""), (0, b"", b"")):
            self.agent.return_value = result
            self.run_cli("verify-desktop", fails=True)

    def test_install_failure_or_unexpected_final_version(self):
        for after, cmd, rc, out in ((False, self.install, 1, b""), (True, QUERY, 0, record(OLD)),
                                    (True, START, 1, b"")):
            self.reset()
            self.results[after, cmd] = (rc, out, b"")
            self.candidate_cli(fails=True)
            self.assertEqual(self.commands.count(self.install), 1)
            self.assertFalse(self.guest_file.exists())

    def test_legacy_upgrade_still_runs_health_check(self):
        self.mark.unlink()
        self.agent.side_effect = None
        self.agent.return_value = (0, b"lab output\n", b"")
        with patch.object(vm, "check", side_effect=SystemExit(0)) as health:
            with self.assertRaises(SystemExit) as exit_status:
                self.run_cli("upgrade", str(self.src))
            self.assertEqual(exit_status.exception.code, 0)
            health.assert_called_once()
        args = self.agent.call_args.args[0]
        self.assertEqual(args[:2], ["/bin/bash", "-c"])
        self.assertEqual(args[-2:], [self.remote, self.digest])

    def test_viewer_directory_locks(self):
        fd = os.open(self.root, os.O_RDONLY | os.O_DIRECTORY)
        self.addCleanup(os.close, fd)

        def viewing():
            fcntl.flock(fd, fcntl.LOCK_SH | fcntl.LOCK_NB)
            with self.assertRaises(BlockingIOError):
                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)

        for action, name in (("display", "display"), ("gpu-display", "stream_gpu")):
            with patch.object(vm, name, side_effect=viewing) as viewer:
                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                self.run_cli(action, fails=True)
                viewer.assert_not_called()
                fcntl.flock(fd, fcntl.LOCK_UN)
                self.run_cli(action)
                viewer.assert_called_once()
                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)


if __name__ == "__main__":
    unittest.main(verbosity=2)
