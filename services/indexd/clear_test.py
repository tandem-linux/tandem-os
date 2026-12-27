#!/usr/bin/env python3
"""Private UDS test for index deletion errors, restart recovery and stale-cache isolation."""
import argparse
import os
from pathlib import Path
import socket
import tempfile

from service_test import Client, DEFAULT, running


def run(binary, root):
    paths = [root / p for p in ("home", "cache", "config", "run", "Work")]
    home, cache, cfg, runtime, folder = paths
    for d in paths:
        d.mkdir(mode=0o700)
    env = dict(HOME=str(home), XDG_CONFIG_HOME=str(cfg), XDG_CACHE_HOME=str(cache),
               XDG_RUNTIME_DIR=str(runtime), PATH="/usr/bin:/bin", LANG="C.UTF-8")
    qt = Path(os.environ.get("TANDEM_QT_RUNTIME") or binary.parent / "runtime")
    if (qt / "lib").is_dir():
        env.update(LD_LIBRARY_PATH=str(qt / "lib"), QT_PLUGIN_PATH=str(qt / "plugins"))
    store = cache / "tandem/file-index"
    db = store / "local-v1.sqlite"
    marker = cfg / "tandem/file-index.ini"
    original = folder / "note.txt"
    original.write_text("晨光")
    query = dict(op="search", tag="read", query="晨光", scope="", image="")
    hello = dict(op="hello", version=2, store=str(cache), config=str(cfg))
    endpoint = runtime / "index.sock"

    def state(client):
        if client.state["busy"]:
            client.wait("state", busy=False)
        return client.state

    def unavailable(client):
        assert db.is_file() and "purgePending=true" in marker.read_text()
        assert state(client)["root"] == str(folder) and "清除未完成" in client.state["status"]
        client.send(query)
        result = client.wait("results", tag="read")
        assert result["error"] and not result["entries"]
        client.apply(folder, ok=False)

    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(endpoint))
        endpoint.chmod(0o600)
        listener.listen()
        try:
            with running(binary, listener, env), Client(endpoint, hello) as client:
                client.apply(folder)
                client.wait("refreshed")
                client.send(query)
                assert client.wait("results", tag="read")["entries"]
                store.chmod(0o500)
                if os.access(store, os.W_OK):
                    raise RuntimeError("Run as an unprivileged user without DAC override")
                client.apply("", ok=False)
                unavailable(client)
            with running(binary, listener, env), Client(endpoint, hello) as client:
                unavailable(client)
        finally:
            if store.exists():
                store.chmod(0o700)
        with running(binary, listener, env), Client(endpoint, hello) as client:
            assert state(client)["root"] == "" and not db.exists()
            assert "purgePending" not in marker.read_text()
            # An unexpected link must not cause deletion in another directory.
            client.apply(folder)
            client.wait("refreshed")
            decoy = root / "decoy"
            decoy.mkdir()
            sentinel = decoy / db.name
            sentinel.write_text("unrelated")
            original_store = store.with_name("original")
            store.rename(original_store)
            store.symlink_to(decoy, target_is_directory=True)
            client.apply("", ok=False)
            assert sentinel.read_text() == "unrelated"
            store.unlink()
            original_store.rename(store)
            client.apply("")
            assert not db.exists() and "purgePending" not in marker.read_text()
        assert original.read_text() == "晨光" and sentinel.read_text() == "unrelated"
        print("PASS unwritable purge rejected, restart blocked stale cache, restart recovery, "
              "symlink refused, retry confirmed after unlink, originals preserved")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, default=DEFAULT)
    with tempfile.TemporaryDirectory(prefix="td-clear-", dir="/tmp") as tmp:
        run(parser.parse_args().binary.resolve(), Path(tmp))
