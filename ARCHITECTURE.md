# tandem OS · 系统分层与组织仓库映射

组织：`github.com/tandem-linux`

tandem OS 面向「让 Agent 可以放心、快速使用」的原生 Linux 桌面环境。系统按六层职责解耦，**行动总线（ACI）**与**声明式界面协议（A2UI）**作为并列双通道由 **Agent Runtime** 调度，桌面层同时作为用户交互外壳与最终信任锚点（权限审批、接管即停与一键撤销）。

## 分层架构设计图

```mermaid
flowchart TD
    L5["L5 桌面体验层 (Desktop & Apps) — 窗框 · Dock · 文管 · 手记 · 审批与撤销 UI"]
    L4["L4 Agent Runtime — 本机 Qwen3/BGE · MCP 宿主 · Bubblewrap 沙盒 · 互斥与撤权"]
    L3A["L3-A ACI 行动总线 (tandem-linux/aci) — 协议 · UDS/D-Bus · 授权路由 · 撤销"]
    L3B["L3-B A2UI 界面通道 — Go 流式网关 · 受限组件 Schema · 状态保留与回滚"]
    L2["L2 Wayland 窗管层 (Compositor) — Sway/niri · 焦点真值 · 玻璃模糊 · 锁屏边界"]
    L1["L1 系统服务层 (System Services) — Debian · systemd · D-Bus · 设备 · indexd"]

    L5 -->|"用户意图 / 本机审批 / 渲染宿主"| L4
    L4 -->|"执行原子动作"| L3A
    L4 -->|"推送流式界面"| L3B
    L3A --> L2
    L3B --> L2
    L2 --> L1
    L5 -.->|"桌面自有应用注册为 Provider"| L3A
```

```text
      ┌────────────────────────────────────┐
      │  L5  桌面体验层 (Desktop & Apps)   │
      │ 窗框/Dock/文管/手记 · 审批与撤销UI │
      └─────────────────┬──────────────────┘
                        │ 用户意图 / 审批 / 渲染宿主
      ┌─────────────────▼──────────────────┐
      │  L4  Agent Runtime (智能运行时)    │
      │  模型推理/MCP宿主/沙盒/互斥与撤权  │
      └────────┬──────────────────┬────────┘
               │ 调系统/应用动作   │ 推流式界面
 ┌─────────────▼──────┐  ┌────────▼─────────────┐
 │ L3-A  ACI 行动总线 │  │ L3-B  A2UI 界面通道  │
 │ 协议/路由/授权/撤销│  │ 网关/流式Schema/回滚 │
 └─────────────┬──────┘  └────────┬─────────────┘
               └────────┬─────────┘
      ┌─────────────────▼──────────────────┐
      │  L2  Wayland 窗管层 (Compositor)   │
      │ Sway/niri · 焦点真值/玻璃模糊/锁屏 │
      └─────────────────┬──────────────────┘
      ┌─────────────────▼──────────────────┐
      │  L1  系统服务层 (System Services)  │
      │ Debian/systemd/D-Bus/设备/indexd   │
      └────────────────────────────────────┘
```

## 仓库与目录映射

现阶段以 **`tandem-linux/tandem-os`** 与 **`tandem-linux/aci`** 双仓维护，两仓之间通过 `scripts/aci-compat.json` 校验 `services/aci` 的精确 Git 树哈希保持一致：

| 架构层 | 所属仓库 | 目录路径 | 职责边界 |
| --- | --- | --- | --- |
| **L1 系统服务层** | `tandem-linux/tandem-os` | `platform/{systemd,session,boot,diagnostics}/`、`services/indexd/` | Debian 会话与打包、systemd 按需套接字、SDDM/Plymouth、系统设备桥接、本地文件索引与 OCR |
| **L2 Wayland 窗管层** | `tandem-linux/tandem-os` | `platform/wayland-lab/` | Sway/niri 合成器适配、只读焦点授权、跨进程玻璃模糊与分数缩放验证（定型自研/定制合成器后可独立为 `tandem-compositor`） |
| **L3-A ACI 行动总线** | `tandem-linux/aci`（主仓 `services/aci/` 同步） | `services/aci/`、`services/window-actions/`、`services/file-actions/` | 零 UI 依赖的 Rust 协议/UDS/SDK/管理器/MCP、系统提供方、窗口与文件原子动作及单步/逆序撤销 |
| **L3-B A2UI 界面通道** | `tandem-linux/tandem-os` | `services/wish-gateway/`、`apps/desktop/qml/Wish*`、`StudioPane.qml`、`WishStream.h` | Go 流式网关、受限声明式组件渲染、状态保留与失败回滚 |
| **L4 Agent Runtime** | `tandem-linux/tandem-os` | `workers/{wish-model,semantic}/`、`experiments/aci/`、`apps/desktop/tools/` | 本机 Qwen3 与 BGE 向量推理、跨会话模型互斥、MCP Host、Bubblewrap 沙盒隔离、锁屏/切桌/休眠撤权 |
| **L5 桌面体验层** | `tandem-linux/tandem-os` | `apps/desktop/` | 公共 B 版玻璃窗框、菜单栏/Dock/启动器/控制中心/小组件、文管、手记、许愿画室、本机确认与撤销 UI |

## 从桌面到总线再回到桌面

