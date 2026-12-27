"""Private one-window fit test. No IPC path, target or geometry from CLI."""
import math
import os
from pathlib import Path
import time

if (not __debug__ or Path(__file__) != Path("/lab/niri-fit.py") or Path.cwd() != Path("/lab")
        or Path("/run/user").exists() or os.geteuid() == 0
        or any(k in os.environ for k in ("DISPLAY", "WAYLAND_DISPLAY", "NIRI_SOCKET", "SWAYSOCK"))):
    raise SystemExit("Use check-native-glass.sh --scale-fit")


def bound(row, viewer, key):
    return bool(viewer.poll() is None and row and row.get("pid") == viewer.pid
                and row.get("app_id") == "org.tandem.LabOwn" and row.get("is_focused") is True
                and row.get("is_floating") is True and (row.get("id"),row.get("workspace_id")) == key)


class BoundFit:
    def __init__(self, query, viewer, key):
        self.query, self.viewer, self.key = query, viewer, key
        self.origin, self.original = self.snapshot()
        self.previous, self.last = self.origin, self.original
        self.adjusted = False
        self.actions = []
        # Negative controls use copies of the real row, never a fake command.
        row = query("FocusedWindow","FocusedWindow")
        assert bound(row, viewer, key)
        for field, bad in (("pid",-1), ("app_id","other"), ("is_focused",False),
                           ("is_floating",False), ("workspace_id",-1), ("id",-1)):
            assert not bound({**row, field:bad},viewer,key)

    def snapshot(self):
        outputs = self.query("Outputs","Outputs")
        assert list(outputs) == ["winit"]
        out = outputs["winit"]
        mode, logical = out["modes"][out["current_mode"]], out["logical"]
        width, height, s = (logical[k] for k in ("width","height","scale"))
        assert (width*s, height*s) == (mode["width"], mode["height"]) == (1440,900)
        assert 1 <= s <= 2 and logical["x"] == logical["y"] == 0
        workspace, = (r for r in self.query("Workspaces","Workspaces") if r["id"] == self.key[1])
        assert workspace["output"] == "winit" and workspace["is_active"] and workspace["is_focused"]
        row = self.query("FocusedWindow","FocusedWindow")
        assert bound(row,self.viewer,self.key), "lost focused private preview"
        g = row["layout"]
        x, y = (a+b for a,b in zip(g["tile_pos_in_workspace_view"], g["window_offset_in_tile"]))
        w,h = g["window_size"]
        assert all(math.isfinite(v) and abs(v) <= 4096 for v in (x,y,w,h)) and min(w,h)>0
        return (width,height,s), (x,y,w,h)

    def poll(self):
        # Read the observed output, never a requested scale or scripted position.
        output, rect = self.snapshot()
        self.actions = []
        if output == self.previous:
            return []
        width,height,s = output
        x,y,w,h = rect
        # Keep a user's independent move from being overwritten on the return
        # trip. This nested Winit version preserves the physical top-left.
        assert all(abs(rect[i]*s - self.last[i]*self.previous[2]) <= 1 for i in (0,1))
        assert rect[2:] == self.last[2:], "unexpected manual resize"
        restore = self.adjusted and output == self.origin
        if not restore and x >= 0 and y >= 0 and x+w <= width and y+h <= height:
            self.previous, self.last = output, rect
            return []
        if restore:
            tx,ty,tw,th = self.original
            assert int(tx)==tx and int(ty)==ty
        else:
            tw,th = min(w,width-16), min(h,height-16)
            tx,ty = (width-tw)/2, (height-th)/2
        assert tx>=0 and ty>=0 and tx+tw<=width and ty+th<=height

        def apply(name,args,check):
            nonlocal rect
            assert self.snapshot() == (output,rect), "binding, output or geometry changed"
            action = {name:dict(id=self.key[0], **args)}
            assert self.query({"Action":action},None) == "Handled"
            self.actions.append(name)
            deadline = time.monotonic()+3
            while True:
                current, rect = self.snapshot()
                assert current == output
                if check(rect):
                    return
                assert time.monotonic()<deadline, (name, rect)
                time.sleep(.04)

        for i,name,desired in ((2,"SetWindowWidth",tw),(3,"SetWindowHeight",th)):
            if rect[i] != desired:
                apply(name, {"change":{"SetFixed":desired}}, lambda r:r[i]==desired)
        def matches(r):
            return (abs(r[0]-tx) <= .5/s and abs(r[1]-ty) <= .5/s and r[2:] == (tw,th))
        if not matches(rect):
            if restore:
                apply("MoveFloatingWindow",{"x":{"SetFixed":int(tx)},"y":{"SetFixed":int(ty)}},matches)
            else:
                apply("CenterWindow",{},matches)
        assert matches(rect)
        self.previous, self.last, self.adjusted = output, rect, not restore
        return self.actions
