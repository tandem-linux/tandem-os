#!/usr/bin/env python3
"""Debian 13 amd64 smoke test of a single-file read grant, not a production sandbox."""
from pathlib import Path
import json
import subprocess
import tempfile

CHECK = r"""
set -eu
# No runtime credentials, display sockets, home mount, system bus or network uplink.
[ -z "${DBUS_SESSION_BUS_ADDRESS-}${SESSION_CANARY-}${DISPLAY-}${WAYLAND_DISPLAY-}" ]
[ ! -e /home ] && [ ! -e /run ] && [ ! -e /input/sibling ] || exit 11
[ ! -e "$2" ] && [ ! -e "$3" ] || exit 12
while IFS= read -r entry; do
  case "$entry" in *:*) case "$entry" in *lo:*) : ;; *) exit 13 ;; esac ;; esac
done < /proc/net/dev
if [ "$1" = grant ]; then
  IFS= read -r value < /input/item
  [ "$value" = "fixture-A" ]
  if (printf change > /input/item) 2>/dev/null; then exit 14; fi
else
  [ ! -e /input/item ]
fi
printf '%s\n' "$1"
"""

def check():
    base = ["/usr/bin/bwrap","--unshare-all","--unshare-user","--disable-userns",
            "--new-session","--die-with-parent","--cap-drop","ALL","--clearenv",
            "--proc","/proc","--dev","/dev","--dir","/input","--tmpfs","/tmp"]
    for src,dest in [("/usr/bin/dash","/bin/sh"),
                     ("/lib64/ld-linux-x86-64.so.2","/lib64/ld-linux-x86-64.so.2"),
                     ("/lib/x86_64-linux-gnu/libc.so.6","/lib/x86_64-linux-gnu/libc.so.6")]:
        base += ["--ro-bind",src,dest]
    with tempfile.TemporaryDirectory(prefix="aci-test-") as d:
        a,b = Path(d)/"item",Path(d)/"sibling"
        a.write_text("fixture-A\n")
        b.write_text("fixture-B\n")
        results=[]
        for stage in ["deny","grant","restart_without_grant"]:
            mount = ["--ro-bind",str(a),"/input/item"] if stage=="grant" else []
            proc = subprocess.run(base+mount+["--remount-ro","/","--","/bin/sh","-c",CHECK,
                                   "smoke",stage,str(a),str(b)],
                                   env={"PATH":"/usr/bin:/bin","SESSION_CANARY":"test-only"},
                                   close_fds=True,stdin=subprocess.DEVNULL,capture_output=True,text=True,timeout=8)
            if proc.returncode != 0 or proc.stdout.strip()!=stage:
                raise RuntimeError((stage,proc.returncode,proc.stderr[:400]))
            if a.read_text()!="fixture-A\n" or b.read_text()!="fixture-B\n":
                raise RuntimeError("Fixture changed")
            results.append({"stage":stage,"item":"read only" if mount else "absent",
                            "sibling":"absent","hostHome":"absent","hostRun":"absent",
                            "network":"no non-loopback interfaces","hostFilesChanged":False})
    return results

if __name__=="__main__":
    print(json.dumps(check(),indent=2))
