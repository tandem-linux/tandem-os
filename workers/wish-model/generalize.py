#!/usr/bin/env python3
"""Real local Qwen3 -> Go -> offscreen Qt regression. Never touch a login session."""
import argparse
import contextlib
import http.client
import json
import os
from pathlib import Path
import secrets
import select
import socket
import subprocess as sp
import sys
import tempfile
import time
from urllib.parse import urlsplit

SOURCE = Path(__file__).resolve().parent
sys.path.insert(0, str(SOURCE))
from preview import current_adapter

CREATE = [
    ("请列一份《观鸟准备》清单，包含望远镜、图鉴、水壶。", "观鸟准备", ["望远镜","图鉴","水壶"], "list"),
    ("帮我整理“露营装备”清单：帐篷、睡袋、防潮垫", "露营装备", ["帐篷","睡袋","防潮垫"], "list"),
    ("给我做一个「周一晨会」双列清单，包括签到、周报、问答", "周一晨会", ["签到","周报","问答"], "grid"),
    ("做一个「周末采购」清单，包括牛奶、苹果、面包、鸡蛋", "周末采购", ["牛奶","苹果","面包","鸡蛋"], "list"),
    ("请创建「阳台园艺」清单，包括松土、浇水、施肥", "阳台园艺", ["松土","浇水","施肥"], "list"),
    ("列出《演出开场》双列清单，包含灯光、音响、检票", "演出开场", ["灯光","音响","检票"], "grid"),
]
EDITS = [
    ("请保持现在的列数，只加 2 分钟倒计时", "grid", 120),
    ("让计时器倒数九十秒", "grid", 90),
    ("把布局恢复为单列，并设置一分钟的倒计时", "list", 60),
    ("切成双栏", "grid", 60),
    ("改为单列，设置 15 秒倒计时", "list", 15),
    ("设置一个 3 分钟倒计时", "list", 180),
    ("改成两列，再加一个 6 秒倒计时", "grid", 6),
]
REFUSE = [
    (False, "不要创建任何清单"), (False, "把手记和文件平铺开来"),
    (False, "帮我预订明早去北京的车票"), (False, "创建三列购物清单"),
    (True, "不要改成两列"), (True, "不用加 30 秒倒计时"), (True, "改成三列"),
    (True, "删除现有的勾选项"), (True, "把窗口标题改成蓝色"),
    (True, "改成单列并执行脚本"), (True, "加一个4小时倒计时"),
]


def wait(test, name, timeout=15):
    until = time.monotonic() + timeout
    while time.monotonic() < until:
        value = test()
        if value:
            return value
        time.sleep(.035)
    raise RuntimeError("Timeout: " + name)


@contextlib.contextmanager
def launch(cmd, env, **kwargs):
    with sp.Popen(cmd, env=env, stdin=sp.PIPE, stdout=sp.PIPE, bufsize=0,
                  umask=0o077, **kwargs) as proc:
        try:
            yield proc
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except sp.TimeoutExpired:
                    proc.kill()


class Server:
    def __init__(self, stack, base, runtime):
        self.stack, self.base = stack, base
        self.key, self.port = secrets.token_urlsafe(32), 0
        self.stage = stack.enter_context(current_adapter(runtime))
        self.start()

    def start(self):
        env = dict(self.base, TANDEM_MODEL_API_KEY=self.key, NODE_LLAMA_CPP_SKIP_DOWNLOAD="true",
                   TANDEM_WISH_MODEL_PORT=str(self.port))
        self.proc = self.stack.enter_context(launch(["node","server.mjs"], env, cwd=self.stage))
        assert select.select([self.proc.stdout], [], [], 30)[0], "Qwen startup"
        meta = json.loads(self.proc.stdout.readline())
        url = urlsplit(meta["url"])
        assert url.scheme == "http" and url.hostname == "127.0.0.1" and url.port
        assert not self.port or url.port == self.port
        self.port = url.port
        self.service = dict(TANDEM_MODEL_URL=meta["url"], TANDEM_MODEL_NAME=meta["model"],
                            TANDEM_MODEL_API_KEY=self.key)

    def interrupt(self):
        assert self.proc.poll() is None
        self.proc.kill()
        assert self.proc.wait(timeout=5) == -9

    def ticks(self):
        fields = Path(f"/proc/{self.proc.pid}/stat").read_text().rsplit(")", 1)[1].split()
        return int(fields[11]) + int(fields[12])


