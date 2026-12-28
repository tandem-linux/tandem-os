# 用 Python 接入 ACI

[本机待办示例](INBOX.md)演示独立进程怎样把操作编号、对象版本和回执一同写入 SQLite。宿主断开后，可以按原编号查询状态，用户接管后应用会拒绝旧的撤销请求。

[Markdown 清单](MARKDOWN_TASKS.md)使用相同的动作契约，演示怎样在本机生成可直接编辑的文件、识别外部改动和归档未修改的副本。

[出行备忘](REVIEWABLE_INBOX.md)演示可选的清单 v2 契约。用户同意核对后，可在独立只读会话里按回执和版本读取一份副本，显示同样数量的待办中有哪些文字变了。

本目录支持 Linux、Python 3.11 及以上版本，只依赖标准库。`tandem_aci.py` 可放进自己的应用，提供一个 asyncio 会话对象。无需为 Python 应用编译 Rust 扩展。传输使用 ACI v1 的 Unix 域套接字，管理器仍由 Rust 提供。

分发 SDK 或其代码的实质性部分时，请一并提供 [ACI 许可原文](../../LICENSE) 并保留版权声明及第 2 条的限制。

## 在隔离环境运行

从 ACI 仓库根目录运行以下命令。已经构建过这三个二进制时，只需执行第二行。

~~~sh
cargo build --release --locked -p aci-manager -p aci-cli -p cli-normalizer
python3 -B sdk/python/check.py "${CARGO_TARGET_DIR:-target}/release"
~~~

`check.py` 在临时目录内建立私有 HOME、配置、状态和运行目录，启动 `aci-manager --uds-only`。它用临时解释器副本启动 [分组应用](groups.py)，同时启动 [Rust 文本清洗应用](../../examples/cli-normalizer/src/main.rs)。测试核对以下结果，退出时清理进程与目录。

- Python 客户端通过管理器调用 Rust 的 `normalize`。Rust 的 `aci-cli` 通过同一个管理器调用 Python 的 `group`。
- 分组保留首次出现的顺序。管理器补齐默认分隔符。输入缺字段、类型不对或输出不符合声明时，调用失败。
- 未列入提供方策略的应用无法被调用。无读权限的客户端看不到可用动作。只读客户端不能取得写动作的契约。
- 另一项调用在慢动作等待期间完成。管理器超时和显式取消都能让等待中的 Python 协程收到取消。注销后重新注册时，旧动作详情失效。

测试使用合成文本和仅在本次测试中有效的配置，不连接登录会话、不读取个人文档。测试还会随仓库的 `scripts/check.sh` 运行。

## 发布一个动作

参阅 [groups.py](groups.py) 中的完整声明和处理函数。应用声明 `org.example.LineGroups` 的全局只读动作 `group`。输入为 `lines` 字符串数组，可选 `separator` 默认为全角冒号。调用与结果示例如下。

~~~json
{"lines":["计划：订票","资料：清单","计划：确认酒店"]}
~~~

~~~json
[{"label":"计划","items":["订票","确认酒店"]},{"label":"资料","items":["清单"]}]
~~~

管理器必须先在当前用户的 `$XDG_RUNTIME_DIR/aci/manager.sock` 监听。应用作为常驻进程主动连接，无需自行监听端口。以下代码在本目录可直接运行，连接断开后自动结束。

~~~python
import asyncio
from groups import MANIFEST, group
from tandem_aci import Session

async def main():
    async with Session() as app:
        await app.register(MANIFEST, group)
        await app.closed.wait()

asyncio.run(main())
~~~

`register()` 成功表示管理器接受了登记。能否被调用还取决于提供方准入和调用方权限。管理器按可执行文件路径及可选的 SHA-256 核对提供方。对脚本进程，Linux 通常报告 Python 解释器的路径。**不要为日常会话放行共享的系统解释器。** 测试使用临时副本，副本的摘要不能证明具体脚本的身份。日常部署应使用受控的应用包或专属原生宿主，并在应用内核对当前会话、对象和用户授权。不要把复制解释器当作沙盒。

