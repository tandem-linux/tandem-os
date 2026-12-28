"""Selected note lines, a local checklist and its separately approved Markdown copy."""
import json
import os
import re
import runpy
import time


def exercise(vm, frame, save, click, chord):
    state = vm.get("state")
    if not (vm.get("action") == "qa-lock-only" and os.environ.get("TANDEM_VM_LOGIN") == "sddm"
            and os.environ.get("TANDEM_VM_NETWORK") == "none"
            and os.environ.get("TANDEM_QA_DESKTOP") == "note-list"
            and re.fullmatch(r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}", str(state))
            and os.environ.get("TANDEM_VM_STATE_DIR") == str(state) and state.resolve() == state
            and (state/"path").read_text() == str(state/"run")+"\n"):
        raise RuntimeError("Expected lab-lock's disposable offline SDDM fixture")
    helpers = runpy.run_path("tests/guest-review.py")["desktop_checks"]
    run, capture, _, button, _ = helpers(vm, frame, save, click, chord, "note-list")
    run(r"""
        test "$(id -un)" = tandem
        test "$HOME" = /home/tandem
        test "$(ls /sys/class/net)" = lo
        test -x /opt/tandem/tandem-tasks
        test -f /opt/tandem/sdk/python/markdown_tasks.py
        test ! -e Documents/Tandem
    """)

    def check(phase):
        # Keep the complete note, checklist and copy in the guest. Compare
        # independent fingerprints after each step, including both undos.
        return json.loads(run(r"""
            python3 -IB - "$1" <<'PY'
import hashlib,json,re,stat,sys,uuid
from pathlib import Path
phase=sys.argv[1]
lines=Path(".config/tandem/desktop.ini").read_text().splitlines()
def read(key,default):
    values=[s.partition("=")[2] for s in lines if s.startswith(key+"=")]
    if not values:return default
    raw,=values
    if raw.startswith('"'):
        raw=json.loads(re.sub(r"(?<!\\)\\x([0-9a-fA-F]{1,4})",lambda m:r"\u"+m[1].zfill(4),raw))
    return json.loads(raw)
def digest(value):
    return hashlib.sha256(json.dumps(value,sort_keys=True).encode()).hexdigest()
library=read("tandem.files.v1",[])
assert not any(n.get("taskId") for n in library)
note,=[n for n in library if n["name"]=="Cabinet"]
assert note["type"]=="note" and not note["trashed"] and note["text"]=="ORANGE\n  MAPLE  \n\nRIVER\nMAPLE"
docs=[d for d in read("tandem.native.wishes.v1",{}).values() if d.get("taskId")]
history=read("tandem.deliveries.v1",[])
root=Path("Documents/Tandem")
assert not Path(".local/share/tandem-inbox/inbox.sqlite3").exists()
assert not any(Path(".cache/tandem/file-index").glob("local-v1.sqlite*"))
result=[digest(library)]
if phase in ("empty","saved"):
    assert not history and not root.exists()
if phase=="empty":
    assert not docs
else:
    doc,=docs
    op=doc["taskId"]
    assert str(uuid.UUID(op,version=4))==op
    assert doc["title"]=="手记清单 · MAPLE"
    boxes=[r["component"]["CheckBox"] for r in doc["components"] if "CheckBox" in r["component"]]
    assert [b["label"]["literalString"] for b in boxes]==["MAPLE","RIVER","MAPLE"]
    assert all(doc["data"][b["value"]["path"]] is False for b in boxes)
    assert not any(s in json.dumps(doc) for s in ("Cabinet","ORANGE",note["id"]))
    sdk=Path("/opt/tandem/sdk/python")
    files={k:hashlib.sha256((sdk/v).read_bytes()).hexdigest() for k,v in
           [("inbox.py","inbox.py"),("tandem_aci.py","tandem_aci.py"),("provider.py","markdown_tasks.py")]}
    key,title="org.tandem.Markdown","Markdown 清单"
    app=dict(id=key,name=title,binding=digest([key,title,files]))
    if phase=="undone":
        assert doc["taskStatus"]=="undone" and "taskInboxRequested" not in doc and "taskChecklistTarget" not in doc
    else:
        assert doc["taskStatus"]=="created" and doc["taskInboxRequested"] is True and doc["taskChecklistTarget"]==app
    result.append(digest({k:v for k,v in doc.items()
                          if k not in ("taskStatus","modified","taskInboxRequested","taskChecklistTarget")}))
    if phase!="saved":
        assert history==[dict(taskId=op,listId=doc["id"],app=app)]
        path=(root if phase=="published" else root/"archive")/(op+".md")
        assert list(root.rglob("*.md"))==[path] and not path.is_symlink()
        info=path.stat()
        assert stat.S_IMODE(info.st_mode)==0o600 and info.st_nlink==1
        assert path.read_bytes()=="# 手记清单 · MAPLE\n\n- [ ] MAPLE\n- [ ] RIVER\n- [ ] MAPLE\n".encode()
        result.append(digest([history,info.st_dev,info.st_ino,info.st_mtime_ns]))
print(json.dumps(result))
PY
        """, phase))

    def paste(text):
        run('printf %s "$1" | wl-copy >/dev/null 2>&1', text)
        chord("ctrl", "v")
        time.sleep(.45)

    def ask(text):
        chord("ctrl", "shift", "k")
        time.sleep(.9)
        paste(text)
        chord("ret")

    def primary(name, box, delay=1.2):
        time.sleep(delay)
        deadline = time.monotonic()+9
        while True:
            try:
                point = button(box)
                save("note-list-"+name, frame())
                return point
            except RuntimeError as exc:
                if "No primary button" not in str(exc) or time.monotonic() >= deadline:
                    raise
                time.sleep(.35)

    click(574, 837)  # Notes in the factory Dock
    click(233, 19)   # File menu
    click(321, 66)   # New note
    paste("Cabinet")
    chord("ret")
    time.sleep(.3)
    paste("ORANGE\n  MAPLE  \n\nRIVER\nMAPLE")
    capture("01-note")
    original = check("empty")
    # Leave the first line outside the selection. Keep the blank line,
    # surrounding spaces and repeated last line in the source note.
    for keys in [("ctrl","home"), ("down",), ("ctrl","shift","end")]:
        chord(*keys)
        time.sleep(.25)
    capture("02-range")
    ask("把手记选中的文字交给 Markdown 清单")
    click(*primary("03-plan",(460,250,642,379)))
    read = primary("04-read",(841,226,983,335))
    assert check("empty")==original
    run("! pgrep -xu tandem tandem-tasks >/dev/null")
    click(*read)
    commit = primary("05-review",(838,337,983,450))
    run("pgrep -u tandem -fx '/opt/tandem/tandem-tasks --followup' >/dev/null")
    assert check("empty")==original
    click(*commit)
    review = primary("06-receipt",(804,520,979,607))
    saved = check("saved")
    assert saved[:1]==original
    click(*review)
    confirm = primary("07-delivery",(858,570,1015,697),2)
    assert check("saved")==saved
    run(r"""
        host=$(pgrep -u tandem -fx '/usr/bin/python3 -IB /opt/tandem/tools/inbox_host\.py')
        [[ $host =~ ^[0-9]+$ ]]
        pgrep -P "$host" -fx '/opt/tandem/aci-manager --uds-only' >/dev/null
    """)
    click(*confirm)
    capture("08-published",2)
    published = check("published")
    assert published[:2]==saved
    click(954,524)  # 撤销并归档 in the 1440x900 Markdown status footer
    capture("09-archive",2)
    assert check("archived")==published
    chord("esc")
    time.sleep(.8)
    ask("继续上次任务")
    x,y = primary("10-return",(804,520,979,607))
    assert check("archived")==published
    click(x+3,y-65)  # 撤销清单 on this exact receipt
    capture("11-undone",2)
    assert check("undone")==published
    print("PASS selected note lines, separate ACI list and Markdown approval, archive and local undo, original intact",
          flush=True)