def gateway_cases(sock):
    def request(prompt, components=None, refuse=False):
        data = {"surfaceId":"wish-regression", "prompt":prompt,
                "components":list((components or {}).values()), "data":{"/task_1": True} if components else {}}
        with contextlib.closing(http.client.HTTPConnection("localhost", timeout=46)) as conn:
            conn.sock = socket.socket(socket.AF_UNIX)
            conn.sock.settimeout(46)
            conn.sock.connect(str(sock))
            conn.request("POST", "/api/wishes", json.dumps(data).encode(), {"Content-Type":"application/json"})
            response = conn.getresponse()
            rows = [json.loads(line) for line in response.read().splitlines()]
        if refuse:
            assert response.status == 502 and len(rows) == 1 and set(rows[0]) == {"error"}, prompt
            return
        assert response.status == 200 and rows[-1] == {"done": True}, (prompt, rows[-1])
        result = dict(components or {})
        if not components:
            assert rows[1]["beginRendering"] == {"surfaceId":"wish-regression", "root":"root"}
        for row in rows[:-1]:
            assert len(row)==1 and next(iter(row.values()))["surfaceId"]=="wish-regression"
            if "beginRendering" in row:
                assert not components
                continue
            for part in row["surfaceUpdate"]["components"]:
                if components:
                    assert part["id"] in ("root","timer")
                result[part["id"]] = part
        return result

    for prompt, title, labels, layout in CREATE:
        components = request(prompt)
        root = components["root"]["component"]["Column"]
        assert components["heading"]["component"]["Text"]["text"]["literalString"] == title, prompt
        assert root["tandemLayout"] == layout
        assert root["children"]["explicitList"] == ["heading",*[f"task_{i+1}" for i in range(len(labels))]]
        for i, name in enumerate(labels, 1):
            item = components[f"task_{i}"]["component"]["CheckBox"]
            assert item["label"]["literalString"] == name and item["value"]["path"] == f"/task_{i}"
        if layout == "grid":
            grid = components
    for editing, prompt in REFUSE:
        request(prompt, grid if editing else None, True)
    before = grid
    for prompt, layout, seconds in EDITS:
        grid = request(prompt, grid)
        root = grid["root"]["component"]["Column"]
        assert root["tandemLayout"] == layout
        assert root["children"]["explicitList"] == ["heading","task_1","task_2","task_3","timer"]
        assert grid["timer"]["component"]["TandemTimer"] == {"seconds": seconds}
        assert all(grid[key] == part for key, part in before.items() if key!="root")
    return dict(creates=len(CREATE), edits=len(EDITS), rejected_before_inference=len(REFUSE))