处理函数接收管理器校验过的请求，包括 `args`、`app`、`action`、`version`、`instance`、`revision`、`dispatch_id` 和 `timeout_ms` 等。使用实例动作时，应用执行前仍需重新核对实例和版本。不要阻塞事件循环。异步处理函数应在清理后继续抛出 `asyncio.CancelledError`。普通异常的文本留在进程内，只有 `PublicError` 的显式详情会进入调用方收到的 `suberr`。

## 发现并调用

先由会话所有者单独批准应用与调用方。已按客户端可执行文件授予读取权限时，可以直接使用下面的代码。若使用临时令牌，应由可信宿主通过私有通道交给调用方，在同一会话内先执行 `await client.authenticate(token)`，避免把它写入源码、命令参数或日志。

~~~python
import asyncio
from tandem_aci import Session

async def run():
    async with Session() as client:
        app = "org.example.LineGroups"
        if not any(item["id"] == app for item in await client.search_apps(app)):
            return
        if not any(item["id"] == "group" for item in await client.list_actions(app)):
            return
        detail = await client.describe_action(app, "group")
        if detail["version"] != 1 or detail["effect"] != "read":
            return
        result = await client.call_action(detail, {"lines": ["计划：订票"]}, timeout_ms=3000)
        print(result)

asyncio.run(run())
~~~

`call_action` 根据本次发现的版本和登记代次发起调用。实例动作必须显式传入 `instance="对应实例 ID"`，SDK 从原始详情中取出修订号。收到 `client.changed` 事件后可清除事件并刷新列表，不能把用户已确认的目标悄悄替换成其他对象。

`CallError` 提供 `code`、`suberr`、`outcome` 和原始 `data`。从调度开始到超时的预算是 1 至 20000 毫秒。传入自定义 `request_id` 时应使用每次独立的非敏感标识，并在同一连接上用 `await client.cancel(request_id)` 取消。取消本地调用协程也会尝试通知管理器。超时或断线不构成回滚。写入结果为 `unknown` 或传输中断时先核对应用状态，不自动重试。

## 从 Qt 或其他客户端调用

对于合成数据，可以通过已获只读授权的 Rust 客户端快速验证。以下四条命令在同一个已有管理器和分组应用的私有会话内运行。

~~~sh
export ACI_TRANSPORT=uds
target/release/aci-cli search-apps org.example.LineGroups
target/release/aci-cli list-actions org.example.LineGroups
target/release/aci-cli describe-action org.example.LineGroups group
target/release/aci-cli invoke org.example.LineGroups group '{"lines":["计划：订票"]}'
~~~

Qt 可用 `QProcess` 的参数列表按上面的顺序异步启动本机 `aci-cli`，将各次标准输出交给 `QJsonDocument::fromJson`，非零退出时解析标准错误里的结构化错误。此方式按 CLI 的应用身份授权，每次 `invoke` 都重新发现动作。命令行参数对本机其他进程可能可见，不适用于个人内容或需要绑定既有审批快照的操作。

需要绑定原始目标时，可用 `QLocalSocket` 直连同一用户的私有 UDS，或让受信任的本机宿主使用 SDK。每帧以 4 字节大端长度开头，后跟最多 1 MiB 的 UTF-8 JSON-RPC 2.0。依次调用 `app.search`、`action.list`、`action.describe`、`capability.invoke`。保留返回的版本、登记代次和已选实例的修订号。按请求 ID 配对响应，同时处理 `catalog.changed` 通知。参见 [协议定义](../../crates/aci-uds/src/wire.rs) 和 [ACI v1 接入手册](../../docs/design-docs/aci.md)。

当前 Python SDK 仅覆盖本机 UDS 常驻提供方和客户端，不负责 D-Bus、按需 CLI 提供方、自动重连或持久化授权。它不会把任意应用加入 tandem OS 现有的窗口或任务私有会话。

## 跨应用流程

[workflow.py](workflow.py) 和 [_workflow_plan.py](_workflow_plan.py) 在现有 `Session` 上串行执行 JSON 计划，不增加常驻服务或网络端口。宿主负责选择可信应用、确认数据可传给哪些应用、收集人的决定和保管恢复材料。管理器仍然核对客户端权限、应用身份和每次调用。第三方应用收到参数后有自己的进程权限，宿主须选择合适的隔离和准入策略。

