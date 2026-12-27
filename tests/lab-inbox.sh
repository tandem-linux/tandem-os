#!/bin/bash
# Helpers for the disposable Inbox guest only. The output, list and folder
# are freshly generated from the three bundled synthetic test cards.
declare -F ctl >/dev/null
verify_inbox_image() {
    python3 -B - "$TANDEM_IMAGE" "$expected" <<'PY' | tee "$out/verified-image.txt"
import hashlib, json, subprocess, sys
from pathlib import Path
disk = Path(sys.argv[1])
if not disk.is_file() or disk.resolve() != disk:
    raise SystemExit("Expected an ordinary image file")
with disk.open("rb") as stream:
    digest = hashlib.file_digest(stream, "sha256").hexdigest()
if digest != sys.argv[2]:
    raise SystemExit("Image SHA-256 mismatch. No VM started.")
info = json.loads(subprocess.check_output(["qemu-img", "info", "--output=json", "-f", "qcow2", disk]))
if "backing-filename" in info or info.get("format") != "qcow2":
    raise SystemExit("Expected a standalone QCOW2 base image")
print(f"{digest}  {disk}")
PY
}
inbox_state() {
    ctl exec python3 -c '
import json, os, sqlite3, sys
from pathlib import Path
store = Path(os.getenv("XDG_DATA_HOME") or Path.home()/".local/share")/"tandem-inbox/inbox.sqlite3"
assert store.is_file() and store.stat().st_mode & 0o777 == 0o600
with sqlite3.connect(store.as_uri()+"?mode=ro", uri=True) as db:
    rows=db.execute("SELECT op_id,status,version,content FROM lists").fetchall()
state=sys.argv[1]
if state=="draft":
    assert not rows, "Unexpected write before explicit approval"
else:
    assert len(rows)==1, "Expected exactly one inbox record"
    operation,status,version,content=rows[0]
    assert status==state and version=={"created":1,"undone":2}[state]
    assert operation in Path(".config/tandem/desktop.ini").read_text()
    payload=json.loads(content)
    assert set(payload)=={"title","items"} and len(payload["items"])==2
    assert all(any(name in item for item in payload["items"])
               for name in ("交通凭证.png","住宿凭证.png"))
    assert all(part not in content for part in ("/home/","请提交","请核对"))
print("PASS inbox:",state,"rows",len(rows))
' "$1"
}
inbox_primary() {
    # Locate the solid primary button by its fill. Window placement can change
    # on cold boot. Fail instead of clicking an ambiguous or missing control.
    local xy
    xy=$(ctl exec python3 -c '
import re, subprocess, sys
kind=sys.argv[1]
data=subprocess.check_output(["grim","-t","ppm","-"])
header=re.match(rb"P6\s+1440\s+900\s+255\s",data)
assert header
image=data[header.end():]
color=bytes.fromhex("4c588c" if kind=="list" else "326cb5")
hits=[]
for run in re.finditer(b"(?:"+re.escape(color)+b"){50,}",image):
    y,x=divmod(run.start()//3,1440)
    width=(run.end()-run.start())//3
    if kind=="list" and (not 100<y<550 or not 50<=width<=85): continue
    if kind=="confirm" and (not 505<y<700 or not 850<x<940): continue
    hits.append((x+width//2,y))
assert hits and hits[-1][1]-hits[0][1]<=40, "No unique primary button"
print(hits[0][0],(hits[0][1]+hits[-1][1])//2)
' "$1")
    [[ $xy =~ ^([0-9]+)\ ([0-9]+)$ ]]
    echo "Inbox $1 at $xy"
    click "${BASH_REMATCH[1]}" "${BASH_REMATCH[2]}" 3
}
inbox_cycle() {
    inbox_primary list
    capture 08-inbox-review
    inbox_state draft
    inbox_primary confirm
    capture 09-inbox-created
    inbox_state created
    verify_task created
    stop
    cp "$out/serial.log" "$out/serial-first-boot.log"
    boot none resume
    ready
    ctl exec cat /proc/sys/kernel/random/boot_id >"$out/boot-id-after"
    ! cmp -s "$out/boot-id-before" "$out/boot-id-after" || exit 1
    verify_task created
    inbox_state created
    ctl key ctrl shift j
    capture 10-inbox-recovered
    click 990 519 1
    capture 11-inbox-list
    inbox_primary list
    capture 12-inbox-status
    inbox_state created
    click 949 483 3
    capture 13-inbox-undone
    inbox_state undone
    verify_task created
    ctl exec bash -c 'sha256sum Pictures/*' >"$out/samples-after.sha256"
    diff -u "$out/samples-before.sha256" "$out/samples-after.sha256"
    echo 'PASS Inbox: explicit approval, two items, cold boot, archive, original list and note intact.'
}
