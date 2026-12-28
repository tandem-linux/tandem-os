"""Exercise production local opt-in with compositor input, never the inspector."""
import contextlib
import json
import os
from pathlib import Path
import select
import socket
import struct
import subprocess as sp
import time
import sys
import shutil
from private_record import Recorder

from headless_pointer import connect_pointer

assert __debug__ and os.environ["TANDEM_WINDOW_TEST"] == "isolated"
assert os.environ["DBUS_SESSION_BUS_ADDRESS"] == os.environ["DBUS_SYSTEM_BUS_ADDRESS"]
runtime = Path(os.environ["XDG_RUNTIME_DIR"])
assert runtime.parent.name.startswith("td-win.") and runtime.parent.parent == Path("/tmp")
app = Path(os.environ["TANDEM_DESKTOP_DIR"])
command = [app / "tools/tandem-agent", "--current"]
target = "org.tandem.Windows"
# Center of the Agent controls below Appearance and Date & Time on
# the isolated 1440x810 desktop, with no account or wired network row.
AGENT_ROW_Y = 428


def session(name):
    sp.run(["dbus-send", "--session", "--print-reply", "--dest=org.freedesktop.login1",
            "/session", "org.tandem.Test.SetState", "string:" + name],
           check=True, stdout=sp.DEVNULL, timeout=4)
    time.sleep(.55)


def click(x, y):
    pointer.click(x, y)
    time.sleep(.78 if local_test and movie else .4)


def wait_for_frame(desktop):
    # A cold Mesa shader cache may leave the output black for several
    # seconds. Wait for a mapped surface and painted pixels before input.
    swaysock, = runtime.glob("sway-ipc.*.sock")
    deadline = time.monotonic()+15
    while desktop.poll() is None and time.monotonic()<deadline:
        tree=json.loads(sp.check_output(["swaymsg","-s",swaysock,"-rt","get_tree"],timeout=3))
        def mapped(item):
            return item.get("pid")==desktop.pid or any(mapped(c) for c in item["nodes"]+item["floating_nodes"])
        if mapped(tree):
            frame=sp.check_output(["grim","-t","ppm","-"],timeout=4)
            if len(set(frame[200::3073]))>12:
                return
        time.sleep(.15)
    raise AssertionError("No painted desktop")


def capture(tag):
    if dialog_test and movie and tag != "initial":
        print("FRAME", tag, round(time.monotonic()-recording_start, 3), flush=True)
    if os.environ.get("CAPTURE_DIR"):
        path = Path(os.environ["CAPTURE_DIR"]) / f"live-{tag}.png"
        if movie and tag in ("combined", "combined-preview", "album", "album-preview", "combined-restored"):
            time.sleep(.35)
        sp.run(["grim", path], check=True, timeout=5)
        if movie and tag in ("combined", "combined-preview", "album", "album-preview", "combined-restored"):
            time.sleep(1.1)


def closed():
    assert sp.run(command, stdin=sp.DEVNULL, capture_output=True, timeout=3).returncode != 0
    for _ in range(60):
        if not list(runtime.glob("ta-*")):
            return
        time.sleep(.05)
    raise AssertionError("Live grant was not removed")


def rpc(proc, serial, method, **fields):
    packet = dict(jsonrpc="2.0", method=method, params=fields)
    if serial is not None:
        packet["id"] = serial
    proc.stdin.write(json.dumps(packet).encode() + b"\n")


def response(proc, serial):
    while True:
        assert select.select([proc.stdout], [], [], 7)[0], "MCP stalled"
        line = proc.stdout.readline()
        assert line, "MCP exited"
        packet = json.loads(line)
        if packet.get("id") == serial:
            return packet


def action(proc, serial, name, **args):
    rpc(proc, serial, "tools/call", name="call_action",
        arguments=dict(app_id=target, action_id=name, args=args))


def context(proc, serial):
    action(proc, serial, "get_context")
    reply = response(proc, serial)
    state = reply["result"]["structuredContent"]
    assert "options" not in state and "receipt" not in state
    return state


def check_options(client, serial, before, phase, albums=None):
    # Compare with an ordinary read both before and after the optional projection.
    action(client, serial, "get_options")
    packet = response(client, serial)
    if phase == "read_only":
        assert "error" in packet or packet["result"].get("isError")
        assert context(client, serial+1) == before
        return
    snapshot = packet["result"]["structuredContent"]
    options = snapshot.pop("options")
    assert snapshot == before and context(client, serial + 1) == before
    assert before["undo_available"] == (phase in ("undo_only", "unavailable"))
    expected = {"phase", "layouts", "splits"}
    if albums is not None:
        expected.add("albums")
        assert options["albums"] == [{"split_notes": flag} for flag in albums]
    assert set(options) == expected and options["phase"] == phase
    assert all("pair" not in row for row in options["layouts"])
    assert all("pair" in row for row in options["splits"])
    layouts = options["layouts"] + options["splits"]
    assert isinstance(layouts, list)
    if phase in ("undo_only", "unavailable"):
        assert layouts == []
        return
    visible = {w["app"] for w in before["windows"]}
    assert layouts
    for proposal in layouts:
        assert set(proposal) in ({"app", "layout"}, {"app", "layout", "pair"})
        assert proposal["app"] in visible and proposal["layout"] in ("free", "max", "left", "right")
        assert before["active"] in (proposal["app"], proposal.get("pair"))
        if "pair" in proposal:
            assert proposal["layout"] == "left" and proposal["pair"] in visible - {proposal["app"]}
    if before["active"] == "settings":
        assert {"app": "settings", "layout": "max"} in layouts


def check_discovery(client, state, write, photos):
    rpc(client, 100, "tools/call", name="list_actions", arguments={"app_id": target})
    actions = response(client, 100)["result"]["structuredContent"]["actions"]
    expected = {"get_context": "read"}
    if write:
        expected.update(request_layout="write", request_undo="write", get_options="read")
    else:
        assert "Read-only" in state["guide"] and "request_" not in state["guide"]
    if photos:
        expected["request_album"] = "write"
    assert len(actions) == len(expected) and {a["id"]: a["effect"] for a in actions} == expected
    # The new read takes no inputs, including paths or authorization flags.
    action(client, 101, "get_options", approve=True)
    invalid = response(client, 101)
    assert "error" in invalid or invalid["result"].get("isError") is True
    check_options(client, 102, state, "ready" if write else "read_only", [] if photos else None)


def initialize(client):
    rpc(client, 1, "initialize", protocolVersion="2025-06-18", capabilities={},
        clientInfo={"name": "live-test", "version": "1"})


# Fixed synthetic phrases for the private Qt input test. Nothing is pasted
# from the host and the model sees exactly what the user-visible field sent.
DIALOG = ("常用应用推荐", "现在都开了哪些窗口？", "用选中的照片建个相册，再把文件和手记并排显示")


def private_keyboard(pointer, *, dialog=False, spaces=False):
    # Keep the virtual keyboard attached for the whole test. A hotplug during
    # approval could itself change desktop focus and mask a missing shortcut.
    # connect_pointer() has already verified this exact private Sway instance.
    address = pointer.socket.getpeername()
    assert Path(address).parent == runtime and os.environ["WLR_BACKENDS"] == "headless"
    keyboard = socket.socket(socket.AF_UNIX)
    keyboard.settimeout(3)
    keyboard.connect(address)

    def send(obj, opcode, payload, fd=None):
        packet = struct.pack("IHH", obj, opcode, len(payload)+8) + payload
        if fd is None:
            keyboard.sendall(packet)
        else:
            assert socket.send_fds(keyboard, [packet], [fd]) == len(packet)

    send(1, 1, struct.pack("I", 2))  # wl_display.get_registry
    send(1, 0, struct.pack("I", 3))  # wl_display.sync
    bindings = {b"wl_seat\0": 4, b"zwp_virtual_keyboard_manager_v1\0": 5}
    pending = {}
    with keyboard.makefile("rb") as wire:
        while True:
            obj, opcode, size = struct.unpack("IHH", wire.read(8))
            data = wire.read(size-8)
            if obj == 3:
                break
            if obj == 2 and opcode == 0:
                length, = struct.unpack("I", data[4:8])
                target_id = bindings.pop(data[8:8+length], None)
                if target_id:
                    pending[target_id] = data[:-4] + struct.pack("II", 1, target_id)
    assert not bindings, "Private compositor lacks a seat or virtual keyboard"
    for target_id in sorted(pending):
        send(2, 0, pending[target_id])
    send(5, 0, struct.pack("II", 4, 6))  # create_virtual_keyboard(seat, id)
    keys = {}
    override = b""
    if dialog:
        # Map a fixed set of Unicode keysyms in the private compositor only.
        slots = [(f"{row}{i+1:02d}", base+i)
                 for row, base, count in (("AE",2,12),("AD",16,12),("AC",30,11),("AB",44,10))
                 for i in range(count)]
        chars = sorted(set(''.join(DIALOG)))
        assert len(chars) <= len(slots)
        for char, (name, code) in zip(chars, slots):
            keys[char] = code
            override += f' replace key <{name}> {{ [ U{ord(char):04X} ] }};'.encode('ascii')
    keymap = (b'xkb_keymap { xkb_keycodes { include "evdev" }; xkb_types { include "complete" }; '
              b'xkb_compatibility { include "complete" }; xkb_symbols { include "pc+us"' + override + b' }; };\0')
    with os.fdopen(os.memfd_create("test-keymap"), "wb") as key:
        key.write(keymap)
        key.flush()
        send(6, 0, struct.pack("II", 1, len(keymap)), key.fileno())

    if dialog:
        def enter(sentence):
            assert sentence in DIALOG
            for char in sentence:
                for pressed in (1, 0):
                    send(6, 1, struct.pack("III", int(time.monotonic()*1000) % 2**32,
                                           keys[char], pressed))
                    time.sleep(.046 if movie else .025)
            time.sleep(.45)
        return keyboard, enter

    def shortcut(code, modifiers):
        send(6, 2, struct.pack("IIII", modifiers, 0, 0, 0))
        for pressed in (1, 0):
            send(6, 1, struct.pack("III", int(time.monotonic()*1000) % 2**32, code, pressed))
            time.sleep(.06)
        send(6, 2, struct.pack("IIII", 0, 0, 0, 0))

    if spaces:
        def space_key(name):
            # F3 and Ctrl+Alt+arrows, consumed by the desktop inside Sway.
            shortcut(*{"overview": (61, 0), "right": (106, 12), "left": (105, 12)}[name])
            time.sleep(.45)
        return keyboard, space_key
    return keyboard, lambda: shortcut(38, 4 | 8)  # Ctrl+Alt+L