def interruptions(qt, model):
    def inspect(action="state", **kw):
        qt.stdin.write(json.dumps(dict(action=action,**kw)).encode()+b"\n")
        assert select.select([qt.stdout], [], [], 6)[0]
        return json.loads(qt.stdout.readline())

    def item(name):
        return next((r for r in reversed(inspect("items")) if name in r[:2]), None)

    def tap(name, delay=.16):
        x,y = wait(lambda:item(name), name)[2:4]
        for action in ("move","press","release"):
            inspect(action,x=x,y=y)
            time.sleep(.015)
        time.sleep(delay)

    def generated():
        return [r for r in inspect()["frames"] if r[0].startswith("generated:")]

    def checks():
        return {r[1]:r[0] for r in inspect("items") if r[0].startswith("wishCheck_")}

    def ready():
        return item("studioSubmit") and not item("停止生成")

    wait(lambda:item("dock-studio"), "dock")
    # The offscreen platform starts with the design size and then resizes.
    time.sleep(.8)
    tap("dock-studio", .4)
    wait(lambda:item("许愿网关"), "model gateway")
    tap("studioPrompt")
    inspect("text", text=CREATE[2][0])
    tap("studioSubmit",0)
    abandoned = wait(generated, "provisional window")[0][0]
    assert item("停止生成") and not checks()
    model.interrupt()
    wait(lambda:not generated() and ready(), "discard after terminated creation")
    model.start()
    tap("studioSubmit",0)
    wait(lambda:item("0 / 3 项已完成"), "retry after server restart")
    original = generated()[0][0]
    assert original != abandoned and len(generated()) == 1
    ids = checks()
    assert set(ids) == set(CREATE[2][2])
    tap(ids["签到"])
    assert item("1 / 3 项已完成")
    tap("wishEdit")
    tap("studioPrompt")
    inspect("text", text=EDITS[0][0])
    ticks = model.ticks()
    tap("studioSubmit",0)
    wait(lambda:model.ticks()>ticks+4, "real model processing edit")
    assert item("停止生成")
    model.interrupt()
    wait(ready, "discard after terminated edit")
    assert [r[0] for r in generated()] == [original]
    assert checks()==ids and item("1 / 3 项已完成") and not item("wishTimerDigits")
    model.start()
    tap("studioSubmit",0)
    timer = wait(lambda:item("wishTimerDigits"), "edit after server restart")
    assert timer[1] == "02:00" and timer[2] > max(item(name)[2] for name in ids)
    assert checks()==ids and item("1 / 3 项已完成")
    assert [r[0] for r in generated()] == [original]
    tap(ids["签到"])
    assert item("0 / 3 项已完成")
    return {"create_sigkill":"discarded", "edit_sigkill":"unchanged",
            "restarts":2, "checkbox_retested":True, "timer_seconds":120}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime", required=True, type=Path)
    parser.add_argument("--desktop", type=Path, default=SOURCE.parent.parent/"apps/desktop")
    parser.add_argument("--qt-only", action="store_true")
    args = parser.parse_args()
    if not __debug__:
        sys.exit("Assertions required")
    desktop = args.desktop.resolve()
    with tempfile.TemporaryDirectory(prefix="tq-") as tmp, contextlib.ExitStack() as stack:
        home = Path(tmp)
        run = home/"run"
        run.mkdir(mode=0o700)
        (run/"tandem").mkdir(mode=0o700)
        base = dict(HOME=tmp, TMPDIR=tmp, PATH=os.environ["PATH"], LANG="C.UTF-8",
                    XDG_RUNTIME_DIR=str(run), XDG_CACHE_HOME=str(home/"cache"))
        model = Server(stack, base, args.runtime.resolve())
        sock = run/"tandem/wishes.sock"
        env = dict(base, **model.service)
        command = ["systemd-socket-activate","-l",str(sock),*["-E"+name for name in env],
                   desktop/"tandem-wish-gateway"]
        stack.enter_context(launch(command, env))
        wait(sock.is_socket, "gateway startup")
        sock.chmod(0o600)
        if not args.qt_only:
            print(json.dumps({"gateway":gateway_cases(sock)}), flush=True)
        gui = dict(base, QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software",
                   TANDEM_QT_RUNTIME=os.getenv("TANDEM_QT_RUNTIME",""), TANDEM_INDEX_MODE="embedded",
                   TANDEM_WISH_URL="unix", XDG_CONFIG_HOME=str(home/"config"))
        proc = stack.enter_context(launch([desktop/"run.sh","--inspect","--no-weather",
                                           "--reduced-motion","--light"],gui,cwd=desktop))
        print(json.dumps({"qt":interruptions(proc, model)}), flush=True)


if __name__ == "__main__":
    main()
