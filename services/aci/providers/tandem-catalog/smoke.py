"""Test the on-demand provider and real ACI manager without touching a login."""
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import time

APP = "org.tandem.Catalog"


def check(bin_dir, root):
    env = {"PATH": os.environ["PATH"], "LANG": "C.UTF-8", "ACI_TRANSPORT": "uds"}
    for key in ("HOME", "XDG_CONFIG_HOME", "XDG_RUNTIME_DIR", "XDG_STATE_HOME", "XDG_DATA_HOME"):
        (root / key).mkdir(mode=0o700)
        env[key] = str(root / key)
    policy = root / "XDG_CONFIG_HOME/aci/config.toml"
    policy.parent.mkdir(mode=0o700)
    policy.write_text(f'''[[providers]]
id = "{APP}"
executable = {json.dumps(str(bin_dir / "tandem-catalog"), ensure_ascii=False)}

[[clients]]
name = "catalog-reader"
executable = {json.dumps(str(bin_dir / "aci-cli"), ensure_ascii=False)}
access = ["read"]
''')
    policy.chmod(0o600)

    def cli(*args, error=None):
        p = sp.run([bin_dir / "aci-cli", *args], env=env, capture_output=True, text=True, timeout=12)
        if error is not None:
            assert p.returncode != 0 and json.loads(p.stderr)["code"] == error, p
            return
        if p.returncode:
            raise RuntimeError(p.stderr)
        return json.loads(p.stdout)

    with sp.Popen([bin_dir / "aci-manager", "--uds-only"], env=env) as manager:
        try:
            deadline = time.monotonic() + 10
            while not (root / "XDG_RUNTIME_DIR/aci/manager.sock").is_socket():
                if manager.poll() is not None or time.monotonic() > deadline:
                    raise RuntimeError("ACI manager unavailable")
                time.sleep(0.05)
            access = cli("access")
            assert access["can_read"] and not access["can_write"], access
            sp.run([bin_dir / "tandem-catalog", "--aci-register"], env=env, check=True, timeout=12)
            actions = cli("list-actions", APP)
            assert [(a["id"], a["effect"]) for a in actions] == [("list_functions", "read")]
            result = cli("invoke", APP, "list_functions", "{}")
            assert result["status"] == "review-only" and result["count"] == len(result["functions"]) == 4
            assert all(f["callable"] is False for f in result["functions"])
            cli("invoke", APP, "list_functions", '{"path":"example"}', error="InvalidArguments")
            cli("invoke", APP, "pinPhotoCard", "{}", error="UnknownAction")
            print("PASS real ACI UDS, on-demand catalog, four non-callable declarations, rejected extra field and undeclared action")
        finally:
            if manager.poll() is None:
                manager.terminate()
                try:
                    manager.wait(timeout=5)
                except sp.TimeoutExpired:
                    manager.kill()


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: python3 smoke.py /path/to/release")
    with tempfile.TemporaryDirectory(prefix="tac-") as d:
        check(Path(sys.argv[1]).resolve(strict=True), Path(d))
