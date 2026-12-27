# ACI v1 应用接入与调度

ACI 让应用发布有类型的操作，供一个桌面会话内的客户端发现和调用。桌面助手、CLI 与 MCP 宿主均通过统一的 `aci-sdk::Client` 接入，应用无需关心具体调用方界面。

```text
tandem 桌面 / 助手 ─────────────→ aci-sdk::Client ─┐
aci-cli ─────────────────────────→ aci-sdk::Client ─┼→ aci-manager
aci-mcp (MCP stdio) ────────────→ aci-sdk::Client ─┘   ├─ D-Bus 或 UDS → 常驻应用 / CLI
                                                        └─ stdin / stdout → 按需 CLI
```

管理器负责应用目录、准入、路由、超时和取消，本身不依赖任何特定上层界面。应用自行实现业务逻辑，可以在内部调用现有接口。`aci-mcp` 复用 `aci-sdk::Client` 按会话权限提供三个查询工具和一个调用工具。[架构图与依赖表](../../ARCHITECTURE.md)列出边界。

## 第一次接入

参考完整的 [系统提供方](../../providers/)（显示、蓝牙、窗口、系统、文件、文本 6 个提供方）以及 [按需计词](../../examples/cli-statistics/src/main.rs)、[常驻清洗](../../examples/cli-normalizer/src/main.rs) 和 [桌面选区示例](../../examples/tandem-selection-demo/src/main.rs)。在同一个 Cargo 工作区引用 `aci-sdk`、`tokio`、`anyhow` 和 `serde_json`，最小可执行程序如下。

```rust
use aci_sdk::Provider;
use anyhow::Result;
use serde_json::json;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let manifest = serde_json::from_value(json!({
        "id":"org.example.Trim", "name":"文本处理", "description":"Trim whitespace from text.",
        "actions":[{
            "id":"trim", "name":"去掉两端空白", "version":1, "effect":"read",
            "input":{"type":"object","properties":{"text":{"type":"string","title":"文本"}},
                     "required":["text"],"additionalProperties":false},
            "output":{"type":"string"}
        }]
    }))?;
    Provider::new(manifest, |req| {
        Ok(json!(req.args["text"].as_str().unwrap().trim()))
    }).cli().await
}
```

SDK 在进入处理函数前校验请求，返回后校验结果。一个程序有多个动作时，按 `req.action` 分派。保持操作稳定，改变入参、结果语义或副作用时增加版本。开发时运行 `程序 --aci-describe` 查看声明，选用下面的一种运行方式。

| 接入方式 | 应用行为 | 生命周期 |
|---|---|---|
| 按需 CLI | 主动运行一次 `--aci-register`。管理器按原路径打开已核验的程序，只追加 `--aci-invoke`，把一个调用 JSON 写入标准输入。成功时标准输出只写一个结果 JSON。 | 只支持全局动作，声明持久化。升级后用新程序重新上报。 |
| 常驻 CLI | 运行 `--aci-serve`，或在异步任务中调用 `Provider::serve()`。 | 仅本次连接有效。进程退出自动移除，管理器重启时 SDK 重新注册。 |
| 窗口应用 | 用 `tokio::sync::watch::channel(manifest)` 管理当前声明。向 `serve_with(receiver)` 提交接收端，窗口或选区有变时用发送端 `send_modify` 发布最新状态。 | 在应用线程内维护选区。处理请求时再次锁定并核对实例和版本，避免读到另一个窗口的内容。 |

## 声明和上下文

[协议类型](../../crates/aci-protocol/src/lib.rs)和[校验规则](../../crates/aci-protocol/src/schema.rs)是接口依据。