def lock_guard(lock_shortcut):
    # Login1 remains active and unlocked. No locker is available and no
    # workspace change or fake lock notification can revoke access for us.
    click(506, AGENT_ROW_Y)
    time.sleep(1)
    with sp.Popen(command, stdin=sp.PIPE, stdout=sp.PIPE, bufsize=0) as client:
        initialize(client)
        assert not select.select([client.stdout], [], [], 1)[0]
        lock_shortcut()
        client.wait(timeout=5)
        assert not client.stdout.read()
    closed()
    print("PASS lock shortcut cancels pairing before MCP initialization", flush=True)

    with connect(True) as (client, before):
        action(client, 4, "request_layout", app="settings", layout="max", revision=before["revision"])
        assert not select.select([client.stdout], [], [], .9)[0]
        lock_shortcut()
        client.wait(timeout=5)
        assert b'"applied"' not in client.stdout.read()
    click(862, 145)  # A delayed click where the approval used to be must do nothing.
    closed()
    with connect(False) as (client, after):
        assert after["windows"] == before["windows"] and not after["undo_available"]
        assert after["revision"] != before["revision"]
        lock_shortcut()
        client.wait(timeout=5)
    print("PASS Ctrl+Alt+L without locker revokes a pending layout and a read-only host, no late apply", flush=True)


def session_class_guard():
    # Start on a greeter. Keep the same Wayland surface, Active=true,
    # Remote=false and LockedHint=false throughout all of these cases.
    for mode in ("class-greeter", "class-lock-screen", "class-user-incomplete",
                 "class-unknown", "class-missing", "class-invalid-type"):
        if mode != "class-greeter":
            session(mode)
        for x in (506, 618, 750):  # read, layout, layout with album
            click(x, AGENT_ROW_Y)
            assert not list(runtime.glob("ta-*")), (mode, x, "unexpected grant")
        closed()
    print("PASS greeter, lock-screen, incomplete, unknown, missing and non-string Class cannot pair", flush=True)

    session("active")
    closed()  # no delayed activation from one of the denied clicks
    with connect(True) as (client, before):
        assert before["windows"] == [{"app": "settings", "layout": "free"}]
        action(client, 4, "request_layout", app="settings", layout="max", revision=before["revision"])
        assert not select.select([client.stdout], [], [], .9)[0]
        # The only invalidated login1 property is Class.
        session("class-greeter")
        client.wait(timeout=5)
        assert b'"applied"' not in client.stdout.read()
    click(618, AGENT_ROW_Y)
    assert not list(runtime.glob("ta-*")), "reopened while still a greeter"
    closed()
    session("active")
    click(862, 145)  # delayed approval of the old request
    closed()
    with connect(False) as (client, after):
        assert after["windows"] == before["windows"] and not after["undo_available"]
        assert after["revision"] != before["revision"]
    print("PASS Class-only change revokes a pending layout, user return requires fresh pairing, no late apply", flush=True)
    # Verify the allowlist in both directions. A prefix match on user-*
    # would admit the incomplete session above, while equality with only
    # "user" would bar other completed local logins.
    for mode in ("class-user-early", "class-user-light", "class-user-early-light"):
        session(mode)
        closed()
        with connect(False) as (_, state):
            assert state["windows"] == before["windows"] and not state["undo_available"]
    print("PASS three additional completed user classes each required fresh read-only approval", flush=True)


def wait_for_grant_buttons(pairing=False):
    # Settings paints asynchronously. After a disconnect the directory can
    # also disappear before Qt processes child exit and refreshes login1.
    # Sample above the text on the blue pairing button, or the unhovered
    # photo button beside the panel. Disabled buttons are half opaque.
    x = 540 if pairing else 704
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        raw = sp.check_output(["grim", "-g", f"{x},{AGENT_ROW_Y - 11} 128x1", "-t", "ppm", "-"], timeout=4)
        header, size, depth, row = raw.split(b"\n", 3)
        assert (header, size, depth, len(row)) == (b"P6", b"128 1", b"255", 384)
        enabled = row[2]-row[0] >= 36 if pairing else abs(row[0]-row[-3]) >= 14
        if row[:240] == row[:3]*80 and enabled:
            return
        time.sleep(.08)
    raise AssertionError("No active pairing prompt" if pairing else "Settings did not enable Agent access")


def click_grant(x):
    if sys.argv[1:] == ["live"] and not session_class_test:
        wait_for_grant_buttons()
    click(x, AGENT_ROW_Y)


def pairing_guard():
    # A waiting client can start before Settings is opened. Its kernel PID
    # matches stderr. The MCP protocol has no route to the local allow pipe.
    with sp.Popen([*command, "--wait"], stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.PIPE, bufsize=0) as client:
        assert select.select([client.stderr], [], [], 4)[0]
        assert client.stderr.readline().startswith(f"tandem-agent PID {client.pid} ".encode())
        click_grant(506)
        initialize(client)
        client.stdin.write(f"allow {client.pid}\n".encode())
        assert not select.select([client.stdout], [], [], 1.65)[0]
        wait_for_grant_buttons(pairing=True)
        capture("pair-deny")
        click(490, AGENT_ROW_Y)
        client.wait(timeout=4)
        assert not client.stdout.read()
    closed()
    # Disconnecting/locking before permission must also close the grant.
    for event in ("exit", "lock"):
        click_grant(506)
        time.sleep(1)
        with sp.Popen(command, stdin=sp.PIPE, stdout=sp.PIPE, bufsize=0) as client:
            initialize(client)
            assert not select.select([client.stdout], [], [], .9)[0]
            if event=="exit":
                client.terminate()
            else:
                session("locked")
            client.wait(timeout=5)
            assert not client.stdout.read()
            session("active")
        closed()
    # A client may leave its connection open in a child process. Its file
    # descriptor must not keep a grant alive after the original peer exits.
    click_grant(506)
    time.sleep(1)
    with contextlib.ExitStack() as cleanup:
        parent, child = socket.socketpair()
        cleanup.enter_context(parent)
        cleanup.enter_context(child)
        parent.settimeout(4)
        with sp.Popen([sys.executable,"-IB","-c",
                       "import os,runpy,socket,sys; agent=runpy.run_path(sys.argv[1]); "
                       "a=socket.socket(socket.AF_UNIX); a.connect(agent['endpoint'](agent['display']()[1])); "
                       "socket.send_fds(socket.socket(fileno=int(sys.argv[2])),[b'1'],[a.fileno()]); os.read(0,1)",
                       command[0],str(child.fileno())],pass_fds=(child.fileno(),),stdin=sp.PIPE) as owner:
            child.close()
            _, fds, _, _ = socket.recv_fds(parent,1,1)
            link = cleanup.enter_context(socket.socket(fileno=fds[0]))
            time.sleep(1)
            wait_for_grant_buttons(pairing=True)
            click(612, AGENT_ROW_Y)
            link.settimeout(4)
            link.sendall(b'{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}\n')
            assert b"serverInfo" in cleanup.enter_context(link.makefile("rb")).readline(16384)
            owner.stdin.close()
            assert owner.wait(timeout=4)==0
            assert link.recv(1)==b""
        closed()
    print("PASS connection owner exited, retained descriptor cannot keep access",flush=True)
    print("PASS opt-in, pre-arm, no MCP before local approval, forged ack, rejection, caller exit, lock",flush=True)


