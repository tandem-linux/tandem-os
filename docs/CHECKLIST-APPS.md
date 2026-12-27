# 用 Python 接入桌面清单

用户在任务清单的「本机待办 → 切换应用」中选择目标，点「确认创建副本」才会交出**标题和未勾选项**。桌面不附带图片、路径、OCR 记录或原始提示词。标题和项目文字本身仍可能包含私人信息。

| 应用声明 | 可用操作 |
| --- | --- |
| `tandem.checklist.v1` | 创建副本、查询状态、归档未修改的副本 |
| `tandem.checklist.v2` | 保留 v1 操作，另可由用户点「核对副本」读取正文，与当前清单对照 |

两种声明都使用 ACI v1。发现应用、选中目标、创建副本和恢复任务均不授权读取副本正文。每次读取都需用户点击。

在助手中输入「把选中的图片交给能核对副本的清单应用」，候选只包括本次发现时通过 `read_copy` 校验的第三方应用。没有匹配项时流程停止。普通选择和「切换应用」会标注能核对内容还是仅能核对状态。任务只保存目标的 `id`、`name` 和 `binding`。重开后重新核对安装包，旧方案不会授权更新后的提供方。

**安装前仍需审核代码和来源。** 应用以登录用户的身份在隔离进程里运行。摘要用于核对文件，无法证明发布者身份。发现时宿主只检查声明和动作。应用应避免在导入、启动和探测时处理用户内容。

## 第三方进程能访问什么

桌面通过 [Bubblewrap 启动器](../apps/desktop/tools/checklist_sandbox.py) 为每次接入建立独立的挂载、网络、进程等命名空间。当前支持 Debian 13 和经验证的 Ubuntu amd64 系统 Python 环境。运行需要 `bubblewrap`、`prlimit`、可用的用户命名空间和[列出的系统运行库](../apps/desktop/tools/checklist_runtime.py)。启动条件不满足时，未能通过探测的第三方应用不会列出，已有目标请求也不会改用直接运行。内置待办和 Markdown 文件提供方仍使用各自的桌面适配器。

| 可见位置 | 用途 |
| --- | --- |
| `/app` | 只读的提供方脚本及两个 SDK 文件 |
| `/tmp/td-…/app-python` | 本次私有管理器核验的解释器文件，保留原始路径和文件身份 |
| `/usr/lib/python3.x` 及指定 ELF 库 | 系统标准库和运行依赖。没有用户包目录 |
| `/r/aci/manager.sock` | 本次管理器的 Unix 套接字。宿主的授权配置不挂入 |
| `/data` | 发现时为一次性空目录。v2「核对副本」会话只读挂载本应用的目录。创建和归档会话使用本应用的可写目录 |

隔离根目录只读。`HOME=/home/user` 指向空目录。未映射用户家目录、宿主运行目录、桌面总线或 Wayland 连接，进程不共享宿主的网络命名空间。创建、状态和撤销使用同一个应用进程，程序在桌面发送写入确认之前已能访问自己的可写目录。宿主只在确认后发送写入动作。管理员仍须信任应用妥善管理其自身数据。直接在终端运行示例接口不会自动进入上述隔离环境。

## 生成一个可运行的包

在 Linux 上用 Bash、Python 3.11 以上及标准库 SQLite。从源码根目录执行以下命令，只写入新建的临时目录。默认打包可核对正文的[出行备忘示例](../services/aci/sdk/python/reviewable_inbox.py)。如需原三动作示例，将第一行改为 `profile=tandem.checklist.v1`。两个示例共用同一应用 ID，安装时只选一种。正式发布请在脚本和声明中使用自己的 ID 和名称。

~~~bash
profile=tandem.checklist.v2
build=$(mktemp -d)
pkg="${build:?}/net.example.Travel"
mkdir "$pkg"
if [[ $profile == tandem.checklist.v2 ]]
then
    cp services/aci/sdk/python/reviewable_inbox.py "$pkg/provider.py"
else
    cat > "$pkg/provider.py" <<'PY'
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import inbox

inbox.APP = "net.example.Travel"
inbox.MANIFEST = dict(inbox.MANIFEST, id=inbox.APP, name="出行备忘")

if __name__ == "__main__":
    inbox.main()
PY
fi

sum=$(sha256sum < "$pkg/provider.py")
cat > "$pkg/app.json" <<JSON
{
  "id": "net.example.Travel",
  "name": "出行备忘",
  "profile": "$profile",
  "sha256": "${sum%% *}"
}
JSON
printf '包目录 %s\n' "$pkg"
~~~

