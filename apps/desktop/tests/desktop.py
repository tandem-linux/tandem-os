#!/usr/bin/env python3
"""Drive the real full-screen Qt window at 1440x810 in an isolated profile. No model or internet required."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument("theme", choices=["light","dark"], default="light", nargs="?")
parser.add_argument("--output", type=Path, help="Directory for PNG captures")
args=parser.parse_args()
exe=Path(__file__).resolve().parents[1]/"run.sh"
config=tempfile.TemporaryDirectory()
folder=args.output or Path(tempfile.mkdtemp(prefix="tandem-images-"))
folder.mkdir(parents=True,exist_ok=True)
print("Captures",folder)
env=dict(os.environ, XDG_CONFIG_HOME=config.name, QT_SCALE_FACTOR="1", QT_AUTO_SCREEN_SCALE_FACTOR="0")
cmd=[str(exe),"--inspect","--offline","--"+args.theme]
def start():
    return subprocess.Popen(cmd,env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
def run(action,**fields):
    app.stdin.write(json.dumps(dict(action=action,**fields))+"\n")
    app.stdin.flush()
    if action=="quit":return
    line=app.stdout.readline()
    if not line:raise RuntimeError("Unexpected exit, code "+str(app.poll()))
    return json.loads(line)
def wait_for(predicate,timeout=6):
    deadline=time.monotonic()+timeout
    while time.monotonic()<deadline:
        if predicate():return
        time.sleep(.08)
    raise TimeoutError(run("state"))
def find(name):
    for obj,label,x,y,*_ in reversed(run("items")):
        if obj==name or label==name:return x,y
    raise AssertionError((name,run("state")))
def click(name,delay=.4):
    x,y=name if isinstance(name,tuple) else find(name)
    run("move",x=x,y=y)
    time.sleep(.05)
    run("press",x=x,y=y)
    time.sleep(.05)
    run("release",x=x,y=y)
    time.sleep(delay)
def text(value):
    run("text",text=value)
    time.sleep(.14)
def key(value,mod=0):
    run("key",key=value,mod=mod)
    time.sleep(.32)
def photo(label,**expected):
    time.sleep(.15)
    path=folder/(label+"-"+args.theme+".png")
    s=run("capture",file=str(path.resolve()))
    print(label,s["active"],s["panel"],flush=True)
    assert path.exists() and path.stat().st_size>1000
    assert all(s[k]==v for k,v in expected.items()),(label,s,expected)
    return s
def stop():
    if app.poll() is None:
        run("quit")
        assert app.wait(timeout=5)==0
app=start()
try:
    time.sleep(.9)
    dark=args.theme=="dark"
    photo("desktop",dark=dark,active="")
    duplicate=subprocess.run(cmd,env=env,stdin=subprocess.DEVNULL,capture_output=True,timeout=5)
    assert duplicate.returncode==3,"Second writer was not rejected"
    click("status-controls")
    photo("controls",panel="controls")
    click("control-more")
    click("control-moon")
    assert run("state")["dark"]!=dark
    click("control-moon")
    assert run("state")["dark"]==dark
    click((819,110))
    click("menu-desk")
    click("显示桌面小组件")
    click("widget-weather")
    photo("weather",widgets=True)
    click("widgetsClose")
    click("widget-calendar")
    photo("calendar",widgets=True)
    click("widgetsClose")
    click("dock-files",.8)
    photo("files",active="files")
    click("menu-view")
    click("列表视图")
    click("files-maximize")
    assert run("state")["frames"][0][8]=="max"
    click("files-maximize")
    click("files-minimize",.85)
    assert run("state")["frames"][0][6]
    click("dock-files",.85)
    click("dock-notes")
    click("menu-file")
    click("新建手记")
    text("周末去海边")
    key(0x01000004)
    text("傍晚前到灯塔，带上相机和薄外套。")
    photo("notes",active="notes")
    find("傍晚前到灯塔，带上相机和薄外套。")
    click("status-stage",.63)
    assert photo("stage",stage=True)["frames"][0][7]
    click("join-files",.73)
    photo("group",group=2)
    click("status-stage",.7)
    click("files-close")
    click("notes-close")
    click("dock-studio")
    click("studioPrompt")
    text("做一个「落日之旅」清单，包括车票、相机、薄外套")
    photo("studio")
    click("studioSubmit",1.9)
    generated=photo("list")["active"]
    assert generated.startswith("generated:")
    click("wishCheck_task")
    click("menu-wish")
    click("改造当前窗口…")
    click("studioPrompt")
    text("改成两列，再加一个 6 秒倒计时")
    click("studioSubmit",1.6)
    photo("timer",active=generated)
    find("1 / 3 项已完成")
    assert find("wishTimerDigits")[0]>find("wishCheck_task")[0]
    click("wishTimerToggle")
    click(generated+"-minimize",.92)
    click("studio-close")
    wait_for(lambda:run("state")["unread"]==1,9)
    time.sleep(.45)
    photo("notification",unread=1)
    click("dock-studio",.92)
    photo("restore",active=generated,unread=0)
    click(generated+"-close")
    click("dock-launcher")
    photo("launcher",panel="launcher")
    key(0x01000000)
    # Ctrl+Q must end the native process and release the persistent profile.
    key(ord("Q"),0x04000000)
    assert app.wait(timeout=5)==0
    app=start()
    time.sleep(.9)
    click("status-search")
    text("灯塔")
    photo("search",panel="search")
    key(0x01000004)
    assert photo("reopen",active="notes")["frames"][-1][1]=="周末去海边"
    click("status-search")
    text("落日之旅")
    key(0x01000004)
    assert run("state")["active"]==generated
    find("1 / 3 项已完成")
    print("PASS",args.theme)
finally:
    stop()
    config.cleanup()
