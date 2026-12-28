"""Launch foot twice on lab-lock's private SDDM guest. No shell input.

TANDEM_QA_WORKSPACES=1 exercises the installed Sway shortcuts as well.
"""

import json
import os
import re
import time


# Run independently through the guest agent as tandem. Never send a command
# to the terminal, inspect its contents, or return titles from the Sway tree.
PROBE = r"""
import json,os,subprocess
from pathlib import Path
if (os.geteuid()==0 or Path.home()!=Path("/home/tandem") or os.listdir("/sys/class/net")!=["lo"]
        or not os.access("/usr/bin/foot",os.X_OK)):
    raise SystemExit("Expected offline tandem login with foot")
tree=json.loads(subprocess.check_output(["/usr/bin/swaymsg","-r","-t","get_tree"],timeout=4))
result={}
def visit(node,workspace=None):
    if node["type"]=="workspace":
        workspace=node
    pid=node.get("pid")
    if pid and workspace and node["type"] in ("con","floating_con"):
        try:
            exe=os.readlink(f"/proc/{pid}/exe")
        except FileNotFoundError:
            return
        kind={"/opt/tandem/tandem-os":"desktop","/usr/bin/foot":"foot"}.get(exe)
        if kind:
            if kind in result:
                raise SystemExit("Duplicate guest surface")
            if kind=="foot" and node.get("app_id")!="org.tandem.Terminal":
                raise SystemExit("Unexpected terminal app id")
            result[kind]=dict(pid=pid, con=node["id"], workspace=workspace["id"],
                              focused=bool(node["visible"] and node["focused"]),
                              full=node["fullscreen_mode"], terminal=workspace["name"]=="tandem-terminal")
    for child in node.get("nodes",[])+node.get("floating_nodes",[]):
        visit(child,workspace)
visit(tree)
print(json.dumps(result))
"""


# Only report binding availability from the installed guest configuration.
SHORTCUTS = r"""
from pathlib import Path
import re
config=Path("/opt/tandem/session/sway.conf").read_text()
keys=re.findall(r"(?im)^[ \t]*bindsym(?:[ \t]+--\S+)*[ \t]+Ctrl\+Mod1\+(home|end|f)[ \t]+",config)
if keys and sorted(k.lower() for k in keys)!=["end","f","home"]:
    raise SystemExit("Incomplete workspace bindings")
print("current" if keys else "legacy")
"""


def check_shortcuts(vm, frame, save, chord, inspect, wait, app, shown, hidden, rendered):
    """Shared by the isolated Firefox and foot fixtures after their PgUp/PgDn round trip."""
    rc, result, _ = vm["execute"](["/usr/bin/python3", "-IBc", SHORTCUTS])
    if rc or result.strip() not in (b"current", b"legacy"):
        raise RuntimeError("Missing session config or incomplete Ctrl+Alt+F/Home/End bindings")
    if result.strip() == b"legacy":
        print("Legacy session without Ctrl+Alt+F/Home/End, retained PgUp/PgDn checks", flush=True)
        return
    mode = shown[app]["full"]
    if mode not in (0, 1):
        raise RuntimeError("Expected a workspace-local fullscreen mode")
    toggled = {**shown, app: dict(shown[app], full=1-mode)}
    away = {**hidden, app: dict(hidden[app], full=1-mode)}

    # Compare whole snapshots, including PIDs, container/workspace IDs, both
    # focus and fullscreen states, and (for Firefox) the synthetic page.
    def press(key, before, after, label):
        if inspect() != before:
            raise RuntimeError("Unexpected surface before Ctrl+Alt+" + key)
        chord("ctrl", "alt", key)
        wait(inspect, lambda s: s == after, label)
        pixels = wait(frame, lambda p: rendered(p) == after[app]["focused"], label + " frame")
        if inspect() != after:
            raise RuntimeError("Unexpected surface after Ctrl+Alt+" + key)
        save(app + "-" + label, pixels)

    press("f", shown, toggled, "toggle-fullscreen")
    press("home", toggled, away, "home-desktop")
    # The same binding must leave the desktop fullscreen. Do not forward F to
    # an unverified surface or issue another shortcut after a focus change.
    if inspect() != away:
        raise RuntimeError("Desktop lost focus before fullscreen check")
    chord("ctrl", "alt", "f")
    time.sleep(.35)
    press("end", away, toggled, "end-external")
    press("f", toggled, shown, "restore-fullscreen")
    print("PASS", app, "Ctrl+Alt+F", mode, "→", 1-mode, "→", mode,
          "Home/End preserved focus, desktop fullscreen and window identities", flush=True)