宿主在隔离环境中按 `app-python -ISB /app/provider.py serve /data` 启动。它只把校验过的 `provider.py` 和内置的 `inbox.py`、`tandem_aci.py` 放在同一个临时目录。`-I` 不会自动加入脚本目录，两个示例都显式添加了它。v1 示例注册 `inbox.MANIFEST`，v2 示例注册自己扩展的 `MANIFEST`。直接在普通终端运行 `serve` 还需要对应的私有 ACI 管理器。

在同一终端检查刚生成的示例包。以下检查会执行脚本中的顶层代码，仅用于已审核的示例。它检查摘要和声明，无需安装或启动桌面。

~~~bash
python3 -IB - "$pkg" <<'PY'
import hashlib, json, runpy, shutil, sys, tempfile
from pathlib import Path

pkg = Path(sys.argv[1])
meta = json.loads((pkg / "app.json").read_bytes())
assert meta["id"] == pkg.name and meta["profile"] in ("tandem.checklist.v1", "tandem.checklist.v2")
assert hashlib.sha256((pkg / "provider.py").read_bytes()).hexdigest() == meta["sha256"]
with tempfile.TemporaryDirectory() as tmp:
    for script in ("inbox.py", "tandem_aci.py"):
        shutil.copyfile(Path("services/aci/sdk/python") / script, Path(tmp) / script)
    script = shutil.copyfile(pkg / "provider.py", Path(tmp) / "provider.py")
    sys.path.insert(0, tmp)
    entry = runpy.run_path(str(script))
    manifest = entry.get("MANIFEST", entry["inbox"].MANIFEST)
    assert manifest["id"] == meta["id"] and manifest["name"] == meta["name"]
    expected = {"create": "write", "get_status": "read", "undo": "write"}
    if meta["profile"] == "tandem.checklist.v2":
        expected["read_copy"] = "read"
    actions = manifest["actions"]
    assert len(actions) == len(expected) and {a["id"]: a["effect"] for a in actions} == expected
    assert all(a["version"] == 1 and a["scope"] == "global" for a in actions)
    print(manifest["id"], manifest["name"], meta["profile"])
PY
~~~

## 安装位置与约束

由管理员通过受信任的软件包安装以下两个普通文件。桌面不从用户目录、对话内容或 `app.json` 中的自定义命令启动程序。

~~~text
/usr/lib/tandem/checklists/net.example.Travel/
├── app.json
└── provider.py
~~~

- 从根目录到应用目录的每一级，以及这两个文件，都必须归 UID 0 所有，组和其他用户不可写，不能是符号链接。建议目录权限 0755，文件 0644，确保登录用户可读取。
- `app.json` 最多 2048 字节，只接受示例中的四个字段。`provider.py` 为 1 至 524288 字节。`sha256` 是最终脚本原始字节的 64 位小写十六进制摘要。
- `id` 与目录名、注册 ID 完全一致，总长不超过 80 个字符。至少三段，用点分隔。每段以 ASCII 字母开头，其余只能用 ASCII 字母和数字。`org.tandem.` 前缀和 `org.example.Inbox` 保留给系统。
- `name` 与注册名称完全一致，长度 1 至 24 个 Unicode 码点。禁止首尾空白、尖括号以及 Unicode 的 C、Z 类字符，内部普通空格除外。不能使用「本机待办」或「Markdown 清单」。

第三方数据目录由宿主传入，示例对应 `${XDG_DATA_HOME:-$HOME/.local/share}/tandem-checklist-net.example.Travel`。环境变量取自桌面会话。提供方的 HOME 和工作目录是临时的，请以命令行参数为准。v1 示例首次查询时会初始化空库，v2 示例只在首次创建时初始化。目录权限 0700，`inbox.sqlite3` 权限 0600。示例在本机保存明文，归档仍保留原文。其他应用的数据处理方式以其实际实现为准。

## 自行实现存储

v1 必须恰好提供前三个动作，v2 必须提供全部四个。动作均为全局、版本 1，输入输出均为封闭对象。宿主核对应用名称和 ID、可见的动作集合、版本、作用域、读写类型及输入输出声明，要求动作来自同一登记代次。v2 还核对动作名称。前三项的声明见 [inbox.py](../services/aci/sdk/python/inbox.py)。

| 动作 | 类型 | 必填参数 | 应用行为 |
| --- | --- | --- | --- |
| `get_status` | read | `op_id` | 只查本应用中这个操作的状态，不创建副本 |
| `create` | write | `op_id`、`title`、`items` | 按确认的顺序和原文保存，持久化成功再回复 |
| `undo` | write | `op_id`、`receipt`、`expected_version` | 核对回执和版本，只归档未被用户修改的副本 |
| `read_copy` | read | 与 `undo` 相同 | 仅 v2，核对回执与版本后，只读返回一份副本 |

