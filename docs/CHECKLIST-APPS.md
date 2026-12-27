# 用 Python 接入桌面清单

任务生成的清单可以把**标题和未勾选项**交给另一款本机应用。用户在「本机待办 → 切换应用」选择目标，核对内容后点「确认创建副本」。第三方应用通过 `tandem.checklist.v1` 提供创建、核对和归档三个 ACI 动作。桌面不随请求附带图片、路径、OCR 记录或原始提示词。标题和项目文字本身仍可能含有私人信息。

**管理员安装即允许代码以登录用户的身份运行。** 发现应用时，宿主就会在一次性目录启动候选程序，检查声明和动作，不调用业务动作。用户确认控制的是桌面何时发出写请求。私有 ACI 会话、临时 HOME 和 Python 隔离模式都不能限制程序以该用户的权限读写文件或联网。管理员应审核代码和软件来源，应用也应避免在导入、启动和探测时处理用户内容。摘要只能核对文件字节，不能证明发布者身份。

## 生成一个可运行的包

在 Linux 上用 Bash、Python 3.11 以上及标准库 SQLite。以下命令从源码根目录执行，只写入新建的临时目录。示例「出行备忘」复用随桌面提供的 `inbox.py`，使用自己的应用 ID 和独立数据库。正式发布时请换成自己的 ID 和名称，同时更新脚本和声明。

~~~bash
build=$(mktemp -d)
pkg="${build:?}/net.example.Travel"
mkdir "$pkg"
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

sum=$(sha256sum < "$pkg/provider.py")
cat > "$pkg/app.json" <<JSON
{
  "id": "net.example.Travel",
  "name": "出行备忘",
  "profile": "tandem.checklist.v1",
  "sha256": "${sum%% *}"
}
JSON
printf '包目录 %s\n' "$pkg"
~~~

宿主按 `python3 -IB provider.py serve /绝对路径/数据目录` 启动。它只把校验过的 `provider.py` 和内置的 `inbox.py`、`tandem_aci.py` 放在同一个临时目录。由于 `-I` 不会自动加入脚本目录，示例显式添加了该目录。注册使用 `inbox.MANIFEST`，仅改 `inbox.APP` 会造成 ID 不匹配。程序通过 `inbox.main()` 解析参数并调用 `inbox.serve(directory)`。直接在普通终端运行 `serve` 还需要对应的私有 ACI 管理器。

在同一终端检查自己刚生成的包。此检查会加载示例代码，验证摘要及运行时声明，无需安装或启动桌面。

~~~bash
python3 -IB - "$pkg" <<'PY'
import hashlib, json, runpy, shutil, sys, tempfile
from pathlib import Path

pkg = Path(sys.argv[1])
meta = json.loads((pkg / "app.json").read_bytes())
assert meta["id"] == pkg.name and meta["profile"] == "tandem.checklist.v1"
assert hashlib.sha256((pkg / "provider.py").read_bytes()).hexdigest() == meta["sha256"]
with tempfile.TemporaryDirectory() as tmp:
    for script in ("inbox.py", "tandem_aci.py"):
        shutil.copyfile(Path("services/aci/sdk/python") / script, Path(tmp) / script)
    script = shutil.copyfile(pkg / "provider.py", Path(tmp) / "provider.py")
    app = runpy.run_path(str(script))["inbox"]
    assert app.APP == app.MANIFEST["id"] == meta["id"]
    assert app.MANIFEST["name"] == meta["name"]
    assert {a["id"] for a in app.MANIFEST["actions"]} == {"get_status", "create", "undo"}
    print(app.APP, app.MANIFEST["name"])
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

第三方数据目录由宿主传入，示例对应 `${XDG_DATA_HOME:-$HOME/.local/share}/tandem-checklist-net.example.Travel`。这里的环境变量取自桌面会话。提供方的 HOME 和工作目录是临时的，请以命令行参数为准。示例首次连接会初始化空库 `inbox.sqlite3`，目录权限 0700，库文件权限 0600。记录以明文保存在用户本机，归档仍保留原文。

## 自行实现存储

以 [inbox.py 的 MANIFEST](../services/aci/sdk/python/inbox.py) 为准。注册时必须正好包含下列三个全局 v1 动作，输入输出均为封闭对象。宿主核对应用名称、应用 ID、动作 ID 集合、版本、作用域、读写类型和输入输出声明，并要求三个动作来自同一登记代次。

| 动作 | 类型 | 必填参数 | 应用行为 |
| --- | --- | --- | --- |
| `get_status` | read | `op_id` | 只查本应用中这个操作的状态，不创建副本 |
| `create` | write | `op_id`、`title`、`items` | 按确认的顺序和原文保存，持久化成功再回复 |
| `undo` | write | `op_id`、`receipt`、`expected_version` | 核对回执和版本，只归档未被用户修改的副本 |

`op_id` 是桌面提供的带连字符的小写 UUID。标题最多 72 字，清单 1 至 150 项，每项最多 90 字，均为非空白单行纯文本。没有未完成项时，桌面仍可查询历史状态，但不会发起空清单创建。

每个动作只返回 `op_id`、`status`、`receipt`、`version`、`count`。查无记录时用 `missing`、空字符串回执、版本和数量均为 0。创建成功用 `created`、应用生成的 32 位小写十六进制回执、版本 1 和实际项目数。手动修改后用 `changed`，归档后用 `undone`，两者均保留回执并递增版本。重复创建只返回原操作现状，不同内容复用同一编号应拒绝。重复提交原归档请求不能再次改动数据。详见 [回执与冲突处理](../services/aci/sdk/python/INBOX.md)。

## 验证与升级

在助手中输入「把未完成项交给出行备忘」或「把当前清单交给 net.example.Travel」。如果想先选图再整理，也可说「把这些图片交给出行备忘」。第一次分析只核对注册信息和动作，发现重名时需要用完整 ID 选择。不要在启动或注册时触发业务写入。用户也能直接在「本机待办」页切换应用。

1. 管理员安装后，在持久桌面会话打开一份至少有两项的任务清单，勾掉一项，再点「本机待办 → 切换应用」。核对「出行备忘」及 `net.example.Travel`。若未出现，先检查权限、摘要、注册信息和启动速度。宿主按目录名顺序最多接纳六个通过静态检查的第三方候选，单个候选的 ACI 探测限时 1.5 秒，探测失败的候选不会显示。
2. 选择「出行备忘」，检查预览只列出剩余项目。取消后重新选择，应仍可预览。确认创建副本，重新打开并选择同一应用，应从原编号读回数量。单独确认「撤销副本」后应显示已归档。再用另一份任务验证用户手动编辑后不可撤销。
3. 升级时保持 ID 和已有回执，重新计算摘要，成套部署脚本与声明。宿主把 ID、名称、脚本及两个共享模块的字节摘要绑定到本次选择，并在写入前复查。升级后若旧确认失效，请重新切换应用、核对状态并确认。若连接在写入后中断，先用原编号核对，避免自动重发。

实现位置见 [包发现](../apps/desktop/tools/checklist_apps.py)、[私有会话](../apps/desktop/tools/private_aci.py) 和 [复核与写入](../apps/desktop/tools/inbox_host.py)。