- **App** 用 `id` 标识，`name` 用于展示。`description` 可选，建议用一句话说明应用的用途，省略时摘要中返回空字符串。
- **Actions** 声明动作 ID、展示名、说明、正整数版本、读写影响、可用状态、作用域、输入和输出。默认值是版本 1、`read`、启用和 `global`。会改变外部状态的动作必须声明 `write`。快捷指令以结构化 `target`（`{ "kind": "aci", "app", "action", "version" }`）保存引用。单个声明内的动作 ID 唯一。
- **Entities** 在应用内命名类型，输入字段与结果可用 `{"$ref":"Selection"}` 引用。输入顶层显式声明 `type: "object"`。每个对象都列出 `properties`、`required` 并设 `additionalProperties: false`。输入可包含可选字段，输出对象仍要求全部字段必填，包括数组元素和引用的实体。支持数组、字符串枚举、布尔、数字、整数、范围、空值和合规的默认值。拒绝远程引用、递归实体、未知关键字和额外字段。
- **Context** 通过 `instances` 中的稳定 ID、可读标签和递增的 `revision` 表示。声明里不放选区内容、正文、路径或用户凭据。`scope:"instance"` 要求显式选择实例。快捷指令把实例 ID 保存在独立的 `instance` 字段中，不占用业务参数空间；关闭实例后禁止回退到焦点窗口。重新使用实例 ID 前要确保它仍代表同一逻辑对象，并防止沿用失效版本。

`Record.revision` 是程序路径、可执行内容和静态声明的组合指纹，`Record.generation` 标识本次注册，`Invocation.revision` 是目标实例当时的上下文版本。切换选区只更新最后一项。旧请求在提供方重启、实例消失、版本变化或禁用时会失败。工作流下次运行重新读取目录。

## 动态参数与职责

**同一个 Caller 根据当前动作的输入 Schema 调用不同应用。** Agent 决定选哪个动作、填写哪些业务值以及拿到结果后做什么。已知动作和参数时可以直接调用。

| 参与方 | 负责的决定 | 可验证的边界 |
|---|---|---|
| Agent 或宿主 | 根据动作说明、参数类型、枚举、范围和任务上下文填写业务参数，按需选择实例 | 不确定的目标、写入内容和必须由用户决定的值应先确认 |
| [Caller SDK](../../crates/aci-sdk/src/client.rs) | 根据选中的单个动作详情或完整记录定位动作，绑定版本、注册代次和实例修订号，生成请求 ID，预检参数 | 保留字段缺省，拒绝无效输入。不得用最新窗口或新代次替换已选目标 |
| [Manager](../../crates/aci-manager/src/dispatcher.rs) | 根据自己的注册表核对目标和权限，按当前声明校验入参、分配执行 ID 并补齐可选默认值 | 直接使用 UDS 或 D-Bus 的调用同样受到校验。失败时在派发前返回错误，成功后按输出 Schema 检查结果 |

### 参数如何补齐

参考《Agent 工具设计》第 10–13 页关于减少模型重复输入和约束无效参数的建议。下例展示搜索动作的 `input`，其中 `query` 表达搜索意图，`limit` 为可省略的配置，`cursor` 只在续查时提供。

```json
{
  "type": "object",
  "properties": {
    "query": { "type": "string", "description": "Words to search for." },
    "limit": { "type": "integer", "minimum": 1, "maximum": 50, "default": 10 },
    "cursor": { "type": "string", "description": "Cursor returned by a previous search." }
  },
  "required": ["query"],
  "additionalProperties": false
}
```

| Caller 提交的 `args` | Manager 的处理 |
|---|---|
| `{"query":"香港"}` | 派发 `{"query":"香港","limit":10}`，保留 `cursor` 缺省 |
| `{"query":"香港","limit":5}` | 保留显式的 `5` |
| `{}` | 返回 `InvalidArguments` 和 `The required field 'query' is missing.` |
| `{"query":"香港","limit":51}` | 返回 `InvalidArguments` 和 `Field 'limit': Use a value of at most 50.` |

补值是 ACI 的执行约定。具体规则由[协议校验和派发准备](../../crates/aci-protocol/src/schema.rs)实现。

- `required` 是已声明字段名的无重复子集，允许空数组。必填字段即使声明了 `default` 也必须传入。目标标识、写入内容等需要明确意图的参数应列为必填，协议不会根据字段名称猜测用途。
- 可选字段缺失且声明了合法 `default` 时才补值。没有默认值则保持缺失。显式的 `0`、`false`、空字符串、空数组和 `null` 均按原值校验。类型不匹配或越界会报错，禁止自动转换和截断。
- 对已存在或通过默认值产生的对象、数组元素继续递归，按解析后的本地实体定义取默认值。缺失的可选父对象没有自己的默认值时保持缺失。声明中的默认值也必须通过相同约束。执行请求展开后超过 1 MiB 返回 `RequestTooLarge`。UDS 还要计入 JSON-RPC 信封。
- 默认值只用于补齐输入。输出缺失字段会触发 `InvalidResult`。按照第 17–18 页的反馈原则，参数错误提供字段位置和英文纠正提示。写入请求在派发前被 Manager 拒绝时，已识别的写动作会标记 `outcome: "not_started"`。