def icon(pixels, cx, cy, size):
    # TerminalIcon.qml has a blue-grey rounded square and a bright >_ glyph.
    # Allow for scaling and JPEG. Never click by location alone.
    blue = ink = 0
    radius = size * 2 // 5
    for y in range(cy-radius, cy+radius):
        for x in range(cx-radius, cx+radius):
            i = 3*(1440*y+x)
            r, g, b = pixels[i:i+3]
            blue += r < 78 and 20 < g < 100 and 40 < b < 122 and b-r > 17
            ink += r > 145 and g > 168 and b > 159
    return blue > 2*radius*radius and ink >= size//3


def terminal_frame(pixels):
    # A configured, full-screen foot window covers the wallpaper and panel.
    sample = [3*(1440*y+x) for x in range(60, 1400, 90) for y in range(180, 880, 80)]
    return sum(max(pixels[i:i+3]) < 100 for i in sample) > len(sample)*.94


def exercise(vm, frame, save, click, chord):
    state = vm.get("state")
    if not (vm.get("action") == "qa-lock-only" and os.environ.get("TANDEM_VM_LOGIN") == "sddm"
            and os.environ.get("TANDEM_VM_NETWORK") == "none"
            and os.environ.get("TANDEM_QA_DESKTOP") == "terminal"
            and re.fullmatch(r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}", str(state))
            and os.environ.get("TANDEM_VM_STATE_DIR") == str(state) and state.resolve() == state
            and (state/"path").read_text() == str(state/"run")+"\n"):
        raise RuntimeError("Expected lab-lock's disposable offline SDDM fixture")

    def inspect():
        rc, out, _ = vm["execute"](["/usr/bin/python3", "-IBc", PROBE])
        if rc:
            raise RuntimeError("Could not verify offline guest or Sway surfaces")
        return json.loads(out)

    def until(read, accepts, label):
        deadline = time.monotonic()+10
        while time.monotonic() < deadline:
            value = read()
            if accepts(value):
                return value
            time.sleep(.15)
        raise RuntimeError("Missing "+label)

    original = inspect()
    desktop = original.get("desktop")
    if (not desktop or not desktop["focused"] or not desktop["full"] or desktop["terminal"]
            or "foot" in original or len(frame()) != 1440*900*3):
        raise RuntimeError("Expected a clean 1440x900 fullscreen Tandem desktop")

    def focused(surfaces):
        term = surfaces.get("foot")
        return (surfaces.get("desktop") == dict(desktop, focused=False) and term
                and term["terminal"] and term["focused"] and term["full"]
                and term["workspace"] != desktop["workspace"])

    # On the fresh profile the fifth application is the first icon in row
    # two of the launcher and the fifth visible result in an empty Ctrl+K.
    # No text or Enter is sent, even during delayed workspace switches.
    for name, keys, x, y, size in (("launcher", ("alt","l"), 508,436,58),
                                   ("search", ("ctrl","k"), 464,469,34)):
        if inspect() != original:
            raise RuntimeError("Original desktop lost focus")
        chord(*keys)
        pixels = until(frame, lambda p: icon(p,x,y,size), name+" terminal icon")
        save("terminal-"+name+"-entry", pixels)
        if inspect() != original:
            raise RuntimeError("Desktop changed before launch")
        click(x, y)
        opened = until(inspect, focused, "focused foot on its own workspace")
        until(frame, terminal_frame, "full-screen terminal frame")
        time.sleep(.65)
        save("terminal-"+name+"-foot", frame())
        if os.environ.get("TANDEM_QA_WORKSPACES")=="1":
            if inspect() != opened:
                raise RuntimeError("Terminal lost focus before workspace switch")
            chord("ctrl","alt","pgup")
            hidden = dict(original,foot=dict(opened["foot"],focused=False))
            until(inspect,lambda s:s==hidden,"original desktop while terminal stays open")
            save("terminal-"+name+"-switch",until(frame,lambda p:not terminal_frame(p),"desktop"))
            chord("ctrl","alt","pgdn")
            until(inspect,lambda s:s==opened,"same terminal after returning")
            until(frame,terminal_frame,"same terminal frame")
            print("PASS workspace switch preserved terminal and desktop PIDs", flush=True)
            if name == "launcher":
                check_shortcuts(vm, frame, save, chord, inspect, until, "foot", opened, hidden, terminal_frame)
        if inspect() != opened:
            raise RuntimeError("Terminal lost focus before Ctrl+D")
        chord("ctrl", "d")
        until(inspect, lambda s: s == original, "original desktop and workspace after Ctrl+D")
        back = until(frame, lambda p: not terminal_frame(p) and not icon(p,x,y,size), "desktop frame")
        save("terminal-"+name+"-back", back)
        print("PASS", name, "→ /usr/bin/foot focused on tandem-terminal → Ctrl+D → original desktop",
              desktop["pid"], "workspace", desktop["workspace"], flush=True)
