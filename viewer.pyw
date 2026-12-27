"""Local Windows display for the WSL-hosted VM. No listening ports."""
import io
import json
import queue
import struct
import subprocess
import sys
import threading
import time
import tkinter as tk
import zlib
from pathlib import Path

from PIL import Image, ImageTk
from graphics.transport import LatestFrame, compose, next_batch
from graphics.paint import next_draw_ms, present
from graphics.vm_help import split_edition

displays = {
    "--gpu": ("-gpu", "GPU · VirGL · 开发版"),
    "--gl-lab": ("-gl", "GPU · VirGL"),
    "--inbox": ("-inbox", "GPU · VirGL · 待办版"),
    "--rename": ("-rename", "GPU · VirGL · 文件助手版"),
    "--preview": ("-preview", "GPU · VirGL · 集成预览版"),
    "--demo": ("-demo", "GPU · 新版体验   |   F1 查看初始密码"),
    "--login": ("-login", "SDDM · 独立登录版   |   F1 查看初始密码"),
    "--login-gpu": ("-login-gpu", "GPU · SDDM 独立登录版   |   F1 查看初始密码"),
    "": ("", "QEMU"),
}
viewport = (0, 0, 0, 0)
current = rendered = None
held = set()
mouse_buttons = ("left", "middle", "right")
gpu_buttons = set()
aliases = dict(Return="ret", Escape="esc", BackSpace="backspace", Control_L="ctrl",
               Control_R="ctrl_r", Alt_L="alt", Alt_R="alt_r", Shift_L="shift",
               Shift_R="shift_r", Prior="pgup", Next="pgdn", equal="equal",
               bracketleft="bracket_left", bracketright="bracket_right",
               Caps_Lock="caps_lock", apostrophe="apostrophe", period="dot",
               grave="grave_accent", space="spc", KP_Enter="kp_enter",
               question="slash", exclam="1", at="2", numbersign="3", dollar="4",
               percent="5", asciicircum="6", ampersand="7", asterisk="8", parenleft="9",
               parenright="0", underscore="minus", plus="equal", less="comma", greater="dot",
               colon="semicolon", quotedbl="apostrophe", bar="backslash",
               braceleft="bracket_left", braceright="bracket_right", asciitilde="grave_accent")
allowed = set("abcdefghijklmnopqrstuvwxyz0123456789") | set(aliases.values()) | set(
    "tab up down left right insert delete home end minus comma slash semicolon backslash".split()
) | {"f"+str(i) for i in range(1,13)}


class CpuDisplay:
    """One request in flight. Input can wake the worker independently of Tk."""

    def __init__(self):
        self.ready = threading.Condition()
        self.events = queue.SimpleQueue()
        self.frame = None
        self.visible = self.closed = False
        self.last = -1
        self.active = 0
        self.refresh = True
        self.buttons = set()

    def put(self, event):
        with self.ready:
            if self.closed:
                return
            self.events.put(event)
            self.ready.notify()

    def button(self, position, name, down):
        # Enqueue the coordinates and button atomically, including while dragging.
        with self.ready:
            if self.closed or (not down and name not in self.buttons):
                return
            if position:
                self.events.put(position)
            (self.buttons.add if down else self.buttons.discard)(name)
            self.events.put(dict(type="btn", data=dict(button=name, down=down)))
            self.ready.notify()

    def release_buttons(self):
        for name in list(self.buttons):
            self.button(None, name, False)

    def show(self, visible):
        with self.ready:
            self.visible = visible
            self.refresh = visible
            self.ready.notify()

    def finish(self):
        with self.ready:
            self.closed = True
            self.ready.notify()

    def request(self):
        with self.ready:
            while True:
                pending = not self.events.empty()
                if not pending and self.closed:
                    return None
                if not pending and not self.visible:
                    self.ready.wait()
                    continue
                now = time.monotonic()
                # Cap capture even under continuous input. Keep the old
                # cadence during animation, then back off for static desktops.
                gap = .020 if pending or self.refresh else (.043 if now < self.active else .180)
                wait = self.last + gap - now
                if wait > 0:
                    self.ready.wait(wait)
                    continue
                self.refresh = False
                self.last = now
                if pending:
                    self.active = now + .35
                return next_batch(self.events, False)

    def take(self):
        with self.ready:
            if self.frame is None:
                return False if self.closed else None
            frame, self.frame = self.frame, None
            return frame

    def run(self, child):
        while (batch := self.request()) is not None:
            child.stdin.write(json.dumps(batch).encode()+b"\n")
            child.stdin.flush()
            header = child.stdout.read(4)
            if len(header) != 4:
                raise EOFError()
            size, = struct.unpack("<I", header)
            if not size:
                continue  # Unchanged. Do not replace a pending full frame.
            packet = child.stdout.read(size)
            if len(packet) != size:
                raise EOFError()
            with Image.open(io.BytesIO(zlib.decompress(packet))) as image:
                frame = image.copy()
            with self.ready:
                # CPU packets are full snapshots, never incremental patches.
                self.frame = frame
                self.active = time.monotonic() + .35


