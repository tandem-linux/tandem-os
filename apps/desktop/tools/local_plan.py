"""One prompt in, one bounded enum out. The worker never inherits MCP or Qt."""
from contextlib import ExitStack
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import resource
import select
import stat
import subprocess as sp
from time import monotonic

MODEL = "Qwen3-0.6B-Q4_K_M.gguf"
SHA256 = "ac2d97712095a558e31573f62f466a3f9d93990898b0ec79d7c974c1780d524a"
SCRIPT = Path(__file__).with_name("intent.mjs")
TASKS = {"split-album", "split", "album", "status", "reject"}


class ModelBusy(Exception):
    """Another cooperating local job is already using these weights."""


def lock_model(fd):
    # Lock the already pinned file, not a pathname supplied by a caller.
    # This also covers check-only jobs and multiple login runtime directories.
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        raise ModelBusy from None


# Classify only complete requests, even for read-only access. A keyword such
# as "应用" also occurs in unrelated requests like "常用应用推荐".
_NOW = r"(?:当前|现在|这会儿|目前|此刻)"
_LOOK = r"(?:查看|看看|看一下|看下|查一下|查下|查询|显示一下|显示|列出|列一下|告诉我)"
_OBJECT = r"(?:窗口|应用)"
_POSITION = rf"(?:{_NOW})?(?:都是|是|都)?(?:怎么(?:排|摆|排列|布局)的|各在什么位置|分别在哪里)"
_STATUS = re.compile(
    rf"(?:{_LOOK}(?:{_NOW}的?)?(?:正在运行的|打开的|可见的|自有的|你自己的)?"
    rf"(?:{_OBJECT}(?:列表|状态)?|窗口布局|布局)(?:[,，]?{_POSITION})?"
    rf"|(?:{_LOOK})?(?:(?:{_NOW})?[我你]?|我{_NOW})都?"
    rf"(?:有|打开了|开了|开着|打开着)(?:哪些|几个|多少个){_OBJECT}(?:[,，]?{_POSITION})?"
    rf"|(?:{_LOOK})?(?:{_NOW})?哪个{_OBJECT}在(?:最前面|前台)"
    rf"|(?:{_LOOK})?{_NOW}的?(?:前台|活动){_OBJECT}是(?:什么|哪个))"
    r"(?:呢|呀|啊|吧)?[?？]?"
)
_PAIR = r"(?:文件(?:和|与|跟|、)手记|手记(?:和|与|跟|、)文件)"
_LAYOUT = (r"(?:(?:左右)?(?:分屏|并排|平铺)(?:显示|展示|排列|开来|放好)?(?:一下)?"
           r"|分一下屏|并排放一下|左右排列|(?:排成|分成)左右两栏|一左一右排好)")
_PAUSE = r"[,，、]?"
_PLACE = r"(?:(?:放|摆)(?:在|到)?|在|靠)?"
_LEFT = rf"文件{_PLACE}左[侧边]?"
_RIGHT = rf"手记{_PLACE}右[侧边]?"
_EXPLICIT = (rf"(?:{_LEFT}{_PAUSE}{_RIGHT}|{_RIGHT}{_PAUSE}{_LEFT}"
             rf"|左(?:侧|边|半屏)?(?:放|是)?文件{_PAUSE}右(?:侧|边|半屏)?(?:放|是)?手记)")
# A restatement must itself name both apps on the supported sides. Never
# discard a second clause just because the first was a complete command.
_SPLIT = (rf"(?:(?:把|将|让)?(?:{_PAIR}{_LAYOUT}(?:{_PAUSE}{_EXPLICIT})?"
          rf"|(?:{_LAYOUT}{_PAUSE})?{_EXPLICIT}"
          rf"(?:{_PAUSE}(?:{_LAYOUT}|(?:两个窗口)?各占一半))?)|分屏显示{_PAIR})")
_PHOTOS = (r"我?(?:(?:当前选中|已选中|选中|已选|所选)的?|"
           r"(?:刚刚?(?:选中|选好|选|挑好)|选好|勾选|选择|选)的)(?:这些)?(?:照片|图片|相片|图)")
_BOOK = r"(?:一个|一本|个)?(?:临时)?相册"
_MAKE = r"(?:做成|做|创建|生成|建成|建|放入|整理成|放进|弄成|弄)"
_ALBUM = (rf"(?:(?:把|将|只用|用|使用|拿)?{_PHOTOS}(?:也|帮我)?{_MAKE}{_BOOK}"
          rf"|(?:做|创建|生成|建){_BOOK}{_PAUSE}(?:只放|就放|只用){_PHOTOS})")
# A complete, standalone album request may restate the selection boundary.
# Never strip negative clauses or apply this exception to combined actions.
_SELECTION_ONLY = r"[,，](?:别|不要)(?:加|添加)(?:别的(?:照片|图片|相片)?|其[他它](?:照片|图片|相片))"
_JOIN = rf"{_PAUSE}(?:然后|同时|顺便|并且|并|再|和)?"
# Keep sequencing words inside the two-action shape. Both clauses must
# match completely, including a named application pair after an album.
_COMBINED = rf"先?(?:{_SPLIT}{_JOIN}{_ALBUM}|{_ALBUM}{_JOIN}(?:{_SPLIT}|{_PAIR}也{_LAYOUT}))"
_SHAPES = {
    "status": _STATUS,
    "split": re.compile(_SPLIT),
    "album": re.compile(rf"{_ALBUM}(?:{_SELECTION_ONLY})?"),
    "split-album": re.compile(_COMBINED),
}