@contextlib.contextmanager
def connect(write, photos=False):
    click_grant(750 if photos else 618 if write else 506)
    time.sleep(1.1)
    capture("waiting")
    # A stdio caller cannot add rights, even when a connection is available.
    assert sp.run([*command, "--allow-layout"], stdin=sp.DEVNULL,
                  capture_output=True, timeout=4).returncode != 0
    with sp.Popen(command, stdin=sp.PIPE, stdout=sp.PIPE, bufsize=0) as client:
        try:
            initialize(client)
            # Includes the local 650 ms guard AFTER Qt sees the new PID.
            assert not select.select([client.stdout], [], [], 1.55)[0]
            capture("pair")
            click(612, AGENT_ROW_Y)
            assert "result" in response(client, 1)
            rpc(client, None, "notifications/initialized")
            rpc(client, 2, "tools/list")
            tools = response(client, 2)["result"]["tools"]
            helper = next(t for t in tools if t["name"] == "call_action")
            assert helper["annotations"]["readOnlyHint"] != write
            assert sp.run(command, stdin=sp.DEVNULL, capture_output=True, timeout=3).returncode != 0
            state = context(client, 3)
            assert state["active"] == "settings" and not state["undo_available"]
            assert "title" not in json.dumps(state) and str(runtime) not in json.dumps(state)
            assert ("photo_count" in state) == photos
            if not lock_test:
                check_discovery(client, state, write, photos)
            yield client, state
        finally:
            if client.poll() is None:
                client.stdin.close()
                client.wait(timeout=4)
    closed()


def assistant_entry_guard():
    """A paired external host excludes all local assistant entry points."""
    from headless_pointer import private_key_events
    assert all(os.getenv("TANDEM_AGENT_"+key) for key in ("MODEL_DIR","NODE","PYTHON"))

    def prompt():
        raw=sp.check_output(["grim","-g","476,115 475x135","-t","ppm","-"],timeout=5)
        data=raw.split(b"\n",3)[3]
        assert len(data)==475*135*3
        return data

    def difference(a,b):
        return sum(abs(x-y)>12 for x,y in zip(a,b))/len(a)

    with contextlib.ExitStack() as stack:
        key=private_key_events(stack,pointer)
        base=prompt()
        key(5,37)  # Ctrl+Shift+K
        shown=prompt()
        assert difference(shown,base)>.055, "assistant not configured"
        key(0,1)
        assert difference(prompt(),base)<.025
        with connect(False) as (client,initial):
            before=prompt()
            key(5,37)
            assert difference(before,prompt())<.025
            click(64,18)
            click(107,174)  # disabled fourth item
            assert difference(before,prompt())<.025
            key(0,1)
            current=context(client,21)
            assert current["active"]==initial["active"]=="settings" and not current["undo_available"]
            assert current["windows"]==initial["windows"] and "photo_count" not in current
        time.sleep(.4)
        key(5,37)
        assert difference(prompt(),shown)<.025
        key(0,1)
        assert difference(prompt(),base)<.025
    print("PASS assistant hidden during external read-only grant, keyboard and menu inactive, access restored on disconnect",flush=True)


def display_guard():
    """Reconfigure only this test compositor. Keep the desktop size unchanged."""
    sock, = runtime.glob("sway-ipc.*.sock")

    def ipc(verb, *args):
        return json.loads(sp.check_output(["swaymsg", "-s", sock, "-rt", verb, *args], timeout=4))

    def focused_id():
        def walk(node):
            if node.get("focused"):
                yield node
            for child in node["nodes"] + node["floating_nodes"]:
                yield from walk(child)
        node, = walk(ipc("get_tree"))
        assert node.get("pid") == desktop.pid
        assert node["rect"]["width"] == 1440 and node["rect"]["height"] == 810
        return node["id"]

    def change(scale):
        mode = {1:"1440x810", 1.5:"2160x1215", 2:"2880x1620"}[scale]
        result = ipc("command", f"output HEADLESS-1 mode {mode} scale {scale}")
        assert result and all(reply["success"] for reply in result)
        output, = ipc("get_outputs")
        assert output["scale"] == scale and output["name"] == "HEADLESS-1"
        assert (output["rect"]["width"],output["rect"]["height"]) == (1440,810)
        time.sleep(.35)
        assert focused_id() == original

    original = focused_id()
    with connect(True) as (client, state):
        action(client, 4, "request_layout", app="settings", layout="max", revision=state["revision"])
        time.sleep(.7)
        assert client.poll() is None and not select.select([client.stdout], [], [], 0)[0]
        change(1.5)
        change(1)
        client.wait(timeout=4)
        click(862,145)  # delayed approval aimed at the old card
    print("PASS pending proposal revoked across output round trip at constant logical size and focus",flush=True)
    change(1.5)
    with connect(False) as (client, state):
        assert state["windows"] == [{"app":"settings","layout":"free"}]
        # Both outputs use wl_output.scale=2 for the Qt 5 buffer. Only
        # the native mode reveals the physical-size transition here.
        change(2)
        client.wait(timeout=4)
    print("PASS read-only grant revoked at constant Qt buffer scale and window bounds",flush=True)
    change(1)
    with connect(True) as (client, state):
        assert state["windows"] == [{"app":"settings","layout":"free"}]
        assert state["undo_available"] is False
    print("PASS fresh connection, unchanged settings, no delayed approval or old undo",flush=True)

    with connect(True, photos=True) as (client, unused):
        click(490,743)
        click(306,18)
        click(341,65)
        chosen = context(client, 4)
        assert chosen["photo_count"] == 2 and not chosen["album_visible"]
        action(client, 5, "request_album", revision=chosen["revision"], split_notes=False)
        time.sleep(.9)
        click(862,145)
        assert response(client,5)["result"]["structuredContent"]["status"] == "applied"
        applied = context(client,6)
        assert applied["album_visible"] and applied["undo_available"]
        capture("before-output")
        assert all(reply["success"] for reply in ipc("command", "create_output"))
        assert {o["name"] for o in ipc("get_outputs") if o["active"]} == {"HEADLESS-1","HEADLESS-2"}
        client.wait(timeout=5)
        assert focused_id() == original
        assert all(reply["success"] for reply in ipc("command", "output HEADLESS-2 disable"))
        time.sleep(.6)
        assert [o["name"] for o in ipc("get_outputs") if o["active"]] == ["HEADLESS-1"]
        capture("after-output")
    click(740,743)
    with connect(True, photos=True) as (client, fresh):
        assert not fresh["album_visible"] and not fresh["undo_available"]
        assert fresh["revision"] != applied["revision"]
    print("PASS virtual second output disconnected live album without loss of focus, no old card or undo on new grant",flush=True)


def fixture(method, *args):
    """Only test methods on the private login1 running on our throwaway bus."""
    assert method in ("SetPower", "HoldChecks", "ReleaseChecks")
    assert os.environ["DBUS_SESSION_BUS_ADDRESS"] == os.environ["DBUS_SYSTEM_BUS_ADDRESS"]
    return sp.check_output(["dbus-send", "--session", "--print-reply",
        "--dest=org.freedesktop.login1", "/session", "org.tandem.Test." + method,
        *("string:" + a for a in args)], timeout=3, text=True)