def key(code, down):
    if edition in ("--demo", "--login", "--login-gpu") and code == "f1":
        if down and code not in held:
            held.add(code)
            subprocess.Popen([sys.executable, "-B", str(Path(__file__).resolve().parent /
                              "graphics" / "vm_help.py"), option[2:]], creationflags=subprocess.CREATE_NO_WINDOW)
        elif not down:
            held.discard(code)
        return
    if code not in allowed or down == (code in held):
        return
    (held.add if down else held.discard)(code)
    events.put(dict(type="key", data=dict(down=down, key=dict(type="qcode", data=code))))


def viewport_rect(width, height, source):
    # Integer ratios keep an exact fit from rounding one pixel short.
    sw, sh = source
    fw = max(1, min(width, height * sw // sh))
    fh = max(1, min(height, width * sh // sw))
    return ((width-fw)//2, (height-fh)//2, fw, fh)


def position(e):
    x, y, w, h = viewport
    if w <= 1 or h <= 1:
        return
    return tuple(dict(type="abs",data=dict(axis=axis,value=round(max(0,min(1,value))*32767)))
                 for axis, value in (("x",(e.x-x)/(w-1)), ("y",(e.y-y)/(h-1))))


def pointer(e):
    point = position(e)
    if point:
        events.put(point)


def button(e, name, down):
    if not accelerated:
        events.button(position(e), name, down)
        return
    if name in mouse_buttons:
        if not down and name not in gpu_buttons:
            return  # Tk may deliver a release after FocusOut.
        (gpu_buttons.add if down else gpu_buttons.discard)(name)
    if e is not None:
        pointer(e)
    events.put(dict(type="btn",data=dict(button=name,down=down)))


def inputs(child):
    try:
        while True:
            batch = next_batch(events, True)
            child.stdin.write(json.dumps(batch).encode()+b"\n")
            child.stdin.flush()
    except (ValueError, OSError):
        return


def receive(child):
    threading.Thread(target=inputs,args=(child,),daemon=True).start()
    while True:
        latest.receive(child.stdout)


def stream():
    try:
        folder = str(Path(__file__).resolve().parent)
        mode = "gpu-display" if accelerated else "display"
        command = 'exec python3 -B vm.py "$HOME/.local/state/tandem-vm'+suffix+'" '+mode
        if edition == "--login":
            # Keep a second viewer from sending concurrent keyboard input.
            command = ('s="$HOME/.local/state/tandem-vm'+suffix+'"; '
                       'exec flock -n "$s/viewer.lock" python3 -B vm.py "$s" display')
        elif edition == "--login-gpu":
            # This is a new WSL process. The GPU stream holds viewer.lock.
            command = "export TANDEM_VM_LOGIN=sddm TANDEM_VM_GPU=1; " + command
        # Let bash expand the state path exactly once. WSL's default shell
        # would consume $s before the login viewer assigns it.
        with subprocess.Popen(["wsl.exe","-d","Ubuntu","--cd",folder,"--exec","bash","-c",
                command],
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                creationflags=subprocess.CREATE_NO_WINDOW) as child:
            if accelerated:
                return receive(child)
            latest.run(child)
    except Exception:
        latest.finish()


def draw():
    global current, rendered, viewport
    started = time.monotonic()
    box = None
    if not accelerated and not latest.visible:
        root.after(80, draw)
        return
    frame = latest.take()
    if frame is False:
        screen.itemconfig(message, text="登录版连接已结束或查看器已打开。可以关闭此窗口。" if edition in ("--login", "--login-gpu")
                         else "虚拟机连接已结束。可以关闭此窗口。")
        return
    if frame is not None:
        if current is None:
            screen.itemconfig(message, text="")
        if accelerated:
            size, box, patch = frame
            current = compose(current, size, box, patch)
        else:
            current = frame
    if current is not None:
        w,h = screen.winfo_width(), screen.winfo_height()
        rect = viewport_rect(w, h, current.size)
        fw, fh = rect[2:]
        if frame is not None or rect != viewport:
            if accelerated:
                previous = rendered
                rendered = present(previous, current, (fw,fh), box if rect == viewport else None)
                if rendered is not previous:
                    screen.itemconfig(image_id,image=rendered)
            else:
                pic = current if current.size==(fw,fh) else current.resize((fw,fh), Image.Resampling.BILINEAR)
                rendered = ImageTk.PhotoImage(pic)
                screen.itemconfig(image_id,image=rendered)
            if viewport[:2] != rect[:2]:
                screen.coords(image_id,*rect[:2])
            viewport = rect
    if accelerated:
        root.after(next_draw_ms(time.monotonic()-started), draw)
    else:
        root.after(16 if time.monotonic() < latest.active else 43, draw)


def release(e=None):
    for k in list(held):
        key(k, False)
    if accelerated:
        for name in list(gpu_buttons):
            button(None, name, False)
    else:
        events.release_buttons()


if __name__ == "__main__":
    option = sys.argv[1] if len(sys.argv) > 1 else ""
    edition, build = option, ""
    if option.startswith("--login"):
        try:
            base, build = split_edition(option[2:])
        except ValueError:
            raise SystemExit(2) from None
        edition = "--" + base
    if len(sys.argv) > 2 or edition not in displays:
        raise SystemExit(2)
    suffix, label = displays[edition]
    if build:
        suffix += "-" + build
        label = build + "  ·  " + label
    accelerated = edition not in ("", "--login")
    root = tk.Tk()
    root.title("Tandem OS  ·  Debian 13  |  "+label)
    width = min(1440, root.winfo_screenwidth()-90, int((root.winfo_screenheight()-130)*1.6))
    root.geometry(f"{width}x{int(width/1.6)}")
    root.minsize(600, 375)
    screen = tk.Canvas(root, bg="#1e2633", highlightthickness=0)
    screen.pack(fill="both", expand=True)
    image_id = screen.create_image(0, 0, anchor="nw")
    message = screen.create_text(32, 30, text="正在连接 Tandem OS…", fill="white", anchor="nw")
    if accelerated:
        events, latest = queue.SimpleQueue(), LatestFrame()
    else:
        events = latest = CpuDisplay()
        root.bind("<Map>", lambda e: latest.show(True) if e.widget is root else None)
        root.bind("<Unmap>", lambda e: latest.show(False) if e.widget is root else None)
        latest.show(root.winfo_ismapped())

    for n, name in enumerate(mouse_buttons, 1):
        screen.bind(f"<ButtonPress-{n}>",lambda e,k=name:button(e,k,True))
        screen.bind(f"<ButtonRelease-{n}>",lambda e,k=name:button(e,k,False))
    screen.bind("<Motion>",pointer)
    screen.bind("<MouseWheel>", lambda e:[button(e,"wheel-up" if e.delta>0 else "wheel-down",d) for d in (True,False)])
    for kind, down in [("Press",True),("Release",False)]:
        root.bind("<Key"+kind+">",lambda e,d=down:key(aliases.get(e.keysym,e.keysym.lower()),d))
    root.bind("<FocusOut>",release)
    screen.focus_set()
    worker = threading.Thread(target=stream,daemon=True)
    worker.start()
    root.after(50,draw)
    root.mainloop()
    if not accelerated:
        release()
        latest.finish()
        worker.join(.5)
