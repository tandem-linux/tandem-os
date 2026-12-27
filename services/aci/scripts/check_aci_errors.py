#!/usr/bin/env python3
"""Compare CLI and MCP call results on fresh buses, with no service activation."""
import argparse
from contextlib import ExitStack
import json
import os
from pathlib import Path
import select
import subprocess as sp
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
TARGET = Path(os.getenv("CARGO_TARGET_DIR", "target"))
BIN = (ROOT / os.getenv("ACI_BIN_DIR", TARGET / "release")).resolve()
PROVIDERS = {"org.tandem.Text": "system-text", "org.tandem.Files": "system-files"}


def stop(proc):
    proc.terminate()
    try:
        proc.wait(timeout=3)
    except sp.TimeoutExpired:
        proc.kill()
        proc.wait()


def check_discovery(bin_dir, env, rpc, tools):
    def cli(*args):
        return json.loads(sp.check_output([bin_dir / "aci-cli", *args], env=env, timeout=10))

    def call(rid, name, **arguments):
        reply = rpc(rid, "tools/call", {"name": name, "arguments": arguments})
        assert "result" in reply and not reply["result"].get("isError"), reply
        return reply["result"]["structuredContent"]

    assert {t["name"] for t in tools} == {
        "search_apps", "list_actions", "describe_action", "call_action"
    }
    apps = cli("search-apps")
    assert call(101, "search_apps") == {"apps": apps}
    assert {a["id"] for a in apps} == {"org.tandem.Files", "org.tandem.Text"}
    assert all(set(a) == {"id", "name", "description"} and a["description"] for a in apps)
    assert cli("search-apps", "no_such_app") == []
    text, = cli("search-apps", "文本与数据")
    assert call(102, "search_apps", query=" TRIM_TEXT ") == {"apps": [text]}

    actions = cli("list-actions", text["id"])
    assert call(103, "list_actions", app_id=text["id"]) == {"actions": actions}
    fields = {"id", "name", "description", "version", "scope", "effect"}
    assert all(set(a) == fields for a in actions)
    trim = next(a for a in actions if a["id"] == "trim_text")
    target = {"app_id": text["id"], "action_id": trim["id"]}
    detail = cli("describe-action", text["id"], trim["id"])
    contract = call(104, "describe_action", **target)
    for result in (detail, contract):
        assert all(result[k] == v for k, v in target.items())
        assert result["input"]["required"] == ["text"]
        assert set(result["output"]["properties"]) == {"text", "length"}
        assert not {"actions", "entities", "manifest", "source"}.intersection(result)
    assert contract["input"] == detail["input"] and contract["output"] == detail["output"]
    args = {"text": "  hello  "}
    value = cli("invoke", text["id"], trim["id"], json.dumps(args))
    assert call(105, "call_action", **target, args=args) == value == {"text": "hello", "length": 5}