def power_guard(mode):
    """Keep an active, unlocked Wayland user and the same focused Qt surface."""
    def marker(tag):
        if movie:
            print("FRAME",tag,round(time.monotonic()-recording_start,3),flush=True)
            time.sleep(.76)

    def change(value, settle=.55):
        fixture("SetPower", value)
        time.sleep(settle)

    def focus():
        sock, = runtime.glob("sway-ipc.*.sock")
        tree = json.loads(sp.check_output(["swaymsg", "-s", sock, "-rt", "get_tree"],timeout=4))
        def active(node):
            return (node.get("focused") and node.get("pid")==desktop.pid or
                    any(active(child) for child in node["nodes"] + node["floating_nodes"]))
        assert active(tree), "compositor focus changed"

    def denied(*xs):
        for x in xs:
            click(x, AGENT_ROW_Y)
            assert not list(runtime.glob("ta-*")), "pairing during power transition"
        closed()

    def ended(client, why):
        # Leave stdin open. Require a host-initiated disconnect and no apply.
        try:
            client.wait(timeout=3)
        except sp.TimeoutExpired:
            raise AssertionError(why+" retained the old MCP client") from None
        assert select.select([client.stdout], [], [], 2)[0]
        assert b'"applied"' not in client.stdout.read(), why
        focus()

    def card():
        rgb=sp.check_output(["grim","-g","1206,560 164x80","-t","ppm","-"],timeout=4)
        fmt,size,depth,data=rgb.split(b"\n",3)
        assert (fmt,size,depth,len(data))==(b"P6", b"164 80", b"255", 164*80*3)
        return data

    def difference(before):
        return round(sum(abs(a-b)>8 for a,b in zip(before,card()))/len(before),4)

    if mode in ("startup","all"):
        # No signal was delivered to this process. The initial snapshot alone
        # must gate all three pairing levels, even across a six-second refresh.
        denied(506,618,750)
        time.sleep(6.1)
        denied(506)
        for value in ("missing","invalid"):
            change(value,0)
            change("sleep-off")
            denied(618)
        change("normal",0)
        change("sleep-off")
        with connect(False) as (client,_):
            change("shutdown-on",0)
            ended(client,"shutdown")
        change("shutdown-off")
        closed()
        print("PASS idle session alone cannot override initial sleep, missing or non-boolean fields; shutdown ends read access",flush=True)

    if mode in ("review","all"):
        with connect(True) as (client,baseline):
            action(client,4,"request_layout",app="settings",layout="max",revision=baseline["revision"])
            assert not select.select([client.stdout],[],[],.9)[0]
            fixture("HoldChecks")
            try:
                pointer.click(862,145)
                time.sleep(.11)
                change("sleep-on",0)
                ended(client,"held approval")
                change("sleep-off")
            finally:
                count=int(fixture("ReleaseChecks").split()[-1])
            assert 1<=count<=8,"approval did not reach the delayed session check"
        time.sleep(.35)
        click(862,145)
        closed()
        with connect(True) as (client,after):
            assert after["windows"]==baseline["windows"] and after["revision"]!=baseline["revision"]
            action(client,4,"request_layout",app="settings",layout="max",revision=after["revision"])
            assert not select.select([client.stdout],[],[],.85)[0]
            # No signal, class change or focus loss. Only the fresh manager
            # read on approval (or a simultaneous refresh) can catch this.
            change("silent-sleep-on",0)
            pointer.click(862,145)
            ended(client,"silent sleep during approval")
        change("silent-sleep-off",0)
        change("sleep-off")
        with connect(False) as (client,state):
            assert state["windows"]==baseline["windows"]
            change("sleep-off",0)
            ended(client,"wake without a start signal")
        time.sleep(.45)
        print("PASS wake did not revive a held approval, silent sleep rejected on fresh read, isolated wake revoked the new reader",flush=True)

    if mode in ("album","all"):
        marker("settings")
        with connect(True,photos=True) as (client,_):
            marker("paired")
            click(490,743)
            click(306,18)
            click(341,65)
            selected=context(client,4)
            assert selected["active"]=="files" and selected["photo_count"]==2
            background=card()
            marker("selected")
            action(client,5,"request_album",revision=selected["revision"])
            time.sleep(.9)
            marker("approve")
            click(862,145)
            result=response(client,5)["result"]["structuredContent"]
            shown=context(client,6)
            assert result["status"]=="applied" and shown["album_visible"] and shown["undo_available"]
            focus()
            time.sleep(.4)
            visible=difference(background)
            assert visible>.1,visible
            marker("album")
            start=time.monotonic()
            if movie:
                print("FRAME signal",round(start-recording_start,3),flush=True)
            change("sleep-on",0)
            try:
                ended(client,"sleep")
            except AssertionError:
                # Keep evidence of the earlier regression before fixture
                # cleanup closes the client and removes the temporary card.
                print("FAIL sleep client alive",client.poll() is None,
                      "card delta",visible,difference(background),flush=True)
                marker("retained")
                raise
            elapsed=round((time.monotonic()-start)*1000)
            time.sleep(1.0 if movie else .65)
            removed=difference(background)
            assert removed<.01,removed
            marker("revoked")
        print("PASS sleep revoked paired album while Qt kept focus, client exit ms",elapsed,
              "card delta",visible,removed,flush=True)
        click(740,743)
        denied(506,618,750)
        marker("blocked")
        change("shutdown-on")
        change("sleep-off")
        # Even a subsequent idle snapshot cannot erase a latched shutdown.
        denied(750)
        if not movie:
            time.sleep(6.25)
            denied(506)
        change("shutdown-off")
        closed()
        marker("ready")
        with connect(True,photos=True) as (client,fresh):
            assert not fresh["album_visible"] and not fresh["undo_available"]
            assert fresh["revision"]!=result["revision"]
            action(client,4,"request_undo",revision=result["revision"],receipt=result["receipt"])
            denied_packet=response(client,4)
            assert "error" in denied_packet or denied_packet["result"].get("isError")
            marker("fresh")
        print("PASS overlapping shutdown blocked pairing across wake; explicit new pair refused old album receipt",flush=True)


def space_guard():
    """Change Tandem's internal space while the same Qt surface stays focused."""
    settings = Path(os.environ["XDG_CONFIG_HOME"]) / "tandem/desktop.ini"
    assert settings.parent.parent == runtime.parent / "config"
    sock, = runtime.glob("sway-ipc.*.sock")

    def at(index):
        deadline = time.monotonic() + 4
        while not settings.exists() or f"spaceIndex={index}" not in settings.read_text().splitlines():
            assert time.monotonic() < deadline, f"Tandem space {index} was not saved"
            time.sleep(.05)
        tree = json.loads(sp.check_output(["swaymsg", "-s", sock, "-rt", "get_tree"], timeout=4))

        def focused(node):
            return (node.get("focused") and node.get("pid") == desktop.pid or
                    any(focused(c) for c in node["nodes"] + node["floating_nodes"]))
        assert focused(tree), "Qt lost compositor focus during an internal switch"

    def card_area():
        # Same thumbnail crop as layout-restart.py. Only the disposable
        # compositor is sampled, and no screen contents go into the log.
        raw = sp.check_output(["grim", "-g", "1206,560 164x80", "-t", "ppm", "-"], timeout=4)
        header, size, depth, data = raw.split(b"\n", 3)
        assert (header, size, depth, len(data)) == (b"P6", b"164 80", b"255", 164 * 80 * 3)
        return data

    def changed(a, b):
        return sum(abs(x - y) > 8 for x, y in zip(a, b)) / len(a)

    space_key("overview")
    click(814, 114)  # Add the second desktop before any grant exists.
    space_key("overview")
    at(1)
    empty = card_area()
    space_key("left")
    at(0)

    def round_trip(client, label, before):
        assert client.poll() is None
        space_key("right")
        at(1)
        away = changed(empty, card_area())
        capture(label + "-away")
        # Keep stdin open. A client-side close would hide a missing revoke.
        try:
            client.wait(timeout=3)
            ended = True
        except sp.TimeoutExpired:
            ended = False  # Return to the original space to collect both observations.
        space_key("left")
        at(0)
        back = changed(before, card_area())
        capture(label + "-back")
        print(label, "changed fractions", round(away, 3), round(back, 3),
              "old client exited before return", ended, flush=True)
        assert ended and away < .01 and back < .01, "grant or temporary album survived a space change"
        while True:
            assert select.select([client.stdout], [], [], 2)[0], "missing EOF after revocation"
            line = client.stdout.readline()
            if not line:
                break
            notice = json.loads(line)
            assert (notice.get("jsonrpc") == "2.0" and set(notice) <= {"jsonrpc", "method", "params"}
                    and notice.get("method") == "notifications/tools/list_changed"
                    and notice.get("params") in (None, {})), "data after revocation"

    with connect(True, photos=True) as (client, _):
        click(490, 743)  # Files
        click(306, 18)
        click(341, 65)   # Select both synthetic photos
        selected = context(client, 4)
        assert selected["photo_count"] == 2 and not selected["album_visible"]
        before = card_area()
        action(client, 5, "request_album", revision=selected["revision"])
        time.sleep(.9)
        click(862, 145)
        applied = response(client, 5)["result"]["structuredContent"]
        state = context(client, 6)
        assert applied["status"] == "applied" and applied["revision"] == state["revision"]
        assert state["album_visible"] and state["undo_available"] and changed(before, card_area()) > .1
        capture("space-album-visible")
        round_trip(client, "space-album", before)

    click(740, 743)  # Back to Settings for a new grant.
    with connect(True, photos=True) as (client, fresh):
        assert not fresh["album_visible"] and not fresh["undo_available"]
        assert fresh["revision"] != applied["revision"]
        action(client, 4, "request_undo", revision=applied["revision"], receipt=applied["receipt"])
        denied = response(client, 4)
        assert "error" in denied or denied["result"].get("isError")
    print("PASS internal desktop switch removed the album and grant, old undo refused", flush=True)
    with connect(False) as (client, _):
        round_trip(client, "space-read-only", card_area())
    print("PASS internal desktop switch also ended read-only access", flush=True)