### 复验和只读示例

从仓库根目录运行下列命令。先前已经构建过管理器和示例时只需执行第二行。

~~~sh
cargo build --release --locked -p aci-manager -p aci-cli -p cli-normalizer
python3 -B sdk/python/check_workflow.py "${CARGO_TARGET_DIR:-target}/release"
~~~

[workflow_example.py](workflow_example.py) 中的 `NORMALIZE_GROUP` 是完整的只读计划。第一步把 `input.line` 交给 Rust 的 `normalize`，第二步把结果包装为单元素数组传给 Python 的 `group`。若第一步返回空字符串，第二步跳过。以下方式适合已有这两个应用、已经授权并连接本机管理器的宿主。

~~~python
from pathlib import Path
import secrets
import tempfile
from workflow_example import run

async def group_text(client):
    with tempfile.TemporaryDirectory() as private:
        return await run(client, Path(private) / "run", secrets.token_bytes(32),
                         "  计划：   订票  ")
~~~

计划为 `{"version":1,"steps":[...]}`，包含 1 到 64 个顺序执行的步骤。每步需要唯一的 `id`、`app`、`action`、`version`、`effect` 和 `args`。实例动作必须指明 `instance`。可选的 `timeout_ms` 为 1 到 20000 毫秒，默认 15000。参数支持嵌套对象和数组。

- `{"$from":"input","path":["line"]}` 取宿主输入。将 `input` 换成前面步骤的 ID 即可取其结果。路径段可以是对象字段名或从 0 起算的数组下标。省略路径时取整个结果。应用输出只当作数据。引用未来步骤、访问缺失字段、使用已跳过步骤的结果均会停止执行。
- 可选的 `when` 只支持 `{"left":{"$from":"clean"},"op":"ne","right":""}` 这类等值判断。`eq` 和 `ne` 根据排序后的 JSON 编码比较，布尔值和数字不同。计划没有脚本、循环、命令行或动态应用地址。
- 首次执行前查询可见应用、可用动作和详细契约，覆盖条件分支及补偿。任何目标未授权、缺失或契约不符，均停止在实际调用之前。每一步重新读取详细契约并核对应用、动作、版本、读写类型、输入输出结构、登记代次和选中实例的修订号。相同应用的不同动作须来自同一代次。可用 `signature(await client.describe_action(app, action))` 计算可信契约的指纹并固定在计划的 `signature` 字段。该指纹用于比对契约，应用身份由管理器的准入策略验证。
- 每次 `await flow.advance()` 最多调用一个动作。用 `flow.status`、`flow.step` 和 `flow.error` 驱动界面。已完成结果从 `flow.outputs` 取得。单步参数在补齐默认值后最多为 1 MiB 减 2048 字节，管理器仍执行协议的完整限制。

### 写入和撤销

下面的写步骤取分组结果中的第一项作为正文。测试应用只在内存保存合成文本。`compensate` 描述撤销动作，`expect` 要求撤销返回布尔值 `true` 才确认成功。

~~~json
{
  "id":"save", "app":"org.example.IntegrationProbe", "action":"save",
  "effect":"write", "version":1, "instance":"pane",
  "args":{"text":{"$from":"groups","path":[0,"items",0]}, "meta":{}},
  "compensate":{
    "app":"org.example.IntegrationProbe", "action":"undo",
    "effect":"write", "version":1, "instance":"pane",
    "args":{"receipt":{"$from":"save","path":["receipt"]}},
    "expect":{"path":[],"equals":true}
  }
}
~~~

宿主将 `review` 呈现在自己的可信界面，明确显示应用和动作、版本、代次、契约指纹、实例及修订号、是否撤销、超时时间，以及展开引用、补齐默认值后的完整 `review.args`。以纯文本显示第三方内容。示例中的 `confirm` 由宿主实现，只有用户明确批准当前快照才返回 `True`。模型或计划本身无权代替用户批准。

