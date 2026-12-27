#!/usr/bin/env python3
"""Offscreen integration test. Never starts an MCP server, --inspect or an Agent."""
from pathlib import Path
from jsonschema import Draft202012Validator as Schema
import argparse, json, os, shutil, subprocess, tempfile

here = Path(__file__).resolve().parent
p = argparse.ArgumentParser()
p.add_argument("--app", type=Path, default=here.parents[1]/"apps"/"desktop", help="unpacked tandem OS 3.0 app or compiled source tree")
root = p.parse_args().app.resolve()
with tempfile.TemporaryDirectory(prefix="tandem-projection-") as name:
    tmp = Path(name)
    for sub in ["home","config","data","cache","run"]:
        (tmp/sub).mkdir(mode=0o700)
    for prog in ["run.sh","tandem-os"]:
        shutil.copy2(root/prog, tmp/prog)
    shutil.copytree(root/"qml", tmp/"qml")
    (tmp/"assets").symlink_to(root/"assets", target_is_directory=True)
    for i, asset in enumerate(["wallpaper-light.jpg","icons/notes.png","wallpaper-dark.jpg"]):
        shutil.copyfile(root/"assets"/asset, tmp/"home"/f"private-marker-{i}{Path(asset).suffix}")
    shutil.copyfile(here/"Context.js", tmp/"qml/Context.js")
    shutil.copyfile(here/"AppFunctions.js", tmp/"qml/AppFunctions.js")
    manifest = json.loads((here/"app-functions.json").read_text())
    handlers = {p["appId"]+"."+f["id"]:f for p in manifest["providers"] for f in p["functions"]}
    assert len(handlers)==4
    for handler in handlers.values():
        for key in ("inputSchema","outputSchema"):
            Schema.check_schema(handler[key])
    widget = tmp/"qml/Widgets.qml"
    source=widget.read_text()
    base="readonly property var photoList:albumQuery?albumPhotos:widgetBackend.photos"
    assert source.count(base)==1
    widget.write_text(source.replace(base, """property var reviewPhotos:[]
    property int reviewRevision:0
    onReviewPhotosChanged:reviewRevision++
    Connections { target:widgets; function onShownChanged(){ widgets.reviewRevision++ } }
    readonly property var photoList:reviewPhotos.length?reviewPhotos:albumQuery?albumPhotos:widgetBackend.photos"""))
    view = tmp/"qml/DiskView.qml"
    source = view.read_text()
    assert source.count("    id:v\n")==1
    view.write_text(source.replace("    id:v\n","""    id:v
    property double reviewSelectionRevision:0
    // Observe without replacing the view's own selection/revocation handlers.
    Connections {
        target:v
        function onSelectedChanged(){ v.reviewSelectionRevision++ }
        function onPlaceChanged(){ v.reviewSelectionRevision++ }
        function onRowsChanged(){ v.reviewSelectionRevision++ }
        function onCurrentChanged(){ v.reviewSelectionRevision++ }
    }
"""))
    qml = tmp/"qml/Main.qml"
    src = qml.read_text()
    assert src.count("    id: desk\n")==1
    qml.write_text('import "Context.js" as Review\nimport "AppFunctions.js" as Dispatch\n'+src.replace("    id: desk\n","    id: desk\n"+(here/"probe.qml.inc").read_text().replace("MANIFEST_JSON",json.dumps(manifest))))
    env = dict(HOME=str(tmp/"home"),XDG_RUNTIME_DIR=str(tmp/"run"),
        XDG_CONFIG_HOME=str(tmp/"config"),XDG_CACHE_HOME=str(tmp/"cache"),XDG_DATA_HOME=str(tmp/"data"),
        DBUS_SESSION_BUS_ADDRESS="unix:path="+str(tmp/"no-bus"), DBUS_SYSTEM_BUS_ADDRESS="unix:path="+str(tmp/"no-bus"),
        PATH="/usr/bin:/bin", LANG="C.UTF-8",GIO_USE_VFS="local",QT_QPA_PLATFORM="offscreen",
        QT_QUICK_BACKEND="software",QT_SCALE_FACTOR="0.56",QML_DISABLE_DISK_CACHE="1")
    if (root/"runtime").is_dir():env["TANDEM_QT_RUNTIME"]=str(root/"runtime")
    elif os.environ.get("TANDEM_QT_RUNTIME"):env["TANDEM_QT_RUNTIME"]=os.environ["TANDEM_QT_RUNTIME"]
    try:
        done = subprocess.run([str(tmp/"run.sh"),"--fresh","--offline","--reduced-motion"],
            cwd=tmp,env=env,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,
            timeout=12,text=True)
    except subprocess.TimeoutExpired as ex:
        raise RuntimeError((ex.output or b"")[-400:]) from None
    lines = [line.partition("TANDEM_REVIEW ")[2] for line in done.stdout.splitlines() if "TANDEM_REVIEW " in line]
    assert done.returncode==0 and len(lines)==1,done.stdout[-500:]
    report = json.loads(lines[0])
    expected = {"app":"files","view":"folder","selection":{"count":2,"kind":"photo"}}
    assert report["focus"]==report["reselected"]==expected
    assert report["offered"]==["files.getSelection"]
    for key in ["noGrant","locked","lockUnknown","inactive","otherApp"]:assert report[key] is None
    for key in ["notGranted","unknown"]: assert report[key]=="UNAVAILABLE"
    assert report["required"]=="CONFIRMATION_REQUIRED" and report["injected"]=="INVALID_INPUT"
    assert report["stale"]=="STALE_CONTEXT"
    assert report["regressions"] == {
        "sameSelectionRestored":"STALE_CONTEXT",
        "viewRefreshed":"STALE_CONTEXT",
        "sessionLockedThenUnlocked":"INVALID_REF",
        "sessionDeactivatedThenRestored":"INVALID_REF",
        "grantRevoked":"UNAVAILABLE",
        "grantRevokedAndRestored":"INVALID_REF"
    }, report["regressions"]
    for key in ["denied","replayed","undoReplayed"]:assert report[key]=="INVALID_REF"
    assert report["pinned"] and report["photoCount"]==2 and report["afterUndo"] is False
    assert [c["id"] for c in report["calls"]]==list(handlers)
    assert len(report["discovery"])==len(handlers)
    for call,offered in zip(report["calls"],report["discovery"]):
        assert call["id"] in offered and set(offered) <= set(handlers)
    for c in report["calls"]:
        row=handlers[c["id"]]
        Schema(row["inputSchema"]).validate(c["input"])
        Schema(row["outputSchema"]).validate(c["result"])
    for forbidden in ("private-marker",name,"image://","file://","/home/"):
        assert forbidden not in lines[0]
    print(json.dumps(report,ensure_ascii=False,indent=2))
