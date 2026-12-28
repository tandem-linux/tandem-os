"""An opt-in Qwen desktop preview with no changes to systemd or user settings."""
from contextlib import contextmanager, ExitStack
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import tempfile
import time


@contextmanager
def current_adapter(runtime):
    """Use this release's code even if a previous release prepared the model."""
    source = Path(__file__).resolve().parent
    runtime = Path(runtime).resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="tw-model-") as tmp:
        stage = Path(tmp)
        for name in ("frames.mjs", "planner.mjs", "compute.mjs", "server.mjs"):
            shutil.copyfile(source / name, stage / name)
        for name in ("node_modules", "Qwen3-0.6B-Q4_K_M.gguf"):
            (stage / name).symlink_to((runtime / name).resolve(strict=True))
        yield stage


@contextmanager
def process(cmd, env):
    with sp.Popen(cmd, env=env, umask=0o077, stdin=sp.DEVNULL, stdout=sp.DEVNULL) as child:
        try:
            yield child
        finally:
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(timeout=5)
                except sp.TimeoutExpired:
                    child.kill()


def preview(desktop, model, service, theme, check):
    with tempfile.TemporaryDirectory(prefix="tw-preview-") as tmp, ExitStack() as stack:
        if not check:
            display = Path(os.environ["XDG_RUNTIME_DIR"]) / os.environ["WAYLAND_DISPLAY"]
            assert display.is_absolute() and display.is_socket()
        runtime = Path(tmp) / "run"
        private = runtime / "tandem"
        private.mkdir(parents=True, mode=0o700)
        runtime.chmod(0o700)
        sock = private / "wishes.sock"
        basic = dict(HOME=tmp, PATH="/usr/bin:/bin", XDG_RUNTIME_DIR=str(runtime), LANG="C.UTF-8")
        gateway = dict(basic, **service)
        command = ["systemd-socket-activate", "-l", str(sock), *["-E"+k for k in gateway],
                   desktop / "tandem-wish-gateway"]

        def activate():
            bridge = stack.enter_context(process(command, gateway))
            for _ in range(120):
                if bridge.poll() is not None:
                    raise RuntimeError("Gateway startup failed")
                if sock.is_socket():
                    sock.chmod(0o600)
                    return bridge
                time.sleep(.05)
            raise RuntimeError("Gateway activation timed out")

        bridge = activate()
        if check:
            start = time.monotonic()
            data = {"surfaceId":"wish-preview", "prompt":"做一个「周末采购」清单，包括牛奶、苹果、面包、鸡蛋"}
            result = sp.run(["/usr/bin/curl","-q","-fsS","--max-time","45","--unix-socket",sock,
                             "-H","Content-Type: application/json","--data-binary","@-",
                             "http://localhost/api/wishes"],input=json.dumps(data).encode(),
                            check=True,timeout=50,env=basic,capture_output=True)
            frames = [json.loads(line) for line in result.stdout.splitlines()]
            assert frames[-1] == {"done":True}
            assert frames[1]["beginRendering"] == {"root":"root","surfaceId":"wish-preview"}
            labels = [c["component"]["CheckBox"]["label"]["literalString"] for r in frames
                      for c in r.get("surfaceUpdate",{}).get("components",[]) if "CheckBox" in c["component"]]
            assert labels == ["牛奶","苹果","面包","鸡蛋"]
            print(json.dumps({"gateway_ms": round(1000 * (time.monotonic() - start)), "items":len(labels)}))
            print("PASS second checklist through the private Go gateway")
            return 0
        client = dict(basic, WAYLAND_DISPLAY=str(display), QT_QPA_PLATFORM="wayland", XDG_SESSION_TYPE="wayland",
                      TANDEM_WISH_URL="unix",TANDEM_INDEX_MODE="embedded", GIO_USE_VFS="local")
        for name in ("TANDEM_QT_RUNTIME","XKB_CONFIG_ROOT","XDG_DATA_DIRS","QT_QUICK_BACKEND","LIBGL_ALWAYS_SOFTWARE"):
            if name in os.environ:
                client[name] = os.environ[name]
        qt = stack.enter_context(process([desktop/"run.sh","--fresh","--windowed","--no-weather","--"+theme],client))
        while qt.poll() is None:
            if model.poll() is not None:
                raise RuntimeError("Qwen process stopped")
            if bridge.poll() is not None:
                if bridge.returncode:
                    raise RuntimeError("Gateway stopped")
                # Socket activation without a permanent systemd user unit.
                sock.unlink(missing_ok=True)
                bridge = activate()
            time.sleep(.2)
        return qt.returncode