~~~python
async def drive(flow, confirm):
    while flow.status in ("ready", "approval"):
        if flow.status == "ready":
            await flow.advance()
        else:
            review = flow.review
            if await confirm(review) is not True:
                flow.cancel()
                break
            await flow.advance(approval=review)
    return flow.status
~~~

写入和补偿均要求原内存快照，复制、替换或复用会被拒绝。执行前再次核对解析后的参数和当前动作详情。审批等待期间可以关闭工作流，恢复时须重新确认。处理执行中的取消可以调用 `flow.cancel()`，然后等待执行任务退出并处理 `asyncio.CancelledError`。管理器会尽力通知提供方取消。

### 保存进度与恢复

使用 `with Workflow(client, plan, inputs, directory, key) as flow:`。每次新运行使用受信任的私有父目录和一个尚不存在的子目录，以及由宿主生成并单独保管的 `secrets.token_bytes(32)`。不要把 ACI 凭据当作记录密钥。记录以文件锁限制同一时刻只有一个驱动者，使用原子替换和同步落盘。记录仅含运行状态、步骤位置、待撤销序号和带密钥的摘要。参数、结果原文、审批快照、密钥和授权都不写入记录。

宿主若需跨进程恢复，要在自己的受保护存储中保留原计划、输入、记录密钥和已完成的 `flow.outputs`，或能从业务系统重新取得完全相同的回执。重新建立并独立授权 ACI 会话后，在可信目录中打开已有记录。

~~~python
from workflow import Workflow

async def restore_run(client, plan, inputs, directory, key, results, confirm):
    with Workflow(client, plan, inputs, directory, key, restore=results) as flow:
        return await drive(flow, confirm)
~~~

| 状态 | 宿主可执行的操作 |
| --- | --- |
| `ready` / `approval` | 请求下一步或收集当次审批。 |
| `failed` / `cancelled` | 处理失败或拒绝原因后显式调用 `flow.retry()`。重新写入仍需审批。 |
| `uncertain` | 写入发出前已落盘。超时、断线、强制结束或撤销结果与预期不符时禁止重放和继续补偿。先在原应用核对这一次具体操作。 |
| `completed` | 已执行完毕。需要撤销时调用 `flow.compensate()`，再用相同的审批循环逐项处理。 |
| `compensated` / `blocked` | 所有已确认写入都已补偿，或遇到没有声明逆操作的写入而停止。 |

仅在提供方能明确证实已执行时调用 `await flow.reconcile(applied=True, result=原回执)`。补偿已完成时省略 `result`。若能证实没有执行，使用 `await flow.reconcile(applied=False)` 转入取消状态。无法核验时保留 `uncertain` 交给人处理。任何写入都不会自动重发，包括补偿。恢复时不会自动切换到新代次或实例。丢失记录密钥或回执、原应用重新登记、记录被删除或替换为旧副本，都需要在外部核验。不提供跨应用原子事务或防止本机所有者回滚文件的保证。

从失败、取消、已完成或两步之间的 `ready` 也可显式开始补偿。只逆序处理已确认的写入，逆操作必须是同一应用及实例的另一个写动作，引用本步原回执且不能引用其他步骤。遇到不可逆步骤会停止。应用须自行校验回执的所有权、对象版本和实际撤销效果。

### 真实管理器验收

[check_workflow.py](check_workflow.py) 在 Linux 临时配置里启动 Rust 管理器、Rust 清洗进程、Python 分组进程及独立连接的内存应用。测试专用读写授权仅用于本次私有会话。以下路径已实测通过，也由 `scripts/check.sh` 调用。

- Rust 文本规范化、Python 分组、条件跳过、嵌套字段映射、默认参数预览、两次批准写入、下游失败和逆序撤销。
- 无权限、契约不符、审批后应用重新登记和实例修订号变化、改动审批快照、错误密钥或恢复回执均不能继续写入。
- 写入后超时、执行中取消、撤销返回否定结果、写入调度后强制结束客户端、以另一连接恢复，均不会自动重放。此处的内存应用使用合成数据，真实应用要提供可核对的业务回执。
