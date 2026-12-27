"""Input for private headless Sway tests. Never shipped with MCP."""
import json
import os
from pathlib import Path
import socket
import struct
import subprocess as sp
import time


class _Pointer:
    def __init__(self, address, width, height):
        self.width, self.height = width, height
        self.socket = socket.socket(socket.AF_UNIX)
        self.socket.settimeout(3)
        try:
            self.socket.connect(str(address))
            self._bind()
        except BaseException:
            self.close()
            raise

    def close(self):
        self.socket.close()

    def _message(self, obj, opcode, data):
        self.socket.sendall(struct.pack("IHH", obj, opcode, 8 + len(data)) + data)

    def _bind(self):
        # A headless Sway seat initially has no pointer capability. Register
        # a temporary zwlr_virtual_pointer_v1 and let Sway dispatch real input.
        interface = b"zwlr_virtual_pointer_manager_v1\0"
        self._message(1, 1, struct.pack("I", 2))  # wl_display.get_registry
        self._message(1, 0, struct.pack("I", 3))  # wl_display.sync
        with self.socket.makefile("rb") as registry:
            while True:
                obj, opcode, size = struct.unpack("IHH", registry.read(8))
                data = registry.read(size - 8)
                if obj == 3:
                    raise RuntimeError("Virtual pointer manager unavailable")
                if obj == 2 and opcode == 0 and data[8:8+len(interface)] == interface:
                    self._message(2, 0, data[:4] + struct.pack("I", len(interface)) +
                                  interface.ljust((len(interface)+3)//4*4, b"\0") + struct.pack("II", 1, 4))
                    self._message(4, 0, struct.pack("II", 0, 5))  # default seat
                    return

    def _event(self, opcode, *args):
        now = int(time.monotonic() * 1000) % (2**32)
        self._message(5, opcode, struct.pack("I" * (len(args) + 1), now, *args))
        self._message(5, 4, b"")  # frame

    def move(self, x, y):
        self._event(1, int(x), int(y), self.width, self.height)

    def scroll_vertical(self, pixels):
        if not -120 <= pixels <= 120:
            raise ValueError("expected a bounded vertical gesture")
        self._event(3, 0, round(pixels*256) & 0xffffffff)

    def press(self, button=272):
        self._event(2, button, 1)

    def release(self, button=272):
        self._event(2, button, 0)

    def click(self, x, y, button=272, delay=.07):
        self.move(x, y)
        time.sleep(delay)
        self.press(button)
        time.sleep(delay)
        self.release(button)
        time.sleep(delay)


def connect_pointer(width=1440, height=810):
    runtime = Path(os.environ["XDG_RUNTIME_DIR"])
    address = runtime / os.environ["WAYLAND_DISPLAY"]
    if (os.environ.get("WLR_BACKENDS") != "headless" or os.environ.get("WLR_LIBINPUT_NO_DEVICES") != "1"
            or not runtime.is_absolute() or runtime.stat().st_mode & 0o077
            or runtime.stat().st_uid != os.getuid() or address.parent != runtime
            or not address.is_socket() or address.is_symlink()):
        raise RuntimeError("Expected a private headless Wayland test runtime")
    sockets = list(runtime.glob("sway-ipc.*.sock"))
    if (len(sockets) != 1 or sockets[0].is_symlink() or len([s for s in runtime.glob("wayland-*") if s.is_socket()]) != 1
            or os.environ.get("SWAYSOCK", str(sockets[0])) != str(sockets[0])):
        raise RuntimeError("Expected one private Sway compositor")
    outputs = json.loads(sp.check_output(["swaymsg", "-s", sockets[0], "-r", "-t", "get_outputs"], timeout=5))
    if (len(outputs) != 1 or outputs[0]["name"] != "HEADLESS-1"
            or (width, height) != (outputs[0]["rect"]["width"], outputs[0]["rect"]["height"])):
        raise RuntimeError("Expected one matching headless output")
    return _Pointer(address, width, height)


def private_key_events(stack, pointer):
    """Share the checked headless pointer's seat. No display argument."""
    def check(ok, message):
        if not ok:
            raise RuntimeError(message)

    address = pointer.socket.getpeername()
    runtime = Path(os.environ["XDG_RUNTIME_DIR"])
    check(os.environ["WLR_BACKENDS"] == "headless" and os.environ["WLR_LIBINPUT_NO_DEVICES"] == "1"
          and runtime.is_absolute() and Path(address).parent == runtime
          and Path(address).is_socket() and not Path(address).is_symlink()
          and runtime.stat().st_uid == os.getuid() and runtime.stat().st_mode & 0o077 == 0,
          "wrong private compositor")
    wire = stack.enter_context(socket.socket(socket.AF_UNIX))
    wire.settimeout(3)
    wire.connect(address)

    def send(obj, opcode, payload, fd=None):
        packet = struct.pack('IHH', obj, opcode, len(payload) + 8) + payload
        if fd is None:
            wire.sendall(packet)
        else:
            check(socket.send_fds(wire, [packet], [fd]) == len(packet), 'virtual keyboard keymap')

    send(1, 1, struct.pack('I', 2))
    send(1, 0, struct.pack('I', 3))
    bindings = {b'wl_seat\0': 4, b'zwp_virtual_keyboard_manager_v1\0': 5}
    pending = {}
    with wire.makefile('rb') as reader:
        while True:
            obj, opcode, size = struct.unpack('IHH', reader.read(8))
            data = reader.read(size - 8)
            if obj == 3:
                break
            if obj == 2 and opcode == 0:
                length, = struct.unpack('I', data[4:8])
                target = bindings.pop(data[8:8+length], None)
                if target:
                    pending[target] = data[:-4] + struct.pack('II', 1, target)
    check(not bindings, 'private compositor lacks keyboard support')
    for target in sorted(pending):
        send(2, 0, pending[target])
    send(5, 0, struct.pack('II', 4, 6))
    keymap = (b'xkb_keymap { xkb_keycodes { include "evdev" }; xkb_types { include "complete" }; '
              b'xkb_compatibility { include "complete" }; xkb_symbols { include "pc+us" }; };\0')
    with os.fdopen(os.memfd_create('test-keymap'), 'wb') as key:
        key.write(keymap)
        key.flush()
        send(6, 0, struct.pack('II', 1, len(keymap)), key.fileno())

    def event(modifiers=0, keycode=None):
        send(6, 2, struct.pack("IIII", modifiers, 0, 0, 0))
        if keycode is not None:
            try:
                for pressed in (1, 0):
                    send(6, 1, struct.pack("III", int(time.monotonic() * 1000) % 2**32, keycode, pressed))
                    time.sleep(.06)
            finally:
                send(6, 2, struct.pack("IIII", 0, 0, 0, 0))
            time.sleep(.45)
    return event