def album_takeover(case):
    def scene(label):
        if movie:
            print("FRAME",label,round(time.monotonic()-recording_start,3),flush=True)
            capture("takeover-"+label)
            time.sleep(.9)

    def pixels(geometry):
        raw = sp.check_output(["grim", "-g", geometry, "-t", "ppm", "-"], timeout=4)
        header, size, depth, data = raw.split(b"\n", 3)
        w, h = map(int, geometry.split()[1].split("x"))
        assert (header, size, depth, len(data)) == (b"P6", f"{w} {h}".encode(), b"255", w*h*3)
        return zip(data[::3], data[1::3], data[2::3])

    def prompt():
        # The blue button in WindowReview, away from the rounded corners.
        return sum(b > 130 and b-r > 65 and b-g > 30
                   for r, g, b in pixels("814,139 93x24")) > 1100

    def rejected(packet):
        assert "error" in packet or packet["result"].get("isError"), "undo unexpectedly succeeded"

    original = "1206,560 164x80"
    moved = "1206,370 164x60"
    click(740, 743)  # Settings
    with connect(True, photos=True) as (client, _):
        click(574, 743)  # Notes
        click(490, 743)  # Files
        click(306, 18)
        click(341, 65)  # Select both fixture photos
        selected = context(client, 4)
        assert selected["active"] == "files" and selected["photo_count"] == 2
        action(client, 5, "request_album", revision=selected["revision"], split_notes=True)
        time.sleep(.7)
        scene("proposal")
        click(862, 145)
        result = response(client, 5)["result"]["structuredContent"]
        pair = context(client, 6)
        assert result["status"] == "applied" and result["receipt"]
        assert pair["revision"] == result["revision"] and pair["album_visible"] and pair["undo_available"]
        modes = {w["app"]: w["layout"] for w in pair["windows"]}
        assert modes["files"] == "left" and modes["notes"] == "right"
        assert len(set(pixels(original))) > 500 and not prompt()
        scene("applied")
        undo = dict(revision=result["revision"], receipt=result["receipt"])
        if case != "local":
            action(client, 7, "request_undo", **undo)
            time.sleep(.7)
            assert prompt(), "first remote undo did not ask"
            scene("ask")

        if case == "decline":
            click(730, 145)
            rejected(response(client, 7))
            assert not prompt()
            kept = context(client, 8)
            for serial, revision in enumerate((undo["revision"], kept["revision"]), 9):
                action(client, serial, "request_undo", revision=revision, receipt=undo["receipt"])
                time.sleep(.7)
                if prompt():
                    capture("takeover-replay")
                    click(730, 145)
                    raise AssertionError("replayed remote undo opened another prompt")
                rejected(response(client, serial))
            assert kept["revision"] != undo["revision"] and kept["album_visible"]
            assert kept["windows"] == pair["windows"] and kept["undo_available"]
            check_options(client, 11, kept, "unavailable", [])
            scene("rejected")
            print("PASS decline rejected both receipt replays, local undo still available",flush=True)

        fixture("HoldChecks")
        try:
            pointer.click(*((862, 145) if case=="remote" else (772, 656)))
            time.sleep(.1)
            pointer.move(1270, 524)  # SessionAlbum title, above the image
            time.sleep(.05)
            pointer.press()
            try:
                for step in range(1, 9):
                    pointer.move(1270, 524 - 28*step)
                    time.sleep(.035)
            finally:
                pointer.release()
            time.sleep(.12)
            assert len(set(pixels(original))) < 100 and len(set(pixels(moved))) > 500, "card did not move"
        finally:
            released = fixture("ReleaseChecks")
        assert 1 <= int(released.split()[-1]) <= 8, "no login1 reply held"
        time.sleep(.55)
        reply = response(client, 7) if case == "remote" else None
        after = context(client, 13)
        capture("takeover-" + case)
        assert after["album_visible"] and after["windows"] == pair["windows"], "late undo replaced the user's split/album"
        assert len(set(pixels(moved))) > 500 and len(set(pixels(original))) < 100
        if case=="decline":
            assert after==kept and not prompt(), "stale local reply used the private receipt"
            scene("moved")
            # The native undo button must still work after a new user gesture.
            click(772, 656)
            restored = context(client, 14)
            assert not restored["album_visible"] and not restored["undo_available"]
            assert restored["windows"] == selected["windows"]
            check_options(client,15,restored,"ready",[False,True])
            scene("restored")
            print("PASS private drag cancelled a delayed local undo, fresh click restored both windows", flush=True)
            return
        assert not after["undo_available"] and after["revision"] != undo["revision"]
        if reply is not None:
            rejected(reply)
        check_options(client, 14, after, "ready", [])
        print("PASS", case, "undo cancelled by card drag during login1 check, album and split retained", flush=True)


@contextlib.contextmanager
def private_index():
    """A second local client can revoke a grant without touching the desktop focus."""
    sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "services/indexd"))
    try:
        from service_test import Client, running
    finally:
        sys.path.pop(0)
    home, cache, config = [runtime.parent / name for name in ("home", "cache", "config")]
    assert Path.home() == home and Path(os.environ["XDG_CACHE_HOME"]) == cache
    assert Path(os.environ["XDG_CONFIG_HOME"]) == config
    env = dict(HOME=str(home), XDG_CACHE_HOME=str(cache), XDG_CONFIG_HOME=str(config),
               XDG_RUNTIME_DIR=str(runtime), PATH="/usr/bin:/bin", LANG="C.UTF-8")
    qt = Path(os.getenv("TANDEM_QT_RUNTIME") or app / "runtime")
    if (qt / "lib").is_dir():
        env.update(LD_LIBRARY_PATH=str(qt / "lib"), QT_PLUGIN_PATH=str(qt / "plugins"))
    endpoint = runtime / "tandem/index.sock"
    endpoint.parent.mkdir(mode=0o700, exist_ok=True)
    hello = dict(op="hello", version=2, store=str(cache), config=str(config))
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(endpoint))
        endpoint.chmod(0o600)
        listener.listen()
        with running(app / "tandem-indexd", listener, env), Client(endpoint, hello) as client:
            assert not client.state["root"]
            client.apply(home)
            client.wait("refreshed")
            assert client.state["grantId"] and client.state["count"] == 2
            yield client


def indexed_album_flow(index):
    """Exercise the temporary MCP album, independent of the persisted widget."""
    def pixels(area):
        raw = sp.check_output(["grim", "-g", area, "-t", "ppm", "-"], timeout=4)
        header, size, depth, data = raw.split(b"\n", 3)
        w, h = map(int, area.split()[1].split("x"))
        assert (header, size, depth, len(data)) == (b"P6", f"{w} {h}".encode(), b"255", w*h*3)
        return data

    def changed(before, area):
        return sum(abs(x-y) > 12 for x, y in zip(before, pixels(area))) / len(before)

    def prompt():
        data = pixels("814,139 93x24")
        return sum(b > 130 and b-r > 65 and b-g > 30
                   for r, g, b in zip(data[::3], data[1::3], data[2::3])) > 1100

    def propose(client, recent):
        click(490, 743)  # Files
        click(255, 389 if recent else 353)  # 最近修改 (index) or 个人文件 (ordinary listing)
        click(306, 18)
        click(341, 65)  # Edit → Select all
        state = context(client, 4)
        assert state["active"] == "files" and state["photo_count"] == 2
        assert not state["album_visible"] and not state["undo_available"]
        assert all(v not in json.dumps(state) for v in ("private-", str(runtime), "base64"))
        action(client, 5, "request_album", revision=state["revision"])
        deadline = time.monotonic() + 4
        while not prompt():
            assert time.monotonic() < deadline and client.poll() is None, "album preview not shown"
            time.sleep(.1)
        assert not select.select([client.stdout], [], [], .1)[0]
        time.sleep(.5)

    def approve(client):
        click(862, 145)
        result = response(client, 5)["result"]["structuredContent"]
        shown = context(client, 6)
        assert result["status"] == "applied" and shown["revision"] == result["revision"]
        assert shown["album_visible"] and shown["undo_available"]
        return result

    def revoke(client, label):
        assert client.poll() is None
        old = index.state["grantId"]
        assert old
        # Keep stdio open. An ordinary client shutdown also hides the album.
        started=time.monotonic()
        index.apply("")
        assert not index.state["grantId"]
        try:
            client.wait(timeout=4)
        except sp.TimeoutExpired:
            capture("indexed-" + label + "-timeout")
            raise
        print("Revoked",label,"client exit ms",round((time.monotonic()-started)*1000),flush=True)
        assert b'"applied"' not in client.stdout.read(), "late approval after index revocation"
        time.sleep(.3)
        assert not prompt()
        capture("indexed-" + label + "-revoked")
        if movie:time.sleep(1.3)
        return old

    def regrant(old):
        index.apply(Path.home())
        index.wait("refreshed")
        assert index.state["grantId"] and index.state["grantId"] != old
        assert index.state["count"] == 2
        time.sleep(.45)
        closed()
        click(740, 743)  # Settings, for a fresh MCP grant

    # These crops are to the right of the file window. Its list is expected
    # to change during the test, but the wallpaper under the card is stable.
    original, moved = "1280,560 100x78", "1280,366 100x60"
    with connect(True, photos=True) as (client, _):
        propose(client, True)
        capture("indexed-before-confirmation")
        if movie:time.sleep(1.2)
        old = revoke(client, "pending")
        click(862, 145)  # Late click on the former approval button
        assert not prompt()
    regrant(old)
    with connect(True, photos=True) as (client, fresh):
        assert not fresh["album_visible"] and not fresh["undo_available"]
        print("PASS index revocation closed pending MCP preview, no late approval or replay", flush=True)
        propose(client, True)
        empty, destination = pixels(original), pixels(moved)
        result = approve(client)
        assert changed(empty, original) > .1
        if movie:time.sleep(1.0)
        pointer.move(1270, 524)
        time.sleep(.08)
        pointer.press()
        try:
            for step in range(1, 9):
                pointer.move(1270, 524 - 28*step)
                time.sleep(.045)
        finally:
            pointer.release()
        time.sleep(.25)
        dragged = context(client, 7)
        assert dragged["album_visible"] and not dragged["undo_available"]
        assert changed(empty, original) < .02 and changed(destination, moved) > .1
        capture("indexed-dragged")
        if movie:time.sleep(1.1)
        old = revoke(client, "dragged")
        assert changed(destination, moved) < .02, "revoked card still has visible pixels"
    regrant(old)
    with connect(True, photos=True) as (client, fresh):
        assert not fresh["album_visible"] and not fresh["undo_available"]
        assert fresh["revision"] != result["revision"] and changed(destination, moved) < .02
        action(client, 9, "request_undo", revision=result["revision"], receipt=result["receipt"])
        denied = response(client, 9)
        assert "error" in denied or denied["result"].get("isError")
        print("PASS index revocation removed dragged MCP album after receipt loss, regrant refused old undo", flush=True)

        # A fresh ordinary home-directory selection has no provenance in
        # either of these separate, empty index roots.
        other = runtime.parent / "other"
        other.mkdir(mode=0o700)
        index.apply(other)
        index.wait("refreshed")
        assert not index.state["count"]
        propose(client, False)
        index.apply("")
        time.sleep(.4)
        assert prompt() and client.poll() is None
        approve(client)
        index.apply(other)
        index.wait("refreshed")
        time.sleep(.4)
        assert context(client, 8)["album_visible"]
        index.apply("")
        time.sleep(.4)
        assert context(client, 10)["album_visible"]
        if movie:time.sleep(1.4)
    print("PASS unrelated index changes preserved ordinary manual selection, approval and MCP album", flush=True)