def _command_text(text):
    if not isinstance(text, str) or not 0 < len(text) <= 160 or not text.isprintable():
        return ""
    compact = text.replace(" ", "").rstrip("。！!.")
    compact = re.sub(r"^(?:请|麻烦)?(?:帮我|给我|帮忙)?", "", compact)
    return compact[:-1] if compact.endswith(("吧", "呗")) else compact


def allowed_prompt(text):
    command = _command_text(text)
    return any(shape.fullmatch(command) for shape in _SHAPES.values())


def permitted(task, text):
    # This check can veto the worker. It never supplies a replacement task.
    return task in _SHAPES and _SHAPES[task].fullmatch(_command_text(text)) is not None


def command(stack, runtime, node, *, studio=False):
    def pin(path, directory=False):
        fd = os.open(path, os.O_RDONLY | os.O_CLOEXEC | os.O_NOFOLLOW | os.O_NONBLOCK)
        stack.callback(os.close, fd)
        st = os.fstat(fd)
        valid = stat.S_ISDIR(st.st_mode) if directory else stat.S_ISREG(st.st_mode)
        if not valid or st.st_uid not in (0, os.getuid()) or st.st_mode & 0o6022:
            raise ValueError("Unsafe inference asset")
        return fd

    runtime = Path(runtime).resolve(strict=True)
    if runtime == Path("/") or not Path(node).is_absolute():
        raise ValueError("Require trusted local paths")
    assets = {"/usr/bin/node":pin(Path(node).resolve(strict=True)),
              "/app/node_modules":pin(runtime/"node_modules",True),
              "/model.gguf":pin(runtime/MODEL)}
    lock_model(assets["/model.gguf"])
    # --ro-bind-fd consumes its FD during sandbox setup. Ask bwrap to
    # retain the same open file description until this worker exits,
    # including the Studio path that replaces Python with bwrap via exec.
    keep = os.dup(assets["/model.gguf"])
    stack.callback(os.close, keep)
    if studio:
        # Only ship the trusted adapter from this release. Never load scripts
        # from the model directory or use a script path from the prompt.
        adapters = SCRIPT.parent / "wish-model"
        if not adapters.exists():
            adapters = SCRIPT.parents[3] / "workers" / "wish-model"
        entry = "/app/studio.mjs"
        assets[entry] = pin(SCRIPT.with_name("studio.mjs"))
        for script in ("planner.mjs", "frames.mjs", "compute.mjs"):
            assets["/app/"+script] = pin(adapters/script)
    else:
        entry = "/app/intent.mjs"
        assets[entry] = pin(SCRIPT)
    with os.fdopen(os.dup(assets["/model.gguf"]), "rb") as src:
        if os.fstat(src.fileno()).st_size != 396705472 or hashlib.file_digest(src,"sha256").hexdigest()!=SHA256:
            raise ValueError("Model mismatch")
    args = ["/usr/bin/prlimit"]
    for key,kind,cap in (("cpu",resource.RLIMIT_CPU,60),("nofile",resource.RLIMIT_NOFILE,192),
                         ("fsize",resource.RLIMIT_FSIZE,1<<20),("core",resource.RLIMIT_CORE,0)):
        args.append(f"--{key}="+str(min([cap]+[v for v in resource.getrlimit(kind) if v>=0])))
    args.extend(["--","/usr/bin/bwrap","--unshare-all","--unshare-user","--disable-userns",
                 "--new-session","--die-with-parent","--sync-fd",str(keep),"--cap-drop","ALL","--clearenv",
                 "--setenv","LANG","C.UTF-8","--setenv","HOME","/tmp",
                 "--setenv","NODE_LLAMA_CPP_SKIP_DOWNLOAD","true","--setenv","PATH","/usr/bin",
                 "--size","16777216","--tmpfs","/tmp","--proc","/proc","--dev","/dev"])
    for lib in ["libdl.so.2","libstdc++.so.6","libm.so.6","libgcc_s.so.1","libpthread.so.0","libc.so.6","libgomp.so.1"]:
        path="/lib/x86_64-linux-gnu/"+lib
        args.extend(["--ro-bind",path,path])
    args.extend(["--ro-bind","/lib64/ld-linux-x86-64.so.2","/lib64/ld-linux-x86-64.so.2"])
    for destination,fd in assets.items():
        args.extend(["--ro-bind-fd",str(fd),destination])
    args.extend(["--remount-ro","/","--chdir","/app","--","/usr/bin/node",
                 "--max-old-space-size=256",entry])
    return args, (*assets.values(), keep)


def classify(prompt, runtime, node):
    if not allowed_prompt(prompt):
        return "reject"
    with ExitStack() as stack:
        args, fds = command(stack, runtime, node)
        child = stack.enter_context(sp.Popen(args, pass_fds=fds, cwd="/",env={"LANG":"C"},
                                              stdin=sp.PIPE,stdout=sp.PIPE,stderr=sp.DEVNULL))
        try:
            until = monotonic()+25
            child.stdin.write(json.dumps(prompt,ensure_ascii=False).encode())
            child.stdin.close()
            raw = bytearray()
            while True:
                left=until-monotonic()
                if left<=0 or not select.select([child.stdout],[],[],left)[0]:
                    raise TimeoutError
                chunk=os.read(child.stdout.fileno(),64)
                if not chunk:
                    break
                raw.extend(chunk)
                if len(raw)>32:
                    raise ValueError("Bad model output")
            task=raw.decode("ascii").removesuffix("\n")
            if child.wait(timeout=max(.1,until-monotonic()))!=0 or task not in TASKS:
                raise RuntimeError("Model unavailable")
            return task if permitted(task,prompt) else "reject"
        finally:
            if child.poll() is None:
                child.kill()
