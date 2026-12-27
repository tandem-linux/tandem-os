"""Exercise the opt-in checklist example in a disposable, offline login guest."""
import json
import os
import re
import time


def desktop_checks(vm, frame, save, click, chord, prefix):
    def run(program, *args):
        rc, out, err = vm["execute"](["/bin/bash", "-euc", program, "--", *args])
        if rc:
            raise RuntimeError(f"Guest review check failed ({rc}): {err.decode(errors='replace')[-500:]}")
        return out.decode().strip()

    def capture(name, pause=.6):
        time.sleep(pause)
        save(prefix+"-" + name, frame())

    def verify_text(rect, text, lang="eng", psm=6):
        for scale in ("3", "5"):
            found = run(r"""
                set -o pipefail
                grim -g "$1" -s "$4" - | tesseract stdin stdout -l "$2" --psm "$3" 2>/dev/null
            """, rect, lang, str(psm), scale)
            if text.lower() in re.sub(r"[\s.]+", "", found.lower()):
                return
        raise RuntimeError(f"Expected {text} in the {rect} review region")

    def button(box):
        # Locate a single blue action inside the expected panel. Read the
        # uncompressed compositor frame, independent of JPEG transport.
        result = run(r"""
            python3 -IB - "$@" <<'PY'
import re,subprocess,sys
x1,y1,x2,y2=map(int,sys.argv[1:])
data=subprocess.check_output(["grim","-t","ppm","-"])
header=re.match(rb"P6\s+1440\s+900\s+255\s",data)
pixels=data[header.end():]
hits=[]
for y in range(y1,y2):
    line=pixels[(y*1440+x1)*3:(y*1440+x2)*3]
    for color in ("326cb5","225ca8"):
        for match in re.finditer(b"(?:"+re.escape(bytes.fromhex(color))+b"){50,}",line):
            hits.append((y,x1+(match.start()+match.end())//6,(match.end()-match.start())//3))
assert hits, 'No primary button in the expected area'
width=max(hit[2] for hit in hits)
# Center on intact scanlines above/below the text, not the two coloured
# margins either side of the label.
ys,xs=zip(*[(y,x) for y,x,w in hits if w>=width-10])
assert 22<=max(ys)-min(ys)<=42 and max(xs)-min(xs)<75, "Ambiguous approval"
print(sorted(xs)[len(xs)//2],(min(ys)+max(ys))//2)
PY
        """, *map(str, box))
        x, y = map(int, result.split())
        print("Visible action", x, y, flush=True)
        return x, y

    def setup_index():
        chord("ctrl", "shift", "j")
        capture("01-search", 1)
        click(455, 536)
        time.sleep(1.1)
        click(837, 599)
        time.sleep(.7)
        click(238, 661)
        verify_text("465,64 180x44", "Pictures", psm=7)
        click(258, 743)
        click(547, 482)
        capture("02-index")
        verify_text("500,342 271x32", "Pictures", psm=7)
        click(906, 599)
        time.sleep(6)
        run("for i in {1..8}; do pgrep -xu tandem tesseract >/dev/null || break; sleep 1; done")

    return run, capture, verify_text, button, setup_index