def check(root, stack, on_demand, caller, provider):
    env = {"LANG": "C.UTF-8", "PATH": os.environ["PATH"]}
    for key in ("HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_RUNTIME_DIR",
                "XDG_STATE_HOME", "XDG_CACHE_HOME"):
        (root / key).mkdir(mode=0o700)
        env[key] = str(root / key)
    policy = root / "XDG_CONFIG_HOME/aci/config.toml"
    policy.parent.mkdir(mode=0o700)
    with policy.open("w") as out:
        policy.chmod(0o600)
        for app, exe in PROVIDERS.items():
            print(f'[[providers]]\nid="{app}"\nexecutable={json.dumps(str(BIN / exe))}', file=out)
        for exe in ("aci-cli", "aci-mcp"):
            print(f'[[clients]]\nname="{exe}"\nexecutable={json.dumps(str(BIN / exe))}', file=out)
            print('access=["read","write"]', file=out)

    def launch(*args, env=env, **kwargs):
        proc = sp.Popen(args, env=env, **kwargs)
        stack.callback(stop, proc)
        return proc

    config = root / "bus.conf"
    config.write_text(f"""<busconfig>
      <type>session</type><listen>unix:tmpdir={root}</listen><auth>EXTERNAL</auth>
      <policy user="{os.getuid()}"><allow own="*"/><allow send_destination="*"/>
        <allow receive_sender="*"/></policy>
    </busconfig>""")
    bus = launch("dbus-daemon", "--nofork", f"--config-file={config}", "--print-address=1",
                 stdout=sp.PIPE, text=True)
    env["DBUS_SESSION_BUS_ADDRESS"] = bus.stdout.readline().strip()
    assert env["DBUS_SESSION_BUS_ADDRESS"], "Failed to start private D-Bus"
    manager = launch(BIN / "aci-manager")
    caller_env = dict(env, ACI_TRANSPORT=caller)
    provider_env = dict(env, ACI_TRANSPORT=provider)

    def catalog(expected):
        deadline = time.monotonic() + 12
        while time.monotonic() < deadline:
            assert manager.poll() is None, "Manager exited"
            res = sp.run([BIN / "aci-cli", "list"], env=caller_env, capture_output=True, timeout=10)
            if not res.returncode:
                records = json.loads(res.stdout)
                if {r["manifest"]["id"] for r in records} == expected:
                    assert all(r["allowed"] and r["available"] and r["on_demand"] == on_demand
                               for r in records), records
                    return
            time.sleep(0.05)
        raise AssertionError((expected, res.stdout, res.stderr))

    catalog(set())
    for exe in PROVIDERS.values():
        if on_demand:
            sp.run([BIN / exe, "--aci-register"], env=provider_env, check=True, timeout=10)
        else:
            launch(BIN / exe, "--aci-serve", env=provider_env)
    catalog(set(PROVIDERS))
    mcp = launch(BIN / "aci-mcp", env=caller_env, stdin=sp.PIPE, stdout=sp.PIPE, bufsize=0)

    def rpc(rid, method, params):
        msg = {"jsonrpc": "2.0", "method": method, "params": params}
        if rid is not None:
            msg["id"] = rid
        mcp.stdin.write((json.dumps(msg) + "\n").encode())
        while rid is not None:
            assert select.select([mcp.stdout], [], [], 10)[0], f"MCP timeout on {method}"
            reply = json.loads(mcp.stdout.readline())
            if reply.get("id") == rid:
                return reply

    rpc(1, "initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                          "clientInfo": {"name": "check-aci-errors", "version": "1"}})
    rpc(None, "notifications/initialized", {})
    tools = rpc(2, "tools/list", {})["result"]["tools"]

    check_discovery(BIN, caller_env, rpc, tools)

    def call(rid, app, action, args, code=None):
        cli = sp.run([BIN / "aci-cli", "invoke", app, action, json.dumps(args)],
                     env=caller_env, capture_output=True, text=True, timeout=10)
        reply = rpc(rid, "tools/call", {"name": "call_action", "arguments": {
            "app_id": app, "action_id": action, "args": args,
        }})
        if not code:
            assert cli.returncode == 0 and not reply["result"].get("isError"), (cli, reply)
            value = json.loads(cli.stdout)
            assert reply["result"]["structuredContent"] == value, reply
            return value
        assert cli.returncode != 0 and not cli.stdout and len(cli.stderr.splitlines()) == 1, cli
        err = json.loads(cli.stderr)
        assert err["code"] == code and err["message"], err
        if code == "InvalidArguments":
            assert reply["error"]["code"] == -32602 and reply["error"]["data"] == err, reply
        else:
            result = reply["result"]
            assert result["isError"] and json.loads(result["content"][0]["text"]) == err, reply
        return err

    args = {"text": "aba", "to": "z"}
    missing = call(3, "org.tandem.Text", "replace_text", args, "InvalidArguments")
    assert missing["message"] == "The required field 'from' is missing." and "suberr" not in missing, missing
    empty = call(4, "org.tandem.Text", "replace_text", {**args, "from": ""}, "ProviderFailed")
    assert empty["suberr"] == "The 'from' field is empty. Enter the text you want to replace.", empty
    assert "outcome" not in empty, empty

    src, dst = root / "HOME/source.txt", root / "HOME/existing.txt"
    src.write_text("source")
    dst.write_text("keep")
    move = call(5, "org.tandem.Files", "move_file", {"source": str(src), "destination": str(dst)},
                "ProviderFailed")
    assert move["outcome"] == "unknown" and move["suberr"]["reason"] == "DestinationExists", move
    assert src.read_text() == "source" and dst.read_text() == "keep"
    assert str(root) not in json.dumps(move), move
    result = call(6, "org.tandem.Text", "replace_text", {**args, "from": "a"})
    assert result == {"text": "zbz", "count": 2}, result
    wrong_type = call(7, "org.tandem.Text", "replace_text", {**args, "from": 37}, "InvalidArguments")
    assert wrong_type["message"] == "Field 'from': Provide a string.", wrong_type
    return missing, empty, move, wrong_type


def run(on_demand, *, caller="dbus", provider="dbus"):
    with tempfile.TemporaryDirectory(dir="/tmp", prefix="aci-errors-") as tmp, ExitStack() as stack:
        return check(Path(tmp), stack, on_demand, caller, provider)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--show", action="store_true", help="Print the verified call errors as JSON.")
    args = parser.parse_args()
    on_demand, resident = run(True), run(False)
    assert on_demand == resident, (on_demand, resident)
    if args.show:
        keys = ("missing_field", "empty_search", "destination_exists", "wrong_type")
        print(json.dumps(dict(zip(keys, on_demand, strict=True)), ensure_ascii=False, indent=2))
    else:
        print("PASS CLI and MCP call errors and success on both provider backends")