[任务中心](docs/TASKS.md)在 Qt 前台绑定目录授权、选区版本和一次性确认。[任务调度器](services/task-actions/README.md)通过私有 ACI 管理器发现索引、复核、手记和清单四个提供方的八个动作。原图核对进度随手记保存。独立 A2UI 清单由许愿画室本地管理。两项结果用同一任务编号关联，各自提交并核验，逐步逆序撤销。重启后从这两个存储重建回执，授权不随回执恢复。外部开发者可用 [Python SDK](services/aci/sdk/python/README.md) 或 Rust SDK 接入各自的管理器。

[本机助手](apps/desktop/qml/LocalAgent.qml)通过 [TaskIntent.js](apps/desktop/qml/TaskIntent.js) 区分窗口请求、按索引查询和仅处理选区。图片请求只转交任务意图，选区由桌面绑定。选区不可用时停止处理。窗口请求仍受本机模型分类和独立权限检查约束。

[TaskGoal.js](apps/desktop/qml/TaskGoal.js)处理省略中间步骤的整理请求。输入是用户的短句、图片选区计数和可用功能标志。它从待办、清单等目标回溯前置条件，把有序步骤和候选动作交给 [GoalReview.qml](apps/desktop/qml/GoalReview.qml)。已有清单只需核对未完成项。图片来源需要复核和保存清单。检索请求经原有路由器与任务解析器交叉检查，不能借改写改变查询词或新增手记。

界面只传回选项编号。选择时桌面再次规划，核对输入、焦点、工作区、数据源和选项，再调用已有的审批入口。图片引用和清单内容留在各应用内。规划器不持有 ACI 授权，不自行运行模型或执行写入。

明确要求交给清单应用时，助手先异步发现经过审核的包。只有应用编号、名称和摘要进入规划器。目的应用与检索词分开传递。输入改变、失焦或切换工作区会取消当前发现请求。计划页列出来源、目标及必要步骤。新建任务与已有清单共用同一个前台核对入口。

手记和清单使用原有任务编号及可选的 `taskInboxRequested` 布尔字段。默认待办保留旧记录格式。选择其他应用后，保存时另记 `taskChecklistTarget`，包含 `id`、`name` 和 `binding`。这些字段不授予任何权限。[回执](apps/desktop/qml/TaskReceipts.js)按手记和清单创建时间中较晚的一项排序。两份记录声明的目标不一致时，停止提示交付。恢复只回到回执，点击核对才重新发现应用、比较摘要和名称、查询状态。应用版本不匹配时，不发送任务编号。仅保存手记、用户接管或撤销时清除相应提醒。

[清单应用宿主](apps/desktop/tools/inbox_host.py)从已保存的任务清单发起。默认核对 `org.example.Inbox`。用户切换应用时，宿主按[受信任的包声明](docs/CHECKLIST-APPS.md)在一次性目录检查实际注册的名称、三个全局动作的契约和注册代次。每个目标使用单独的临时管理器。桌面仅保存本次发现的应用编号、名称和内容摘要，切换即取消旧会话。再次核对和确认时检查包摘要，程序更新后需要重新选择。预览前仅按操作编号查状态，确认创建和撤销使用两份独立的内存审批记录。程序退出后可用同一编号查询所选应用自己的回执。另一份应用数据不随手记和清单的撤销而变动。桌面不会沿用窗口 MCP 的授权，也不会让模型读取待办库。

### 前台文件选区

[RenameSession](apps/desktop/RenameSession.h) 仅在已登录的普通 Wayland 桌面或隔离测试中启用。用户在真实目录中选中文件时，Qt 记录文件和父目录身份。临时对象随窗口、选区和会话失效。确认时再次查询 login1 的会话和电源状态。

[文件宿主](apps/desktop/tools/rename_host.py) 与本机待办共用[启动逻辑](apps/desktop/tools/private_aci.py)。每次复核都启动独立的 UDS 管理器和指定提供方，核对动作清单、签名和注册代次。桌面选区和已绑定的目标目录经封存的内存文件交给提供方。ACI 的读取动作仅接收本次作用域编号，写入动作还需用户复核过的操作编号和 Workflow 审批。文件名和目录只能随复核结果返回，动作输入不接受路径。

| 请求 | 只读复核 | 通过审批后执行 |
| --- | --- | --- |
| 给选中的文件加前缀 | `preview_rename` | `rename_selected` |
| 撤销最近一次改名 | `latest_rename` | `undo_rename` |
| 移动选中的文件 | `preview_move` | `move_selected` |
| 撤销最近一次移动 | `latest_move` | `undo_move` |

移动目标由实际打开的另一栏或本机常用目录解析。审批同时绑定双方目录。改名动作升级至版本 2，新增的移动动作为版本 1。所有结果带 `target`，改名返回空字符串。两类操作使用同一个撤销栈。若最近一批属于另一种操作，返回 `other` 并隐藏该批文件信息，用户需另行发起正确类型的复核。

写入由[文件事务层](services/file-actions/STORE.md)逐个提交。桌面关闭写入管道时，提供方在下一次文件操作前收到撤权。进程退出后必须重新复核最近一批。临时审批不会跨越重启。

## 后续演进边界

- **对外预览包分发（不公开主仓源码）**：新增 `tandem-linux/tandem-releases`（零源码，只挂 Releases 产物、校验值、验收说明与 Issues）。
- **自定义 Wayland 合成器**：从 `platform/wayland-lab/` 独立为 `tandem-linux/tandem-compositor`。
- **完整可引导系统镜像与 APT 源**：新增 `tandem-linux/tandem-distro`（维护 `mkosi` / `live-build` 配方与版本锁定清单）。