def exercise(vm, frame, save, click, chord):
    run, capture, verify_text, button, setup_index = desktop_checks(vm, frame, save, click, chord, "review")

    def verify(phase):
        return json.loads(run(r"""
            python3 -IB - "$1" "$2" <<'PY'
import hashlib,json,re,sys,subprocess
from pathlib import Path
phase=sys.argv[1]
sdk=Path('/opt/tandem/sdk/python')
key='net.example.Travel'
package=Path('/usr/lib/tandem/checklists')/key
profile="tandem.checklist.v2"
files={name:(sdk/name) for name in ("inbox.py","tandem_aci.py")}
files["provider.py"]=package/"provider.py"
assert files["provider.py"].read_bytes()==(sdk/"reviewable_inbox.py").read_bytes()
hashes={name:hashlib.sha256(p.read_bytes()).hexdigest() for name,p in files.items()}
def digest(data):
    return hashlib.sha256(json.dumps(data,sort_keys=True).encode()).hexdigest()
assert json.loads((package/"app.json").read_text())==dict(
    id=key, name="出行备忘",profile=profile,sha256=hashes["provider.py"])
store=Path.home()/(".local/share/tandem-checklist-"+key)
assert not Path(".local/share/tandem-inbox/inbox.sqlite3").exists()
assert not Path("Documents/Tandem").exists()
settings=Path(".config/tandem/desktop.ini")
lines=settings.read_text().splitlines() if settings.is_file() else []
def read(key,default):
    rows=[s.split("=",1)[1] for s in lines if s.startswith(key+"=")]
    if not rows: return default
    value,=rows
    if value.startswith('"'):
        value=json.loads(re.sub(r"(?<!\\)\\x([0-9a-fA-F]{1,4})",lambda m:r"\u"+m[1].zfill(4),value))
    return json.loads(value)
assert not any(row.get('taskId') for row in read("tandem.files.v1",[]))
lists=[row for row in read("tandem.native.wishes.v1",{}).values() if row.get("taskId")]
result={}
if phase=="empty":
    assert not lists
else:
    if phase in ("followup","archived"):
        assert len(lists)==2
        doc,=[entry for entry in lists if entry.get("taskInboxRequested")]
        added,=[entry for entry in lists if entry["id"]!=doc["id"]]
        assert added["taskId"]!=doc["taskId"] and added["title"]=="跟进 · "+doc["title"]
        assert "taskChecklistTarget" not in added and "taskInboxRequested" not in added
        box,=[p["component"]["CheckBox"] for p in added["components"] if "CheckBox" in p["component"]]
        assert box["label"]["literalString"]=="补交住宿明细"
        assert added["data"][box["value"]["path"]] is False
        assert added["taskStatus"]==("created" if phase=="followup" else "undone")
        result["followup"]=digest({k:v for k,v in added.items() if k not in ("modified","taskStatus")})
    else:
        doc,=lists
    assert doc["taskInboxRequested"] is True and doc["taskStatus"]=="created"
    assert doc["taskChecklistTarget"]==dict(id=key,name="出行备忘",binding=digest([key,"出行备忘",profile,hashes]))
    checks=[p["component"]["CheckBox"] for p in doc["components"] if "CheckBox" in p["component"]]
    assert len(checks)==2 and all(doc["data"][c["value"]["path"]] is False for c in checks)
    items=[c["label"]["literalString"] for c in checks]
    for name in ("差旅报销-交通凭证.png","差旅报销-住宿凭证.png"):
        assert any(label.endswith(name) for label in items)
    result["original"]=digest(doc)
if sys.argv[2]=="1":
    deliveries=read("tandem.deliveries.v1",[])
    if phase in ("empty","draft"):
        assert not deliveries
    else:
        assert deliveries==[dict(taskId=doc["taskId"],listId=doc["id"],app=doc["taskChecklistTarget"])]
if phase in ("empty","draft"):
    assert not (store/"inbox.sqlite3").exists()
else:
    cmd=[sys.executable,"-IB",sdk/"reviewable_inbox.py"]
    row=json.loads(subprocess.check_output([*cmd,"list",store]))
    assert row["count"]==2 and row["title"]==doc["title"]
    if phase in ("changed","followup","archived"):
        items[0]="补交住宿明细"
        assert row["status"]=="changed" and row["version"]==2
    else:
        assert row["status"]=="created" and row["version"]==1
    assert row["items"]==items
    result["copy"]=digest(row)
    if phase=="edit":
        items[0]="补交住宿明细"
        subprocess.run([*cmd,"edit",store,row["op_id"],"--if-version","1"],
                       input=json.dumps(dict(title=row["title"],items=items)).encode(),
                       stdout=subprocess.DEVNULL,check=True)
print(json.dumps(result))
PY
        """, phase, os.environ.get("TANDEM_QA_DELIVERIES","0")))

    run('test "$(ls /sys/class/net)" = lo; test "$(id -un)" = tandem')
    verify("empty")
    setup_index()
    chord("ctrl", "shift", "k")
    time.sleep(1)
    prompt = "把差旅报销截图交给出行备忘"
    run('printf %s "$1" | wl-copy >/dev/null 2>&1', prompt)
    chord("ctrl", "v")
    time.sleep(.6)
    chord("ctrl", "a")
    chord("ctrl", "c")
    time.sleep(.4)
    if run("timeout 4 wl-paste -n") != prompt:
        raise RuntimeError("Assistant input did not match the requested goal")
    chord("end")
    chord("ret")
    capture("03-plan", 4)
    verify("empty")
    x, y = button((415, 248, 650, 345))
    verify_text(f"624,{y-33} 190x26", "netexampletravel", psm=7)
    click(x, y)
    capture("04-permission", 1.5)
    verify_text("435,370 190x33", "Pictures", psm=7)
    verify_text("395,420 350x29", "出行备忘", "chi_sim", 7)
    verify("empty")
    click(*button((860, 505, 1060, 570)))
    capture("05-results", 3)
    click(*button((870, 599, 1060, 669)))
    capture("06-approve")
    verify_text("395,270 350x30", "出行备忘", "chi_sim", 7)
    verify("empty")
    click(*button((865, 660, 1060, 720)))
    capture("07-checklist", 2.5)
    original = verify("draft")["original"]
    click(*button((810, 535, 1030, 601)))
    capture("08-copy-review", 3)
    verify_text("550,232 186x34", "netexampletravel", psm=7)
    if verify("draft")["original"] != original:
        raise RuntimeError("The original changed before approval")
    if os.environ.get("TANDEM_QA_PROVIDER_ISOLATION")=="1":
        # Only the new private guest. Check the running provider while the
        # desktop is waiting for confirmation, without logging launch data.
        run(r"""
            test -f /opt/tandem/tools/checklist_sandbox.py
            test -f /opt/tandem/tools/checklist_runtime.py
            python3 -IB - <<'PY'
import os
from pathlib import Path
targets=[]
for proc in Path("/proc").glob("[0-9]*"):
    try:
        if proc.stat().st_uid!=os.getuid() or (proc/"comm").read_text().strip()!="app-python":
            continue
        mounts=dict((row.split()[4],row.split()[5].split(",")) for row in (proc/"mountinfo").read_text().splitlines())
    except (FileNotFoundError,ProcessLookupError):
        continue
    if "/app/provider.py" in mounts:
        targets.append((proc,mounts))
assert len(targets)==1, "Missing isolated checklist process"
proc,mounts=targets[0]
for point in ("/","/app/provider.py","/app/inbox.py","/app/tandem_aci.py","/r/aci/manager.sock"):
    assert "ro" in mounts[point], "Expected read-only runtime"
assert "rw" in mounts["/data"]
for namespace in ("mnt","net","pid"):
    assert not (proc/"ns"/namespace).samefile(Path("/proc/self/ns")/namespace)
PY
        """)
        print("PASS third-party runtime, private namespaces and dedicated data mount before approval",flush=True)
    click(*button((825, 500, 1030, 696)))
    capture("09-created", 2)
    saved = verify("created")
    click(*button((434, 340, 650, 550)))
    capture("10-same", 2)
    if verify("edit") != saved:
        raise RuntimeError("First review changed a checklist")
    changed = verify("changed")
    click(*button((793, 530, 1030, 750)))
    capture("11-differences", 2)
    verify_text("701,272 352x344", "补交住宿明细", "chi_sim")
    if verify("changed") != changed or changed["original"] != original:
        raise RuntimeError("Comparison modified an application")
    if os.environ.get("TANDEM_QA_SAVE_COPY")=="1":
        # The sole unmatched copy row is the first item in this 1440x900
        # fixture. A match alone must not select or persist any content.
        click(953,511)
        capture("12-selected")
        click(*button((795,548,1030,745)))
        capture("13-followup-preview",2)
        verify_text("461,281 515x225","补交住宿明细","chi_sim")
        if verify("changed")!=changed:
            raise RuntimeError("Preview changed an application")
        click(*button((830,401,1005,561)))
        capture("14-followup-receipt",2)
        created=verify("followup")
        if {k:created[k] for k in changed}!=changed:
            raise RuntimeError("Original or application copy changed during save")
        x,y=button((901,439,1050,593))
        click(x-88,y)
        capture("15-followup-undone",2)
        if verify("archived")!=created:
            raise RuntimeError("Undo changed more than the follow-up record")
        print("PASS one selected difference, independent preview, separate receipt and isolated undo",flush=True)
        return
    chord("esc")
    capture("12-closed", 1)
    if verify("changed") != changed:
        raise RuntimeError("Closing the panel modified an application")
    print("PASS named goal, separate approvals, exact original, same-count user edit and read-only review", flush=True)
    if os.environ.get("TANDEM_QA_LIST_HISTORY")=="1":
        chord("ctrl","shift","k")
        time.sleep(1.1)
        run('printf %s "$1" | wl-copy >/dev/null 2>&1',"这份清单交给了哪些应用？")
        chord("ctrl","v")
        time.sleep(.5)
        chord("ret")
        capture("direct-01-deliveries",1.4)
        verify_text("401,388 322x104","netexampletravel")
        verify_text("402,441 232x56","尚未核对","chi_sim")
        click(983,450)
        capture("direct-02-status",2)
        verify_text("402,441 232x56","副本已修改","chi_sim")
        chord("esc")
        capture("direct-03-list")
        if verify("changed")!=changed:
            raise RuntimeError("Reading status from the current list changed a copy")
        print("PASS active-list question, no implicit lookup, separate third-party status",flush=True)
    if os.environ.get("TANDEM_QA_DELIVERIES")=="1":
        chord("ctrl","shift","j")
        capture("13-receipt",1)
        click(951,242)
        capture("14-deliveries")
        verify_text("401,388 322x104","netexampletravel")
        click(983,450)
        capture("15-status",2)
        verify_text("402,441 232x56","副本已修改","chi_sim")
        chord("esc")
        capture("16-back")
        if verify("changed")!=changed:
            raise RuntimeError("Delivery status altered the original or its copy")
        print("PASS on-demand third-party status and back without changing either application",flush=True)