### 调用入口

- [MCP](../../crates/aci-mcp/src/main.rs) 用 `describe_action` 获取业务 Schema，`call_action` 的 `args` 承载业务参数，省略时按空对象处理。实例动作另传 `instance`，全局动作省略该字段。
- CLI 和 SDK 支持显式传入任意已声明的可选字段。固定槽位的快捷指令编辑器展示必填字段和有默认值的可选字段，暂不生成没有默认值的可选槽位，避免无意提交占位值。直接运行内部命令 `--aci-invoke` 会绕过 Manager 的补值步骤。
- 变更参数语义时提升动作版本并重新注册。查询候选值可以由独立动作提供，由 Agent 自行选择是否调用。

## 发现与调用

Provider 注册完整声明。[Manager](../../crates/aci-manager/src/discovery.rs) 直接查询注册表，搜索、列举和查看详情均不会启动按需程序。查询彼此独立，Agent 知道目标时可跳过前面的查询。

| MCP / [SDK](../../crates/aci-sdk/src/client.rs) | D-Bus | UDS | 返回内容 |
|---|---|---|---|
| `search_apps` | `SearchApps` | `app.search` | 仅应用的 `id`、`name`、`description` |
| `list_actions` | `ListActions` | `action.list` | 指定应用的动作摘要，含 `id`、`name`、`description`、`version`、`scope`、`effect` |
| `describe_action` | `DescribeAction` | `action.describe` | 单个动作的 `app_id`、`action_id`、名称、说明、版本、作用域、读写类型、`input`、`output`，实例动作附带 `instances` |
| `call_action` | `Invoke` | `capability.invoke` | 通过校验的业务结果或 [CallError](#调用错误) |

搜索用去掉首尾空白的关键字做大小写不敏感的子串匹配，检查应用及可见动作的 ID、名称和说明。空查询列出所有可调用的应用，未命中返回空数组。列表只包含当前会话有权调用、已准入、在线且启用的动作，实例动作还需有可用实例。指定无权限的动作 ID 不会返回 Schema。

[详情](../../crates/aci-protocol/src/discovery.rs) 内联该动作输入输出引用的本地实体。其他动作、完整实体表和可执行路径不会随详情返回。SDK 保留注册代次 `generation` 和实例修订号。CLI 的 `invoke` 只读取本次调用的目标动作。

### MCP 调用示例

获授权的会话执行 `tools/list` 得到上表四个工具。下面是对已注册的文本应用发出的四个 `tools/call` 的 `params`，每行代表独立请求。

```jsonl
{"name":"search_apps","arguments":{"query":"文本"}}
{"name":"list_actions","arguments":{"app_id":"org.tandem.Text"}}
{"name":"describe_action","arguments":{"app_id":"org.tandem.Text","action_id":"trim_text"}}
{"name":"call_action","arguments":{"app_id":"org.tandem.Text","action_id":"trim_text","args":{"text":"  hello  "}}}
```

前两项的 `structuredContent` 分别是 `{"apps":[...]}` 和 `{"actions":[...]}`。第三项直接返回该动作详情，MCP 在会话内保存注册代次，模型无需填写。最后一项返回 `{"text":"hello","length":5}`。对象结果放在 `structuredContent`，其他结果以文本返回。

同一 MCP 会话最近一次查看的详情绑定到对应的应用和动作。已查看的目标发生变化时，调用会因 `StaleProvider`、`StaleContext` 或 `InstanceGone` 失败。重新查看详情，核对目标后再决定是否调用。没有查看过详情时，`call_action` 自行获取这一个动作的当前契约。

### SDK 调用示例

```rust
let client = Client::connect_from_env().await?;
let detail = client.describe_action("org.example.Documents", "get_selection").await?;
let selection = client.call_action(&detail, serde_json::json!({}), Some("A".into())).await?;
```

需要取消时，先用 `Client::request_action(&detail, args, instance)?` 取得请求 ID，再调用 `client.invoke(&req).await?`。编辑器和管理命令通过 `list()`、`describe(id)` 和 `watch_session` 获取完整注册记录，包括暂不可用的应用。持有完整记录的调用方使用 `client.call(&record, action, args, instance)`。

管理器占用会话总线名与接口 `org.tandem.Aci1`，路径 `/org/tandem/Aci1`。SDK 封装 `Register`、`Unregister`、`List`、`SearchApps`、`ListActions`、`DescribeAction`、`Authenticate`、`WhoAmI`、`Reload`、`Invoke`、`Cancel` 和 `Changed` 信号。常驻程序在自身连接的 `/org/tandem/Aci1/Provider` 对象实现 `org.tandem.Aci1.Provider`，只接受当前管理器发来的 `Execute` 和 `Cancel`。结构化数据使用 JSON 字符串，单个声明、调用和响应限制为 1 MiB。请求含请求 ID、应用和动作、版本、参数、实例、上下文版本、注册代次及超时。SDK 默认超时 15 秒，允许 1 至 20000 毫秒。

管理器按调用方连接和请求 ID 跟踪任务。同一客户端可用 `client.cancel(&req.request_id)` 请求停止。丢弃等待中的调用也会请求取消。按需程序会被终止，常驻程序用 `Provider::with_cancellation` 接收取消令牌，在耗时操作及写入前检查 `token.is_cancelled()`。已完成的写入无法由管理器回滚。

## UDS 双向接口

**谁监听由连接决定，谁调用由具体方法决定。** Manager 只监听一个 Unix 域套接字。Caller 和常驻 Provider 各自连入。Provider 先发起注册 RPC，随后在同一条全双工连接上接收 Manager 发起的执行 RPC。

```text
Caller                      Manager                      Provider
  │── 连接 ───────────────────▶│◀───────────────────── 连接 ──│
  │                           │◀──────── provider.register ──│
  │── app.search ────────────▶│                              │
  │◀──────── AppSummary[] ────│                              │
  │── action.list ───────────▶│                              │
  │◀───── ActionSummary[] ────│                              │
  │── action.describe ───────▶│                              │
  │◀──────── ActionDetail ────│                              │
  │── capability.invoke ─────▶│── provider.execute ─────────▶│
  │                           │◀──────── 结果或公开错误 ──────│
  │◀── 结果或 CallError ──────│                              │
```

### 应用接入

- 应用沿用同一份 `Manifest` 和同一个 handler。显式选择 UDS 时使用 `Provider::serve_uds()`、`Provider::serve_uds_with(receiver)` 或 SDK 命令行参数 `--aci-serve-uds`。业务代码可继续用 `Provider::with_cancellation` 与 `public_error`。
- 调用方用 `Client::connect_uds().await?` 取得独立会话，然后照常使用 `list`、`describe`、`request`、`invoke` 和 `cancel`。克隆同一个 Client 共享认证和请求 ID 空间。新连接需重新认证。`watch_session` 会重连、重新认证并刷新快照，不重放已发出的动作。
- `ACI_TRANSPORT=uds` 让使用默认 SDK 入口的 CLI、MCP、调用方、`--aci-serve` 和 `--aci-register` 选择 UDS。不设置或指定 `dbus` 则走 D-Bus。两端可独立选择，连接失败时不会自动换协议。按需应用只在注册时选择传输，执行时保持 `--aci-invoke` 和标准输入输出契约。
- 管理器无参数启动时接入 D-Bus，设置了 `XDG_RUNTIME_DIR` 时还会监听 UDS。显式使用 `--uds-only` 或 `--dbus-only` 可限制为单个入口。UDS 客户端直接连接已启动的管理器。每个运行目录只能有一个 UDS 监听者，演示的独立会话使用 `--dbus-only`。

### 原始协议

非 Rust 程序可对照[公共方法和参数](../../crates/aci-uds/src/wire.rs)、[双向 Peer](../../crates/aci-uds/src/peer.rs) 和[独立 Python 调用示例](../../scripts/check_aci_uds.py)。Rust 中通过 `aci_sdk::uds` 也可访问 `Peer::call`、`respond` 和 `notify`。

套接字位于 `$XDG_RUNTIME_DIR/aci/manager.sock`。运行目录须为当前用户所有且其他用户不可写。`aci` 子目录权限为 `0700`，套接字权限为 `0600`。双方核对 UID。管理器通过 Linux 对端凭据取得 PID，依照 `/proc/<pid>/exe` 核验可执行文件，分配独立连接身份。断开会话会清除其认证、取消在途请求并移除其常驻注册。

每帧以 4 字节大端无符号整数标记后续 UTF-8 JSON 的字节数。每条消息为单个 JSON-RPC 2.0 对象，正文上限 1 MiB，包含信封和整个目录响应。长度为零、过长或帧结构错误时关闭该连接。两端可同时使用相同的 RPC `id`，各自匹配响应。通知无 `id`，无需回复。调用方的 `request_id` 在本连接内标识一次动作，管理器分配的 `dispatch_id` 在提供方标识该次执行。取消时分别使用这两个标识。

| 发起方 → 接收方 | 方法 | 参数与结果 |
|---|---|---|
| Caller → Manager | `session.authenticate`、`session.access` | 传 `{token}` 认证或传 `{}` 查询，返回 `AccessGrant` |
| Caller → Manager | `app.search` | `{}` 或 `{"query":"文本"}`，返回 `AppSummary[]` |
| Caller → Manager | `action.list` | `{"app_id":"org.tandem.Text"}`，返回 `ActionSummary[]` |
| Caller → Manager | `action.describe` | `{"app_id":"org.tandem.Text","action_id":"trim_text"}`，返回 `ActionDetail` |
| Caller → Manager | `catalog.discover` | `{}` 返回 `Record[]`，支持 `filter` 下的 `app_id`、`effect` 和 `include_disabled`。默认含已禁用动作，`describe` 按应用过滤 |
| Manager → 已连接端 | `catalog.changed` | 通知带 `catalog_version` 和 `changed_apps`，当前空数组代表重新获取完整快照 |
| Caller → Manager | `capability.invoke` | `request_id`、`target: {app, action, version}`、`args`、`generation`，可带 `instance`、`revision`、`timeout_ms`。沿用 v1 的 15 秒默认值和 20 秒上限 |
| Caller → Manager | `capability.cancel`、`manager.reload` | 前者传 `{request_id}`，返回是否找到可取消的调用。后者传 `{}`，返回策略有无变化 |
| Provider → Manager | `provider.register`、`provider.unregister` | 传 `{manifest, on_demand}` 注册或更新完整声明，传 `{app}` 注销，成功返回 `null`。常驻更新和注销须使用注册连接 |
| Manager → Provider | `provider.execute` | `dispatch_id`、`app`、`action`、`version`、`args`、`instance`、`revision`、`generation` 和相对时限 `timeout_ms`。成功返回动作输出值 |
| Manager → Provider | `provider.cancel` | 通知带 `dispatch_id` 和 `reason`。耗时操作由 handler 主动检查取消令牌 |

调用失败时，JSON-RPC 的 `error.code` 是数字，`error.data` 携带下述 `CallError`。Provider 通过 `ProviderFailed` 的 `suberr` 提供公开详情。Manager 按允许的类别重建错误并判断写入状态。成功的业务结果一律放在 `result`。

## 调用错误

每个 Action 只声明 `input` 和成功值的 `output`。所有动作共用 [CallError Schema](../../crates/aci-protocol/call-error.schema.json)。这份标准 JSON Schema 独立于 Manifest 使用的子集。调用失败时走单独的错误通道。返回成功值时，ACI 不解释业务对象里的 `error` 或 `ok` 字段。

| 字段 | 负责方 | 含义 |
|---|---|---|
| `code` | ACI | 稳定的错误标识，可用作本地化键 |
| `message` | ACI | 英文说明和必要的处理建议 |
| `outcome` | ACI | 可选。写操作确定尚未交给提供方时为 `not_started`。可能已经执行时为 `unknown`，先核对结果，避免自动重试。缺省不代表可以重试 |
| `suberr` | 提供方 | 可选。允许字符串或任意 JSON，字段由提供方定义。只公开适合给调用者和 Agent 阅读的内容 |

Rust 提供方在 handler 内用 `Err(aci_sdk::public_error(detail))` 返回公开原因。内置提供方的错误和建议使用英文。普通 `anyhow` 异常的上下文留在提供方。下面两种写法都有效。

```rust
return Err(aci_sdk::public_error("The 'from' field is empty. Enter the text you want to replace."));
```

```rust
return Err(aci_sdk::public_error(serde_json::json!({
    "reason": "DestinationExists",
    "message": "The destination already exists.",
    "suggestion": "Choose a different file name or destination folder."
})));
```

### 传输与兼容

- 按需程序以非零状态退出，标准输出可写一行 `ACI_PROVIDER_ERROR_V1:{"public":"Choose an open document."}`。常驻程序在 D-Bus 的 `org.freedesktop.DBus.Error.Failed` 描述中发送相同内容。Rust SDK 自动完成。公开错误帧的 JSON 限制为 4096 字节，过长时降为带 `[truncated]` 的 UTF-8 文本。提供方只能提供详情，不能设置管理器的权限结论或写入状态。
- 旧版按需程序未发送错误帧时，管理器兼容读取 stderr 首行，至多 512 字节。过滤常见敏感标记和崩溃信息，无法保证识别所有敏感内容。提供方应避免在此写入调试日志、路径、凭据或用户原文。第三方错误保留原有语言。
- 管理器通过既有 Invoke 的 D-Bus 错误描述传递 `ACI_CALL_ERROR_V1:` 和错误 JSON。SDK 的 `Client::invoke` 保持原签名，调用方可以用 `err.downcast_ref::<aci_sdk::CallError>()` 获取字段。建议先升级管理器，再升级调用端和提供方。旧程序需要重新注册，新版本指纹可能需要重新核准。
- `aci-cli invoke` 调用失败时以非零状态退出，stderr 输出一行错误 JSON。MCP 的 `tools/call` 调用失败时用 `isError=true`，`content[0].text` 携带同一份 JSON。参数格式错误及 `InvalidArguments` 使用 JSON-RPC `-32602`，其 `data` 携带错误对象。提示供 Agent 自主判断，不能据此跳过写入授权。快捷指令保留内存中的错误供展示与用户主动诊断，审计不保存 ACI 步骤的错误正文。

发布构建后可用 `python3 scripts/check_aci_errors.py --show` 在临时目录和私有会话总线上验证两种模式，查看 CLI 和 MCP 返回的四组错误。调试构建可指定 `ACI_BIN_DIR=target/debug`。

## 授权和故障处理

管理器读取 `$XDG_CONFIG_HOME/aci/config.toml`，默认在 `~/.config/aci`。应用注册只发布声明。`List` 对所有调用方开放，返回的 `allowed` 表示提供方准入状态，`available` 表示程序可用性。按需声明仍保存在 `commands.json`。读取旧的 `approved` 字段后会按当前配置重新计算准入。管理器不保存调用参数和结果。

```toml
[policy]
allow_all = false
default_access = "discover"

[[providers]]
id = "org.example.Documents"
executable = "~/apps/document-provider"

[[clients]]
name = "native"
executable = "/opt/aci/my-client"
access = ["read", "write"]
```

- 提供方同时匹配应用 ID 和规范路径。原生调用方匹配连接进程的 `/proc/<pid>/exe`。两类路径均可选填 `sha256` 锁定文件本身的 64 位小写十六进制摘要。`aci-cli fingerprint` 给出的是包含声明和路径的组合指纹。按需程序执行前仍对同一文件描述符校验组合指纹。
- `allow_all = true` 仅放开提供方，适合隔离开发环境。`default_access` 可选 `discover`、`read` 或 `read_write`。发现权限本身不允许调用。声明和实例标签务必避免敏感内容。
- 每个 `[[clients]]` 规则必须在 `executable` 和 `token` 之间二选一。使用 `aci-cli policy token 名称 [--access read,write]` 生成独立凭据，默认只读。客户端用 `Client::connect_from_env()` 读取 `ACI_TOKEN`，或调用 `Client::connect_with_token`。MCP 的 `--token-file` 优先于环境变量，拒绝明文命令行参数。
- `Authenticate(token)` 成功后只在内存中绑定当前连接与 Token 摘要，断开即清除。已认证连接优先匹配当前 Token 规则。删除后回到默认权限，不再尝试路径规则。`WhoAmI()` 和认证成功的响应均为 `AccessGrant` JSON，含 `client`、`source`、`can_read` 和 `can_write`。
- `aci_sdk::watch_session` 同步目录与权限并在管理器重启后重新认证。MCP 使用 `watch_access` 只监听会话权限和连接状态，权限变化时通知宿主刷新工具。没有读写权限时工具列表为空。三个查询工具均标注只读。会话具备写权限时，通用 `call_action` 标注 `readOnlyHint=false`、`destructiveHint=true`。具体动作的读写类型见 `effect`。每次调用在独立连接上重新认证，管理器再次校验权限。删除或降级凭据会限制后续请求，已执行的写入不会回滚。
- 使用 `aci-cli policy init` 创建[初始模板](../../config/aci.toml)，`--force` 会重置整个配置。`policy check` 离线校验并输出脱敏统计，`policy allow ID PATH` 添加或更新路径，`policy deny ID` 从白名单移除。修改命令以 `0600` 原子保存，管理器离线时仍可使用。使用 `aci-cli access` 查询当前身份，`aci-cli reload` 强制重新读取。有效策略或准入变化时 `Reload` 返回 true 并发送 `Changed`。
- 配置在注册、发现、认证、权限查询和调用前检查，空闲时每两秒检查一次。缺失的路径会提示并跳过，安装程序后可强制重载。配置删除时恢复默认策略，语法错误时保留上一次成功加载的配置，冷启动时使用默认策略。配置含明文 Token，限定同一 Linux 用户的信任范围。能读取凭据或改写用户配置的进程不受此机制隔离。
- 快捷指令在「详情 → 操作来源」展示只读应用详情。工作流默认直接执行已获授权的读写动作，需要人工确认时可显式插入「请求确认」步骤；后台触发仍交给前台。其他客户端自行决定交互确认方式。应用必须如实声明副作用。
- v1 没有动作分类字段。快捷指令按输入输出契约归类。唯一输入为字符串字段 `text`，或无输入且输出对象包含字符串字段 `text` 的外部操作归「文本」，其余归「应用」。这个显示规则不参与授权、路由和指纹计算。

| 信号或错误 | 处理 |
|---|---|
| `ProviderNotAllowed` | 核对提供方 ID、路径和可选摘要。 |
| `InvalidToken`、`AccessDenied` | 检查当前凭据和动作所需读写权限。 |
| `ProgramChanged`、`Unavailable` | 重启常驻应用，或让新的按需程序重新注册。 |
| `StaleProvider`、`InstanceGone`、`StaleContext` | 重新获取目录并核对目标，用户决定是否重新运行。 |
| `InvalidArguments`、`InvalidResult`、`VersionMismatch` | 修正绑定或升级适配，不能用未经检查的数据继续执行。 |

## 运行日志与过期清理

`aci-manager` 通过 [日志模块](../../crates/aci-manager/src/logging.rs) 使用 `tracing` 输出脱敏结构化 JSONL 日志，同时写入本地按天切分文件与 `stderr`（便于 `systemd --user` / `journald` 采集）。

- **存储位置与权限**：日志保存在 `$XDG_STATE_HOME/aci/logs/aci-manager-YYYY-MM-DD.jsonl`（默认 `~/.local/state/aci/logs/`）；日志目录权限固定 `0700`，日志文件权限 `0600`，拒绝符号链接目标。
- **默认保留 14 天并自动清理**：管理器启动时、跨天写入切分文件时以及后台监控跨过午夜时，均会自动删除文件名日期早于 14 天的 `aci-manager-YYYY-MM-DD.jsonl` 文件，不触碰目录内其他文件，清理后记录 `log.cleanup` 事件。
- **日志级别控制**：优先读取 `ACI_LOG`，其次 `RUST_LOG`（支持 `error`、`warn`、`info`、`debug`、`trace` 或 `aci_manager=debug` 格式），默认 `info`。正常分层发现记在 `debug`，拒绝或异常记在 `warn`。
- **关键链路覆盖**：完整记录 `manager.start` / `manager.stop`、`policy.reload`（含配置加载/热刷失败与缺失可执行文件告警）、`session.auth` / `session.disconnect`、`provider.register` / `provider.unregister`、`discovery.query`、`capability.invoke`（含 `t_gate_ms`、`t_activate_ms`、`t_exec_ms`、`t_total_ms` 四段耗时、`backend`、`error_code` 与写操作 `outcome`）、`capability.cancel` 与 `log.cleanup`。
- **脱敏边界**：绝不记录调用参数 `args`、业务返回值、`suberr` 原文、搜索关键字 `query`、窗口实例标签及会话 Token 明文。

独立工程的复验方式见 [README](../../README.md)。