`op_id` 是桌面提供的带连字符的小写 UUID。标题最多 72 字，清单 1 至 150 项，每项最多 90 字，均为非空白单行纯文本。没有未完成项时，桌面仍可查询历史状态，但不会发起空清单创建。

前三个动作只返回 `op_id`、`status`、`receipt`、`version`、`count`。查无记录时用 `missing`、空字符串回执、版本和数量均为 0。创建成功用 `created`、应用生成的 32 位小写十六进制回执、版本 1 和实际项目数。手动修改后用 `changed`，归档后用 `undone`，两者均保留回执并递增版本。重复创建只返回原操作现状，不同内容复用同一编号应拒绝。重复提交原归档请求不能再次改动数据。详见[回执与冲突处理](../services/aci/sdk/python/INBOX.md)。

### v2 只读核对

1. 只有通过四项动作核验的 v2 应用，发现结果才会在 `id`、`name`、`binding` 之外增加 `read_copy`，值为布尔 `true`。用户点击「核对副本」后，桌面关闭原撤销确认，只向宿主提交 `op_id`、`target`、`binding` 和值为 `true` 的 `read_copy`。
2. 宿主重新核对应用绑定，启动独立的只读 ACI 会话。此时只能看到 `get_status` 和 `read_copy`。宿主依次调用 `get_status → read_copy → get_status`，把第一次查询取得的回执和版本用于中间的读取，不重发原清单标题或项目。
3. `read_copy` 的动作名称为「核对清单副本」。应用须在同一只读快照中校验记录，只对 `created` 或 `changed` 返回上述五个字段和 `title`、`items`。查无记录、已归档、回执或版本不符时拒绝读取。参见[只读提供方示例](../services/aci/sdk/python/REVIEWABLE_INBOX.md)。
4. 宿主复核三次结果中的五个字段、正文格式、条数和应用绑定。核验成功后，桌面收到的字段只有 `op_id`、`target`、`status`（值为 `copy`）、`count`、`title`、`items`。不把正文、回执或令牌写入日志。只读授权限制本次 ACI 调用，应用代码仍以登录用户身份运行。

如果本机安装了支持 `--followup` 的任务程序，用户可以[勾选差异另存跟进清单](TASKS.md#把副本中的差异另存为跟进清单)。该功能只使用已经显示的副本快照。另存操作在独立的本机清单会话中完成，第三方应用不参与创建或撤销，也不会收到新清单编号。

## 验证与升级

在助手中输入「把未完成项交给出行备忘」或「把当前清单交给 net.example.Travel」。如果想先选图再整理，也可说「把这些图片交给出行备忘」。第一次分析只核对注册信息和动作，发现重名时需要用完整 ID 选择。不要在启动或注册时触发业务写入。用户也能直接在「本机待办」页切换应用。

1. 管理员安装后，在持久桌面会话打开一份至少有两项的任务清单，勾掉一项，再点「本机待办 → 切换应用」。核对「出行备忘」及 `net.example.Travel`。若未出现，先检查权限、摘要、注册信息和启动速度。宿主按目录名顺序最多接纳六个通过静态检查的第三方候选，单个候选的 ACI 探测限时 1.5 秒，探测失败的候选不会显示。
2. 选择「出行备忘」，检查预览只列出剩余项目。取消后重新选择，应仍可预览。确认创建副本，重新打开并选择同一应用，应从原编号读回数量。
3. v2 可在创建后点「核对副本」。回到原清单勾掉一项，再进入同一应用核对，该项应只出现在副本一侧。详见[任务中心的对照操作](TASKS.md#核对第三方应用中的副本)。
4. 在状态页点「撤销副本」将未修改的副本归档。归档后应显示「已撤销副本」，不能再读取正文。另用一份任务验证手动修改后的副本不可撤销，v2 仍可核对。

升级时保持 ID 和已有回执，重新计算摘要，成套部署脚本与声明。v1 的绑定算法不变，包含 ID、名称、脚本和两个共享模块的摘要。v2 额外绑定 `profile`。换版后需重新选择应用，旧确认不能沿用。若连接在写入后中断，先用原编号核对，避免自动重发。

实现位置见 [包发现](../apps/desktop/tools/checklist_apps.py)、[私有会话](../apps/desktop/tools/private_aci.py) 和 [复核与写入](../apps/desktop/tools/inbox_host.py)。
