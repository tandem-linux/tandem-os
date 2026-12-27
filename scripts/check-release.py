#!/usr/bin/env python3
"""Offline compatibility checks for tandem and its Rust ACI workspace."""
import argparse
import ast
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys

ROOT = Path(__file__).resolve().parents[1]
PINS = json.loads((ROOT / "scripts/aci-compat.json").read_text())


def git(path, *args):
    return sp.check_output(["git", "-C", path, *args], text=True).strip()


def require(check, message):
    if not check:
        raise ValueError(message)


def run(folder, *cmd):
    sp.run(cmd, cwd=folder, check=True)


def clean(folder, path="."):
    require(not git(folder, "status", "--porcelain", "--untracked-files=all",
                    "--ignore-submodules=dirty", "--", path), f"Local changes under {folder / path}")


def embedded():
    require(set(PINS) == {"aci_tree"}
            and all(re.fullmatch("[0-9a-f]{40}", value) for value in PINS.values()), "Invalid pins")
    if (ROOT / ".git").exists():
        clean(ROOT, "services/aci")
        require(git(ROOT, "rev-parse", "HEAD:services/aci") == PINS["aci_tree"], "Bundled ACI tree drift")
    run(ROOT / "services/aci", sys.executable, "-B", "scripts/verify_source.py", "--tandem", ROOT)
    print("PASS embedded ACI source, tree pin and catalog", flush=True)


def standalone(aci):
    require(Path(git(aci, "rev-parse", "--show-toplevel")) == aci, f"Not a checkout: {aci}")
    clean(aci)
    require(git(aci, "rev-parse", "HEAD^{tree}") == PINS["aci_tree"], "Independent ACI tree drift")
    run(aci, sys.executable, "-B", "scripts/verify_source.py", "--tandem", ROOT)
    run(aci, "cargo", "fmt", "--all", "--check")
    for script in (aci / "scripts").glob("*.sh"):
        run(aci, "bash", "-n", script)
    for script in (aci / "scripts").glob("*.py"):
        ast.parse(script.read_text(), filename=str(script))
    print("PASS standalone ACI checkout matches bundled services/aci tree", flush=True)
    return aci


def runtime(aci, target, desktop):
    directory = target / "release"
    for name in ("aci-manager", "aci-cli", "aci-mcp", "cli-statistics", "examples/check_dispatch"):
        require(os.access(directory / name, os.X_OK), f"Missing {directory / name}")
    os.environ.update(CARGO_TARGET_DIR=str(target), ACI_BIN_DIR=str(directory))
    run(aci, "bash", "scripts/check.sh", *([desktop] if desktop else []))
    print("PASS selected binaries, private D-Bus activation, MCP and UDS dispatch", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--embedded-only", action="store_true", help="Check only the in-tree Rust workspace")
    parser.add_argument("--aci", type=Path, help="Standalone ACI checkout to compare against services/aci")
    parser.add_argument("--runtime-target", type=Path, help="Trusted ACI Cargo target with release binaries")
    parser.add_argument("--desktop", type=Path, help="Also exercise a built Qt desktop offscreen")
    args = parser.parse_args()
    if args.embedded_only and (args.aci or args.runtime_target):
        parser.error("external checks cannot be combined with --embedded-only")
    if args.desktop and not args.runtime_target:
        parser.error("--desktop requires --runtime-target")
    require(__debug__ and not os.environ.get("PYTHONOPTIMIZE"), "Run without Python optimization")
    os.environ.update(CARGO_NET_OFFLINE="true", GIT_OPTIONAL_LOCKS="0", PYTHONDONTWRITEBYTECODE="1")
    for name in ["ACI_TOKEN", "ACI_TRANSPORT", "DBUS_SESSION_BUS_ADDRESS", "DBUS_STARTER_ADDRESS",
                 "DBUS_STARTER_BUS_TYPE", "DISPLAY", "WAYLAND_DISPLAY"]:
        os.environ.pop(name, None)
    embedded()
    if args.embedded_only:
        return
    aci = standalone((args.aci or ROOT.parent / "aci").resolve(strict=True))
    if args.runtime_target:
        runtime(aci, args.runtime_target.resolve(strict=True),
                args.desktop.resolve(strict=True) if args.desktop else None)
    else:
        print("PENDING runtime checks (supply --runtime-target)")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, SyntaxError, sp.CalledProcessError) as error:
        sys.exit(f"FAIL {error}")