def album_flow():
    wait_for_grant_buttons()
    with connect(True, photos=True) as (client, before):
        assert not before["photo_count"]
        click(574, 743)  # Notes
        click(490, 743)  # Files
        capture("files")
        state = context(client, 4)
        assert state["active"] == "files" and state["photo_count"] == 0
        check_options(client, 110, state, "ready", [])

        def select_all(serial):
            click(306, 18)  # 文件 → 编辑
            capture("edit")
            click(341, 65)  # 全选
            capture("selected")
            state = context(client, serial)
            assert state["photo_count"] == 2 and not state["album_visible"], state
            assert all(name not in json.dumps(state) for name in ["private-", ".jpg", str(Path.home()), "base64"])
            return state

        selected = select_all(5)
        assert any(w["app"] == "notes" for w in selected["windows"])
        check_options(client, 112, selected, "ready", [False, True])
        action(client, 6, "request_album", revision=selected["revision"], paths=["arbitrary"])
        rejected = response(client, 6)
        assert "error" in rejected or rejected["result"].get("isError")
        action(client, 7, "request_album", revision=selected["revision"])
        time.sleep(.6)
        capture("album-preview")
        click(990, 525)  # deselect before the user agrees
        rejected = response(client, 7)
        assert "error" in rejected or rejected["result"].get("isError")
        assert not context(client, 8)["album_visible"]
        selected = select_all(9)
        action(client, 10, "request_album", revision=selected["revision"])
        time.sleep(.6)
        click(862,145)
        result = response(client, 10)["result"]["structuredContent"]
        assert result["status"] == "applied"
        captured = context(client, 11)
        assert captured["album_visible"] and captured["undo_available"]
        assert captured["revision"] == result["revision"]
        check_options(client, 114, captured, "undo_only", [])
        capture("album")
        action(client, 12, "request_undo", receipt=result["receipt"], revision=result["revision"])
        time.sleep(.6)
        click(862,145)
        assert response(client, 12)["result"]["structuredContent"]["status"] == "undone"
        assert not context(client, 13)["album_visible"]
        capture("album-restored")
        selected = context(client, 30)
        assert "notes" in [w["app"] for w in selected["windows"]]
        check_options(client, 116, selected, "ready", [False, True])
        action(client, 31, "request_album", revision=selected["revision"], split_notes=True)
        time.sleep(.65)
        capture("combined-preview")
        click(862,145)
        result = response(client, 31)["result"]["structuredContent"]
        assert result["status"] == "applied", result
        pair = context(client, 32)
        assert pair["album_visible"] and pair["undo_available"], pair
        assert pair["revision"] == result["revision"]
        check_options(client, 118, pair, "undo_only", [])
        modes = {w["app"]:w["layout"] for w in pair["windows"]}
        assert modes["files"] == "left" and modes["notes"] == "right", modes
        capture("combined")
        action(client, 33, "request_undo", receipt=result["receipt"], revision=result["revision"])
        time.sleep(.65)
        click(862,145)
        undone = response(client, 33)["result"]["structuredContent"]
        assert undone["status"] == "undone"
        restored = context(client, 34)
        assert undone["revision"] == restored["revision"]
        assert not restored["album_visible"] and restored["windows"] == selected["windows"], restored
        capture("combined-restored")
        print("PASS MCP album options follow selected photos and undo phase without changing the revision", flush=True)
        print("PASS combined Files + Notes split and album, single approval and exact undo", flush=True)
        # The replacement is at the same path with no window or directory
        # change. A fresh read must not bind the replacement to the old click.
        photo = Path.home() / "private-1.jpg"
        replacement = runtime.parent / "replacement"
        shutil.copyfile(app / "assets/wallpaper-dark.jpg", replacement)
        os.replace(replacement,photo)
        for n in (140,144):
            invalidated = context(client,n)
            assert invalidated["photo_count"]==0 and not invalidated["album_visible"]
            check_options(client, n+1, invalidated, "ready", [])
            action(client, n+3, "request_album", revision=invalidated["revision"])
            refused=response(client,n+3)
            assert "error" in refused or refused["result"].get("isError")
            time.sleep(.6)
        selected=select_all(14)
        check_options(client, 150, selected, "ready", [False, True])
        print("PASS atomic replacement rejected before and after refresh, no photo inherited, explicit reselection works",flush=True)
        # A different file at the same location cannot inherit the proposal.
        action(client, 15, "request_album", revision=selected["revision"])
        time.sleep(.6)
        photo = Path.home() / "private-1.jpg"
        photo.rename(photo.with_name("renamed.jpg"))
        shutil.copyfile(app / "assets/wallpaper-dark.jpg", photo)
        time.sleep(.5)
        click(862,145)
        failed = response(client, 15)
        assert "error" in failed or failed["result"].get("isError")
        assert not context(client, 16)["album_visible"]
        print("PASS opt-in two-photo grant, scope, local preview, selection invalidation, card, undo, replacement")

def sdk_host(task, deny=False, takeover=False):
    # Run the distributable host unchanged. This driver alone injects test input.
    with sp.Popen([sys.executable, "-I", "-B", app/"tools/tandem_host.py", task, "--hold", "4" if movie else "2"],
                  stdout=sp.PIPE, stderr=sp.PIPE, bufsize=0) as host:
        def event(stage):
            assert select.select([host.stdout], [], [], 12)[0], stage
            line = host.stdout.readline()
            assert line and not any(x in line for x in [b"revision",b"receipt",b"private-",b"jpg"]), stage
            data = json.loads(line)
            assert data["stage"] == stage, (stage,data)
            print("SDK", json.dumps(data),flush=True)
            return data
        try:
            assert select.select([host.stderr], [], [], 10)[0]
            pid_line = host.stderr.readline()
            assert pid_line.startswith(b"tandem-agent PID "),pid_line
            click(506 if task=="status" else 618 if task=="split" else 750, AGENT_ROW_Y)
            time.sleep(1.5)
            capture("pair-sdk")
            click(612, AGENT_ROW_Y)
            tools=event("discovered")
            assert ("get_options" in tools["actions"]) == (task!="status")
            if task=="status":
                assert event("verified")["active"]=="settings"
            else:
                event("waiting-for-selection")
                # The two later split cases reuse both windows. Focusing Notes
                # first would already trigger a proposal, then Files would
                # correctly invalidate that revision before the test can act.
                if task!="split":
                    click(574,743)
                click(490,743)
                if task!="split":
                    click(306,18)
                    click(341,65)
                event("confirm-apply")
                time.sleep(1.8 if movie else .8)
                capture("sdk-preview")
                click(724 if deny else 862,145)
                if deny:
                    event("stopped")
                else:
                    event("applied")
                    if movie: time.sleep(.7)
                    capture("sdk-applied")
                    if takeover:
                        click(740,743)
                        event("user-took-over")
                    else:
                        event("confirm-undo")
                        time.sleep(1.7 if movie else .65)
                        capture("sdk-undo")
                        click(862,145)
                        event("restored")
                        if movie: time.sleep(.75)
                        capture("sdk-restored")
            assert host.wait(timeout=5)==int(deny)
            assert not host.stdout.read()
        finally:
            if host.poll() is None:
                host.terminate()
                host.wait(timeout=4)
    closed()
    print("PASS official SDK",task,"denied" if deny else "takeover" if takeover else "verified",flush=True)


def observe_host():
    # Same process, PPid and SDK as production. Duplicate only the host's
    # public JSON events in this test's private directory, never prompts.
    wrapper = runtime.parent / "monitor"
    wrapper.write_text(f"""#!{sys.executable} -IB
import os,runpy,sys,time
if sys.argv[2]=="-c" or sys.argv[2].endswith("/tools/local_wish.py"):
    os.execv(sys.executable,[sys.executable,*sys.argv[1:]])
assert sys.argv[1]=='-IB' and sys.argv[3]=='ask'
sys.argv=sys.argv[2:]
with open({str(runtime.parent/'host-starts')!r},'a') as starts:
    starts.write('H')
class Events:
    def __init__(self):
        self.out=open({str(runtime.parent/'events')!r},'a',buffering=1)
    def write(self,data):
        self.out.write(data)
        return sys.__stdout__.write(data)
    def flush(self):
        self.out.flush()
        sys.__stdout__.flush()
        if os.path.exists({str(runtime.parent/'delay')!r}): time.sleep(3)
sys.stdout=Events()
runpy.run_path(sys.argv[0],run_name='__main__')
""")
    wrapper.chmod(0o700)
    os.environ["TANDEM_AGENT_PYTHON"]=str(wrapper)


