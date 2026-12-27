# 用 Python 接入 ACI

本目录支持 Linux、Python 3.11 及以上版本，只依赖标准库。`tandem_aci.py` 可放进自己的应用，提供一个 asyncio 会话对象。无需为 Python 应用编译 Rust 扩展。传输使用 ACI v1 的 Unix 域套接字，管理器仍由 Rust 提供。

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
