"""Exercise only child windows of a fresh private headless Sway instance."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import time

LAB = Path(__file__).resolve().parent


def until(what, condition):
    deadline = time.monotonic() + 6
    while time.monotonic() < deadline:
        result = condition()
        if result:
            return result
        time.sleep(0.05)
    raise RuntimeError("Failed waiting for " + what)


def walk(tree):
    yield tree
    for child in tree.get("nodes", []) + tree.get("floating_nodes", []):
        yield from walk(child)


class Lab:
    def __init__(self, directory):
        self.work = directory
        self.clients = {}
        self.env = dict(os.environ, DBUS_SYSTEM_BUS_ADDRESS=os.environ["DBUS_SESSION_BUS_ADDRESS"])
        self.compositor = self.launch("sway", ["sway", "-c", LAB / "sway.conf"], self.env)

    def launch(self, key, command, env):
        with (self.work / (key + ".log")).open("w") as log:
            return sp.Popen(command, env=env, stdout=log, stderr=sp.STDOUT)

    def log(self, key):
        return (self.work / (key + ".log")).read_text(errors="replace")

    def connect(self):
        folder = self.work / "run"

        def ready():
            if self.compositor.poll() is not None:
                raise RuntimeError(self.log("sway"))
            for wl in folder.glob("wayland-*"):
                for ipc in folder.glob("sway-ipc.*.sock"):
                    if wl.is_socket() and ipc.is_socket():
                        return wl, ipc
        wl, self.ipc = until("private sockets", ready)
        self.env["WAYLAND_DISPLAY"] = wl.name

    def msg(self, kind, *args):
        data = sp.check_output(["swaymsg", "-s", self.ipc, "-r", "-t", kind, *args],
                               timeout=3)
        return json.loads(data)

    def command(self, text):
        reply = self.msg("command", text)
        if not reply or not all(r["success"] for r in reply):
            raise RuntimeError(str(reply))

    def node(self, key):
        process = self.clients[key]
        if process.poll() is not None:
            raise RuntimeError(self.log(key)[-1400:])
        return next((n for n in walk(self.msg("get_tree")) if n.get("pid") == process.pid), None)

    def start(self, key, role=None):
        env = dict(self.env, WAYLAND_DEBUG="client")
        if key == "gtk":
            cmd = [sys.executable, "-B", LAB / "gtk-client.py"]
        else:
            cmd = [self.work / "client", role or key, LAB / "Native.qml"]
            if runtime := env.get("TANDEM_QT_RUNTIME"):
                env["LD_LIBRARY_PATH"] = runtime + "/lib:" + env.get("LD_LIBRARY_PATH", "")
                env["QML2_IMPORT_PATH"] = runtime + "/qml"
                env["QT_PLUGIN_PATH"] = runtime + "/plugins"
        self.clients[key] = self.launch(key, cmd, env)
        until(key + " mapped", lambda: self.node(key))

    def close(self):
        for proc in [*self.clients.values(), self.compositor]:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=2)
                except sp.TimeoutExpired:
                    proc.kill()
                    proc.wait()

    def change(self, key, text):
        self.command(f'[con_id={self.node(key)["id"]}] {text}')

    def focus(self, key):
        self.change(key, "focus")
        until(key + " focused", lambda: self.node(key)["focused"])
        for client in ("own", "qt"):
            def client_agrees():
                states = re.findall(r"LAB focus ([01])", self.log(client))
                return states and int(states[-1]) == int(client == key)
            until(client + " activation state", client_agrees)

    def expect_mode(self, mode):
        # A client request is not a compositor decision. Inspect the configure
        # event, including libwayland's newer '#' and older '@' id notation.
        def negotiated():
            modes = re.findall(r"zxdg_toplevel_decoration_v1[#@]\d+\.configure\(([12])\)",
                               self.log("qt"))
            return modes and int(modes[-1]) == mode
        until("xdg-decoration mode " + str(mode), negotiated)

    def expect_own(self, w, h, scale):
        def matching():
            frames = re.findall(r"LAB frame (.+)", self.log("own"))
            return (frames and frames[-1] == f"{w}x{h} scale {scale:.2f} bar 54"
                    and self.node("own")["deco_rect"]["height"] == 0)
        until("shared 54px bar without a server title", matching)

    def expect_pixels(self, output, x):
        # Read only a synthetic output on the private socket, never the caller's
        # compositor. Downsample the 2x output to logical pixels in grim.
        def matches():
            pixels = sp.check_output(["grim", "-o", output, "-s", "1", "-t", "ppm", "-"],
                                     env=self.env, timeout=3)
            header = re.match(rb"P6\s+(\d+)\s+(\d+)\s+255\s", pixels)
            if not header:
                raise RuntimeError("Expected a P6 image from grim")
            width = int(header[1])
            colors = [(255, 100, 93), (255, 190, 64), (79, 202, 134)]
            for dx, expected in zip((28, 49, 71), colors):
                start = header.end() + (27 * width + x + dx) * 3
                actual = pixels[start:start+3]
                if len(actual) != 3 or max(abs(a-b) for a, b in zip(actual, expected)) > 4:
                    return False
            return True
        until("visible B controls on " + output, matches)
        print("PASS", output, "B control colors and placement from rendered pixels")


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def exercise(lab, gtk, pixels):
    lab.connect()
    outputs = {o["name"]: (o["rect"]["width"], o["rect"]["height"], o["scale"])
               for o in lab.msg("get_outputs") if o["active"]}
    require(outputs == {"HEADLESS-1": (1280, 800, 1), "HEADLESS-2": (800, 500, 2)},
            f"Unexpected outputs {outputs}")
    print("PASS", lab.msg("get_version")["human_readable"], "headless", outputs)
    lab.command("focus output HEADLESS-1")
    lab.start("qt")
    lab.expect_mode(2)
    until("first Qt focus", lambda: "LAB focus 1" in lab.log("qt"))
    print("INFO", re.search(r"LAB (Qt [\d.]+)", lab.log("qt"))[1])
    lab.command("splith")
    lab.start("own")
    lab.focus("own")
    lab.expect_own(640, 800, 1)
    qt, own = lab.node("qt"), lab.node("own")
    require(qt["pid"] != own["pid"], "Expected separate processes")
    require(qt["rect"]["x"] == 0 and qt["rect"]["width"] == own["rect"]["x"] == 640
            and own["rect"]["width"] == 640, "Non-adjacent split")
    require(qt["deco_rect"]["height"] > 0 and "LAB shared" not in lab.log("qt"),
            "Expected compositor title for stock Qt")
    require(lab.log("own").count("LAB shared WindowBar") == 1, "Missing or repeated bar")
    print("PASS two processes, 640 + 640 split, server title", qt["deco_rect"]["height"],
          "shared title 54, extra server title 0")
    if pixels:
        lab.expect_pixels("HEADLESS-1", 640)
    lab.focus("qt")
    lab.focus("own")
    print("PASS focus Qt → Tandem in both Sway and Qt")

    lab.change("own", "move container to output HEADLESS-2")
    lab.focus("own")
    lab.expect_own(800, 500, 2)
    require(lab.node("own")["rect"]["x"] == 1280, "Expected second output")
    if pixels:
        lab.expect_pixels("HEADLESS-2", 0)
    print("PASS move 640x800@1 → 800x500@2, title 54 logical px")

    lab.change("qt", "border csd")
    lab.expect_mode(1)
    print("INFO tiled CSD negotiation, server title height", lab.node("qt")["deco_rect"]["height"])
    lab.change("qt", "floating enable, border csd")
    lab.expect_mode(1)
    until("floating CSD", lambda: lab.node("qt")["deco_rect"]["height"] == 0)
    lab.change("qt", "border normal, floating disable")
    lab.expect_mode(2)
    until("server title restored", lambda: lab.node("qt")["deco_rect"]["height"] > 0)
    print("PASS Qt xdg-decoration configure 2 → 1 → 2, floating CSD has no server title")

    lab.command("focus output HEADLESS-1")
    lab.change("own", "move container to output HEADLESS-1")
    lab.focus("own")
    lab.expect_own(640, 800, 1)
    require(lab.node("own")["rect"]["x"] < 1280, "Expected return to first output")
    print("PASS return 640x800@1, title and split restored")
    if gtk:
        lab.change("own", "move container to output HEADLESS-2")
        lab.command("focus output HEADLESS-1")
        lab.start("gtk")
        lab.focus("gtk")
        until("visible GTK title", lambda: re.search(r"LAB HeaderBar [1-9]\d+", lab.log("gtk")))
        require(lab.node("gtk")["deco_rect"]["height"] == 0, "Extra title over GTK header")
        print("PASS GTK 3 HeaderBar, extra server title 0")

    for key in lab.clients:
        node = lab.node(key)
        require(node["shell"] == "xdg_shell" and node["app_id"] == "org.tandem.Lab" + key.title(),
                "Invalid native toplevel: " + key)
        require(".get_toplevel(" in lab.log(key), "Missing xdg toplevel trace: " + key)
        require(not re.search(r"\.qml:\d+:", lab.log(key)), "QML warning: " + key)
    print("PASS", len(lab.clients), "xdg-shell clients, no QML warnings")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("directory", type=Path)
    parser.add_argument("--gtk", action="store_true")
    parser.add_argument("--pixels", action="store_true")
    parser.add_argument("--focus", action="store_true")
    opts = parser.parse_args()
    if (not os.environ.get("TANDEM_PRIVATE_LAB")
            or opts.directory / "run" != Path(os.environ["XDG_RUNTIME_DIR"])
            or os.environ.get("WLR_BACKENDS") != "headless"):
        raise SystemExit("Start with check.sh")
    lab = Lab(opts.directory)
    try:
        exercise(lab, opts.gtk, opts.pixels)
        if opts.focus:
            import verify_focus
            verify_focus.run(lab)
    except Exception:
        for key in lab.clients:
            lines = lab.log(key).splitlines()
            hints = [s for s in lines if re.search(r"LAB|\.qml:|decoration_v1.+configure", s)]
            print(key, *(hints or lines)[-10:], sep="\n", file=sys.stderr)
        raise
    finally:
        lab.close()