def local_flow():
    path=runtime.parent/"events"

    def events():
        if not path.exists():
            return []
        data=path.read_text()
        assert all(word not in data for word in ("private-", ".jpg", "照片", str(runtime), "receipt", "revision"))
        return [json.loads(row) for row in data.split("\n")[:-1]]

    def expect(stage, limit=8):
        until=time.monotonic()+limit
        while time.monotonic()<until and desktop.poll() is None:
            for msg in events():
                if msg["stage"]==stage:
                    return msg
                assert msg["stage"]!="stopped",events()
            time.sleep(.08)
        capture("local-error")
        raise AssertionError((stage,events()))

    click(574,743)
    click(490,743)
    click(306,18)
    click(341,65)
    capture("local-selected")
    click(946,18)
    capture("local-start")
    if dialog_test:
        enter(DIALOG[0])
        capture("unsupported")
        click(943,184)
        assert expect("planned")["task"]=="reject"
        time.sleep(.55)
        assert len(events())==1 and not list(runtime.glob("ta-*"))
        capture("refused")
        print("PASS unsupported keyboard request rejected before pairing", flush=True)
        if movie:
            time.sleep(.85)
        click(961,130)
        path.write_text("")
        click(946,18)
        enter(DIALOG[1])
        if busy_test:
            starts=runtime.parent/"host-starts"
            assert starts.read_bytes()==b"H"
            # A second login may have its own runtime directory while sharing
            # the very same read-only weights. Keep the text for a manual retry.
            import fcntl
            weights=Path(os.environ["TANDEM_AGENT_MODEL_DIR"])/"Qwen3-0.6B-Q4_K_M.gguf"
            with weights.open("rb") as held:
                fcntl.flock(held, fcntl.LOCK_EX | fcntl.LOCK_NB)
                click(943,184)
                assert expect("stopped").get("reason")=="model-busy"
                time.sleep(.55)
                capture("model-busy")
            time.sleep(1.2 if movie else .55)
            assert len(events())==1 and not list(runtime.glob("ta-*"))
            assert starts.read_bytes()==b"HH"
            print("PASS shared weights busy, no pairing or automatic retry",flush=True)
            path.write_text("")
        capture("query")
        click(943,184)
        assert expect("planned",35)["task"]=="status"
        if busy_test:
            assert starts.read_bytes()==b"HHH"
            print("PASS one new host after manual resubmission",flush=True)
        time.sleep(1.7)
        assert len(events())==1 and list(runtime.glob("ta-*"))
        capture("query-pair")
        click(919,269)
        assert expect("discovered")["actions"]==["get_context"]
        result=expect("verified")
        assert result["active"]=="files" and result["windows"]==dict(files="free",notes="free")
        time.sleep(.28)
        capture("query-result")
        closed()
        print("PASS keyboard query read-only, two app names, focus and layouts verified", flush=True)
        time.sleep(2.4)
        path.write_text("")
        click(946,18)
        enter(DIALOG[2])
    else:
        click(780,236)
    capture("local-prompt")
    if movie:
        time.sleep(1.1)
    click(943,184)
    capture("local-thinking")
    assert expect("planned",35)["task"]=="split-album"
    time.sleep(2)
    capture("local-pair")
    assert len(events())==1 and list(runtime.glob("ta-*"))
    click(919,269)
    tools=expect("discovered")
    assert tools["actions"]==["get_context","request_album"]
    expect("confirm-apply")
    time.sleep(1.8 if movie else 1)
    capture("local-preview")
    click(862,145)
    applied=expect("applied")
    assert applied["windows"]==dict(files="left",notes="right") and applied["album"],applied
    time.sleep(1)
    capture("local-applied")
    if movie:
        time.sleep(.8)
        click(1290,605)  # Switch to the second local snapshot.
        time.sleep(1.15)
    click(772,656)
    restored=expect("original-layout")
    assert restored["windows"]==dict(files="free",notes="free") and not restored["album"],restored
    time.sleep(.85)
    closed()
    capture("local-restored")
    print("PASS native Qwen3 → scoped MCP → Files + Notes, album → local undo",events(),flush=True)
    if dialog_test:
        time.sleep(1.35)
        return
    if studio_test:
        # The same unprivileged Qt desktop can now generate UI. Read just our
        # disposable QSettings file, never the contents of the user's home.
        settings=Path(os.environ["XDG_CONFIG_HOME"])/"tandem/desktop.ini"
        assert settings.parent.parent==runtime.parent/"config"
        before=events()
        click(657,743)
        capture("studio-open")
        click(465,425)
        capture("studio-filled")
        click(1056,361)
        capture("studio-sent")
        deadline=time.monotonic()+45
        while time.monotonic()<deadline:
            if settings.is_file() and b"task_3" in settings.read_bytes():
                break
            time.sleep(.2)
        capture("studio-done")
        assert b"task_3" in settings.read_bytes()
        click(549,327)  # First checkbox
        click(985,212)  # Edit that same surface
        click(464,437)  # Two columns and a six-second countdown
        capture("studio-change")
        click(1066,374)
        deadline=time.monotonic()+45
        while time.monotonic()<deadline and b"TandemTimer" not in settings.read_bytes():
            time.sleep(.2)
        capture("studio-grid")
        saved=settings.read_bytes().replace(b'\\"',b'"')
        assert b'TandemTimer' in saved and b'"tandemLayout":"grid"' in saved
        assert b'"/task_1":true' in saved
        click(832,402)
        time.sleep(2)
        capture("studio-countdown")
        assert b"/timer/" in settings.read_bytes()
        if movie:
            time.sleep(4)
        assert desktop.poll() is None and events()==before
        closed()
        print("PASS local Studio created three tasks, kept the selection and started a timer without new agent access",flush=True)
        time.sleep(1.4)
        return
    if movie:
        time.sleep(1.25)
        return

    def start(x):
        path.write_text("")
        click(946,18)
        click(x,236)
        click(943,184)

    # Session loss during inference must not start the broker when the
    # model eventually exits. Canceling at pairing must not start MCP.
    start(499)
    session("locked")
    session("active")
    time.sleep(.65)
    assert not events() and not list(runtime.glob("ta-*"))
    click(1040,395)
    start(499)
    assert expect("planned",35)["task"]=="status"
    time.sleep(1.7)
    click(820,269)
    closed()
    assert len(events())==1
    print("PASS lock during inference and cancellation at approval", flush=True)

    # Give an unrelated same-uid process the first connection. It must be
    # disconnected without receiving discovery, even in read-only mode.
    delay=runtime.parent/"delay"
    delay.touch()
    with sp.Popen([*command,"--wait"], stdin=sp.PIPE, stdout=sp.PIPE,
                  stderr=sp.PIPE,bufsize=0) as other:
        try:
            start(499)
            initialize(other)
            assert expect("planned",35)["task"]=="status"
            assert select.select([other.stdout],[],[],6)[0]
            assert not other.stdout.read(1)
            other.wait(timeout=3)
        finally:
            if other.poll() is None:
                other.terminate()
            delay.unlink()
    closed()
    assert len(events())==1
    click(1040,395)
    print("PASS unrelated peer rejected before MCP",flush=True)

    start(499)
    assert expect("planned",35)["task"]=="status"
    time.sleep(1.65)
    click(919,269)
    assert expect("discovered")["actions"]==["get_context"]
    assert expect("verified")["active"]=="files"
    closed()
    print("PASS local read-only scope",flush=True)

    for x,task in ((584,"split"),(668,"album")):
        start(x)
        assert expect("planned",35)["task"]==task
        time.sleep(1.65)
        click(919,269)
        assert expect("discovered")["actions"]==["get_context","request_album" if task=="album" else "request_layout"]
        expect("confirm-apply")
        time.sleep(.95)
        click(862,145)
        result=expect("applied")
        assert result["album"]==(task=="album")
        assert result["windows"]==(dict(files="left",notes="right") if task=="split" else dict(files="free",notes="free"))
        time.sleep(.6)
        click(772,656)
        assert expect("original-layout")["windows"]==dict(files="free",notes="free")
        closed()
        print("PASS isolated local task and undo",task,flush=True)


local_test = sys.argv[1:] == ["local"]
studio_test = local_test and os.environ.get("TANDEM_TEST_STUDIO")=="1"
busy_test = local_test and os.environ.get("TANDEM_TEST_MODEL_BUSY")=="1"
dialog_test = local_test and (busy_test or os.environ.get("TANDEM_TEST_DIALOG")=="1")
assert not (studio_test and dialog_test)
lock_test = sys.argv[1:] == ["lock-shortcut"]
session_class_test = sys.argv[1:] == ["live"] and os.environ.get("TANDEM_TEST_SESSION_CLASS") == "1"
indexed_test = sys.argv[1:] == ["--indexed-album"] or (
    sys.argv[1:] == ["album"] and os.environ.get("TANDEM_TEST_INDEXED_ALBUM") == "1")
