"""Run with python -B graphics/test_vm_help.py. No real VM, password or GUI."""
import unittest
from unittest.mock import patch
import vm_help


class LocalHelp(unittest.TestCase):
    example = "debian13-20260613-090001-Z1Ffe3"
    run_path = "/mnt/h/tandem-linux/vm-preview/" + example + "/run-20260613-092212-H4Gt89"

    @patch("vm_help.wsl")
    def test_selects_the_displayed_edition(self, wsl):
        for edition in ("preview", "demo"):
            wsl.reset_mock()
            wsl.side_effect = [self.run_path, "a" * 16]
            self.assertEqual(vm_help.reveal(self.example, edition), "a" * 16)
            lookup, read = wsl.call_args_list
            self.assertEqual(lookup.args[-1], edition)
            self.assertFalse(lookup.kwargs.get("admin"))
            self.assertTrue(read.kwargs["admin"])
            self.assertEqual(read.args[-1], "/var/tmp/tandem-preview-build/" + self.example + ".unlock")

    @patch("vm_help.wsl")
    def test_login_is_independent(self, wsl):
        login_path = self.run_path.replace("vm-preview", "vm-login")
        for edition in ("login", "login-gpu", "login-" + self.example, "login-gpu-" + self.example):
            wsl.reset_mock()
            wsl.side_effect = [login_path, "c" * 16]
            self.assertEqual(vm_help.reveal(self.example, edition), "c" * 16)
            lookup, read = wsl.call_args_list
            self.assertEqual(lookup.args[-1], edition)
            self.assertFalse(lookup.kwargs.get("admin"))
            self.assertTrue(read.kwargs["admin"])
            self.assertEqual(read.args[-1], "/var/tmp/tandem-login-build/" + self.example + ".unlock")
        wsl.side_effect = None
        for edition, folder in (("login", self.run_path), ("demo", login_path), ("preview", login_path),
                                ("login-gpu", self.run_path), ("login-gpu", login_path + "/other"),
                                ("login-gpu", login_path.replace("Z1Ffe3", "XXYy77")),
                                ("login", login_path.replace("Z1Ffe3", "XXYy77")),
                                ("login", login_path + "/other")):
            wsl.reset_mock()
            wsl.return_value = folder
            with self.assertRaises(ValueError):
                vm_help.reveal(self.example, edition)
            self.assertEqual(wsl.call_count, 1)
            self.assertFalse(wsl.call_args.kwargs.get("admin"))

    @patch("vm_help.wsl")
    def test_build_id_pins_the_running_image(self, wsl):
        # Even a newly opened dialog must not adopt another state marker.
        other = self.example.replace("Z1Ffe3", "z1ffe3")
        wsl.return_value = self.run_path.replace("vm-preview", "vm-login").replace(self.example, other)
        for base in ("login", "login-gpu"):
            edition = base + "-" + self.example
            self.assertEqual(vm_help.split_edition(edition), (base, self.example))
            wsl.reset_mock()
            with self.assertRaises(ValueError):
                vm_help.reveal(other, edition)
            self.assertEqual(wsl.call_count, 1)
            self.assertEqual(wsl.call_args.args[-1], edition)
            self.assertFalse(wsl.call_args.kwargs.get("admin"))

    @patch("vm_help.wsl")
    def test_only_exact_login_build_ids_are_accepted(self, wsl):
        for edition in ("demo-" + self.example, "preview-" + self.example,
                        "login-" + self.example + "/other", "login-gpu-" + self.example + "\n",
                        "login-" + self.example.upper(), "login-gpu-" + self.example[:-1],
                        "login-../" + self.example, "login-gpu-" + self.example + ";true"):
            with self.assertRaises(ValueError):
                vm_help.image_id(edition)
        wsl.assert_not_called()

    @patch("vm_help.wsl")
    def test_never_reads_after_a_switch_or_an_unknown_path(self, wsl):
        for folder in (self.run_path.replace("Z1Ffe3", "XXYy77"), self.run_path + "/other",
                       self.run_path.replace("vm-preview", "vm-dev"), "/tmp/other"):
            wsl.reset_mock()
            wsl.return_value = folder
            with self.assertRaises(ValueError):
                vm_help.reveal(self.example, "demo")
            self.assertEqual(wsl.call_count, 1)
            self.assertFalse(wsl.call_args.kwargs.get("admin"))

    @patch("vm_help.wsl")
    def test_unknown_edition_and_unexpected_file(self, wsl):
        with self.assertRaises(ValueError):
            vm_help.image_id("../bad")
        wsl.assert_not_called()
        wsl.side_effect = [self.run_path, "bad contents"]
        with self.assertRaises(ValueError):
            vm_help.reveal(self.example, "demo")


if __name__ == "__main__":
    unittest.main()