album_test = indexed_test or sys.argv[1:] == ["album"]
power_test = os.environ.get("TANDEM_TEST_POWER","") if album_test else ""
assert power_test in ("", "album", "review", "startup", "all")
space_test = album_test and os.environ.get("TANDEM_TEST_SPACE_REVOKE") == "1"
sdk_test = sys.argv[1:] == ["sdk"]
if album_test or sdk_test or local_test or sys.argv[1:] == ["display"]:
    assert Path.home() == runtime.parent / "home"
    for i,palette in enumerate(["light","dark"],1):
        shutil.copyfile(app / ("assets/wallpaper-"+palette+".jpg"), Path.home()/f"private-{i}.jpg")
movie = Recorder(Path(os.environ["ALBUM_MOVIE"])) if album_test and os.environ.get("ALBUM_MOVIE") else None
if sdk_test and os.environ.get("SDK_MOVIE"):
    movie=Recorder(Path(os.environ["SDK_MOVIE"]))
if local_test:
    observe_host()
    if os.environ.get("LOCAL_MOVIE"):
        movie=Recorder(Path(os.environ["LOCAL_MOVIE"]))
pointer = connect_pointer()
desktop_env = os.environ.copy()
if indexed_test:
    assert not (power_test or space_test or os.environ.get("TANDEM_TEST_ALBUM_TAKEOVER"))
    desktop_env["TANDEM_INDEX_MODE"] = "service"
if lock_test:
    # run.sh needs dirname. Prevent SystemServices from finding even an
    # installed swaylock, without changing PATH for the test or compositor.
    assert desktop_env["TANDEM_LOCKER"] == "swaylock" and desktop_env["WAYLAND_DISPLAY"]
    tools = runtime.parent / "no-locker"
    tools.mkdir(mode=0o700)
    (tools / "dirname").symlink_to("/usr/bin/dirname")
    desktop_env["PATH"] = str(tools)
    assert shutil.which("swaylock", path=desktop_env["PATH"]) is None
    keyboard, lock_shortcut = private_keyboard(pointer)
elif dialog_test:
    keyboard, enter = private_keyboard(pointer, dialog=True)
elif space_test:
    keyboard, space_key = private_keyboard(pointer, spaces=True)
if power_test:
    assert not space_test and not os.environ.get("TANDEM_TEST_ALBUM_TAKEOVER")
    assert not movie or power_test=="album"
    if power_test in ("startup","all"):
        fixture("SetPower","silent-sleep-on")
session("class-greeter" if session_class_test else "active")
closed()
theme="--dark" if os.environ.get("TANDEM_TEST_THEME")=="dark" else "--light"
motion=[] if (local_test or sdk_test) and movie else ["--reduced-motion"]
launcher = [app / "tools/local-assistant", "--studio", "--no-weather"] if studio_test else [app / "run.sh", "--offline"]
if album_test and os.environ.get("TANDEM_TEST_ALBUM_TAKEOVER") == "1":
    requested = os.environ.get("TANDEM_TAKEOVER_CASE")
    cases = ("local", "decline", "remote")
    assert not space_test and (not movie or requested == "decline") and (requested is None or requested in cases)
    try:
        for case in ((requested,) if requested else cases):
            # Each scenario starts with an independent Qt settings/layout store.
            config = runtime.parent / ("takeover-config-" + case)
            config.mkdir(mode=0o700)
            env = dict(desktop_env, XDG_CONFIG_HOME=str(config), TANDEM_INDEX_MODE="embedded")
            with sp.Popen([*launcher, theme, *motion], env=env,
                          stdin=sp.DEVNULL, stdout=sp.DEVNULL) as desktop:
                try:
                    wait_for_frame(desktop)
                    time.sleep(1)
                    closed()
                    if movie:
                        recording_start=time.monotonic()
                        movie.start()
                    try:
                        album_takeover(case)
                    finally:
                        if movie:
                            movie.finish()
                finally:
                    desktop.terminate()
                    desktop.wait(timeout=4)
    finally:
        pointer.close()
    sys.exit(0)
with (private_index() if indexed_test else contextlib.nullcontext()) as index_client, \
     sp.Popen([*launcher, theme, *motion],
              stdin=sp.DEVNULL, stdout=sp.DEVNULL, env=desktop_env) as desktop:
    try:
        wait_for_frame(desktop)
        time.sleep(1)
        assert desktop.poll() is None
        closed()
        capture("initial")
        if movie:
            recording_start = time.monotonic()
            movie.start()
            time.sleep(.7)
        if local_test:
            local_flow()
            sys.exit(0)
        click(740, 743)
        capture("settings")
        if sys.argv[1:] == ["display"]:
            display_guard()
            sys.exit(0)
        if lock_test:
            lock_guard(lock_shortcut)
            sys.exit(0)
        if sdk_test:
            if not movie:
                sdk_host("status")
            sdk_host("split-album")
            if movie:
                time.sleep(1.8)
                sys.exit(0)
            click(740,743)
            sdk_host("split",deny=True)
            click(740,743)
            sdk_host("split",takeover=True)
            sys.exit(0)
        if album_test:
            if indexed_test:
                indexed_album_flow(index_client)
            elif power_test:
                power_guard(power_test)
            elif space_test:
                space_guard()
            else:
                album_flow()
            sys.exit(0)
        if sys.argv[1:]==["live"] and os.environ.get("TANDEM_TEST_ASSISTANT_ENTRY")=="1":
            assistant_entry_guard()
            sys.exit(0)
        if session_class_test:
            session_class_guard()
            sys.exit(0)
        pairing_guard()
        with connect(False) as (client, state):
            action(client, 4, "request_layout", app="settings", layout="max", revision=state["revision"])
            result = response(client, 4)
            assert "error" in result or result["result"].get("isError")
            capture("read")
        print("PASS live off by default, read-only grant, no escalation, no second peer or reuse", flush=True)
        with connect(True) as (client, state):
            action(client, 4, "request_layout", app="settings", layout="max", revision=state["revision"])
            time.sleep(.6)
            capture("preview")
            click(507, AGENT_ROW_Y)
            client.wait(timeout=5)
            capture("stopped")
        print("PASS stop during pending request disconnects and clears policy", flush=True)
        with connect(True) as (client, state):
            action(client, 4, "request_layout", app="settings", layout="max", revision=state["revision"])
            time.sleep(.5)
            configs = list(runtime.glob("ta-*/manager/XDG_CONFIG_HOME/aci/config.toml"))
            assert len(configs) == 1
            configs[0].chmod(0o400)
            client.wait(timeout=5)
        print("PASS policy change revokes the pending request and ends the live connection", flush=True)
        with connect(True) as (client, state):
            action(client, 4, "request_layout", app="settings", layout="max", revision=state["revision"])
            time.sleep(.5)
            client.stdin.close()
            client.wait(timeout=5)
        print("PASS caller exit during preview removes access", flush=True)
        # Some external Wayland lockers take focus without updating logind.
        # Switch the private compositor to an empty workspace, leave login1
        # active, then verify that returning cannot revive the old connection.
        swaysock, = runtime.glob("sway-ipc.*.sock")
        with connect(True) as (client, state):
            sp.run(["swaymsg","-s",swaysock,"workspace","number","2"],check=True,timeout=4)
            client.wait(timeout=6)
        sp.run(["swaymsg","-s",swaysock,"workspace","number","1"],check=True,timeout=4)
        time.sleep(.65)
        closed()
        print("PASS compositor focus loss revokes live access even without LockedHint", flush=True)
        with connect(True) as (client, state):
            assert state["windows"] == [{"app":"settings","layout":"free"}]
            action(client, 4, "request_layout", app="settings", layout="max", revision=state["revision"])
            time.sleep(.5)
            click(862, 145)
            applied = response(client, 4)["result"]["structuredContent"]
            assert applied["status"] == "applied" and applied["receipt"]
            pending_undo = context(client, 5)
            assert pending_undo["revision"] == applied["revision"]
            check_options(client, 110, pending_undo, "undo_only")
            action(client, 6, "request_undo", receipt=applied["receipt"], revision=applied["revision"])
            time.sleep(.5)
            click(862, 145)
            assert response(client, 6)["result"]["structuredContent"]["status"] == "undone"
            restored = context(client, 7)
            assert restored["windows"] == state["windows"]
            check_options(client, 112, restored, "ready")
            print("PASS MCP read-only discovery, opt-in layout choices, extra field rejection and exact undo phase", flush=True)
            session("locked")
            client.wait(timeout=5)
            session("active")
        print("PASS local apply, readback, local undo, lock and no reactivation after unlock", flush=True)
        if os.environ.get("TANDEM_TEST_IDLE") == "1":
            click_grant(506)
            time.sleep(1.3)
            with sp.Popen(command,stdin=sp.PIPE,stdout=sp.PIPE,bufsize=0) as client:
                start=time.monotonic()
                initialize(client)
                client.wait(timeout=30)
                assert 24 <= time.monotonic()-start < 30 and not client.stdout.read()
            closed()
            print("PASS no approval within 25 s, no MCP response",flush=True)
            click_grant(506)
            time.sleep(1.5)
            assert len(list(runtime.glob("ta-*"))) == 1
            time.sleep(61)
            closed()
            print("PASS unused activation expired and was cleaned up", flush=True)
    finally:
        desktop.terminate()
        desktop.wait(timeout=4)
        pointer.close()
        if lock_test or dialog_test or space_test:
            keyboard.close()
        if movie:
            movie.finish()
