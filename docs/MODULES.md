# tandem OS 4.0 · 模块地图

以 Debian 13 上的 C++、Qt Quick 和 QML 原生桌面为主线。按用户功能和维护责任划分，已有 **14 个功能模块**，其中 **2 个适合独立托管的后台服务**。另有 **2 项隔离实验**，以及仓库之外的 Web、Flutter 两个对照项目。

这份清单按功能计数。同一功能可能跨几个文件，一个进程也可能承载多项功能。模块有源码并不意味着所有设备、外部服务或模型都已验收。服务的启用情况要在目标机上检查。

## 从哪里改

下表中 `qml/`、`tests/`、`tools/` 和单独的头文件名均相对 `apps/desktop/`。以 `services/`、`workers/`、`platform/` 开头的是仓库根目录下的路径。

| 编号 | 维护职责 | 实现入口 | 变更后重点检查 |
| --- | --- | --- | --- |
| 01 | 桌面、主题与动效 | `qml/Main.qml`、`Glass.qml`、`SceneTexture.qml`、`assets/` | 明暗主题、软件渲染回退、减少动态效果。用 `tests/desktop.py` 检查基本交互 |
| 02 | 窗口、台前调度与多桌面 | `qml/AppFrame.qml`、`WindowBar.qml`、`WindowSurface.qml`、`Overview.qml`、`Main.qml` | 自有窗框、标题栏、切换、组合、跨空间移动和恢复。见 `tests/window-frame.py` 和 `tests/spaces.py` |
| 03 | 顶部菜单、Dock、启动器与全局搜索 | `qml/MenuBar.qml`、`DesktopMenu.qml`、`Dock.qml`、`LaunchGrid.qml`、`Finder.qml` | 菜单跟随前台窗口。全局搜索调用 08，结果定位回 07 |
| 04 | 控制中心与系统设备 | `qml/ControlPanel.qml`、`SettingsPane.qml`、`SystemServices.h` | 设备开关、音量、亮度和授权失败。先跑 `tests/system.sh`，再上目标硬件 |
| 05 | 通知与活动 | `NotificationService.h`、`qml/ActivityCenter.qml`、`tools/activity` | 会话通知、勿扰、任务进度和跳转。见 `tests/integration.py` |
| 06 | 小组件与天气 | `qml/Widgets.qml`、`CardFace.qml`、`WeatherStore.qml`、`WidgetsBackend.h`、`WeatherNetwork.h` | 固定、叠放、数据刷新、离线和无权限状态。见 `tests/cards.py`、`tests/widgets.sh` |
| 07 | 文管与真实磁盘操作 | `qml/FileManager.qml`、`DiskView.qml`、`FileSheets.qml`、`FileOps.h`、`FileSupport.h` | 双栏、预览、权限、移动与还原。用临时目录跑 `tests/ops.sh` 和 `tests/files.py`，外接卷和网络盘另验 |
| 08 | 本地索引、搜索与 OCR | `services/indexd/` 的 `main.cpp`、`FileIndex.cpp`、`FileIndex.h` | 用户选择索引范围。检查增量更新、单写入者、暂停、清除与资源释放。见 `tests/index.sh` 和 `--stress` |
| 09 | 可选的向量编码 | `workers/semantic/semantic-worker.cpp`、`services/indexd/Embedding.h` | 按需启动、空闲退出。需另配 ONNX Runtime 和授权权重。测试图只验证推理链路，真实召回率要另测 |
| 10 | 手记与内部资料库 | `qml/NotesEditor.qml`、`Library.qml`、`FilesPane.qml` | 新建、检索、导入导出和迁移。保留历史手记，不混用 07 的系统废纸篓 |
| 11 | 许愿画室与 A2UI 运行时 | `qml/StudioPane.qml`、`WishStore.qml`、`WishEngine.js`、`WishPane.qml`、`WishStream.h` | 本地规则、流式更新、目标窗口校验、失败回滚、已有数据保留。见 `tests/integration.py` |
| 12 | 许愿网关 | `services/wish-gateway/` 的 `main.go`、`gateway.go`、`stream.go` | Go 服务面向 11。网关的本地规则模式仍调用 Node.js。`tests/reference-gateway/` 是历史 Python 参考实现。修改接口要验证新服务本身 |
| 13 | Wayland 会话、登录、锁屏及 Debian 安装 | `platform/session/`、`platform/systemd/` | 检查 Sway 启停、SDDM 主题、锁屏就绪和软件包内容。真实登录、解锁和睡眠恢复在有备用登录路径的机器上验收 |
| 14 | Plymouth 开机主题 | `platform/boot/` | 先运行 `python3 platform/boot/check.py`。实际开机、磁盘解锁和回退需要单独验证 |

### 模块 02 的 Agent 接口

[Wayland 窗口工作区](AGENT.md) 让 Agent 查询自有窗口、申请布局和撤销。入口在 `tools/tandem-agent`，离线演练在 `tools/window-demo`。Rust 动作与协议在 `services/window-actions/`，复用 `services/aci/` 的 SDK、调度和 MCP。Qt 的 `WindowActions.cpp` 验证本地会话并保存单步撤销状态，`qml/WindowReview.qml` 负责本机确认。提供方随桌面会话退出，不新增常驻系统服务。修改后运行 `tests/window-actions.sh` 的 launcher、light 和 dark 三组检查。

可选中文入口在 `qml/LocalAgent.qml`、`LocalAgent.cpp`、`tools/local_plan.py` 和 `tools/intent.mjs`。MCP SDK 宿主在 `tools/tandem_host.py`。桌面本次启动的宿主接收用户输入，单独启动一个隔离推理进程。推理结束后，Rust 提供方按任务登记可见动作，Qt 再核对同一任务、进程与预览。复验见 [本机助手](AGENT.md#本机中文助手)。

## 为什么只选两个用户服务

| 职责 | 生命周期与边界 |
| --- | --- |
| 索引（08） | C++ 管理 SQLite、目录监听和搜索。目录状态可供文管、全局搜索和小组件复用。用 `tandem-indexd.socket` 按需启动，避免多个客户端各建一份索引或并发写同一数据库 |
| 网关（12） | Go 负责请求与流式传输。可借助 `tandem-wish-gateway.socket` 按需启动，独立处理网络失败和取消。模型凭据留在本机网关侧，不放进 QML 或仓库 |
| 编码（09） | 生命周期由索引侧管理，无模型时无需驻留。再加一套自启动服务会造成重复拉起和额外占用 |
| 其余模块 | 窗口、菜单、通知、输入和确认对话框跟随当前图形会话。设备能力沿用宿主服务，开机与登录由各自的系统组件管理 |

两个 `.socket` 和对应的两个 `.service` 组成两组功能。安装单元、监听套接字、工作进程正在运行是三种状态。按需模式下，进程未启动可能是正常状态。systemd 的用户级进程管理不能替代应用授权和沙盒。

## 隔离实验与维护路线

- **实验 A，ACI Manage 上下文与函数调度。** `experiments/aci/Context.js`、`AppFunctions.js`、`app-functions.json` 与 `probe.py` 验证选区、审批、固定与撤销。示例 MCP 清单只描述接口。[Rust ACI](../services/aci/README.md) 独立工作区已通过真实 MCP、文管只读联调。隔离用例仅返回选中数量。正式接入还需对象授权、真实会话撤权与本机审批。
- **实验 B，Bubblewrap 沙盒。** `experiments/aci/sandbox_probe.py` 独立测试两份样本文件的可见性。正式托管 Agent 还需限制通信、资源、外发和继承的文件描述符。未把沙盒测试当作已接入的 Agent 服务。
- **对照项目。** Web 留作交互验证，Flutter 留作跨端对照。此仓库不含两者的代码、编译缓存和影片。若将来共用协议，优先共享接口定义和兼容性测试，再按版本节奏决定是否合并仓库。

重构时按功能逐步迁移。优先将 07 的磁盘操作、08 的检索和 11 的界面渲染边界固定下来。只有出现独立权限、故障隔离或跨应用复用需求时才增加进程。每次调整服务都应验证客户端断连、重启、超时取消、文件描述符回收、空闲写入以及日志量。

仓库目录、首次提交和发布方式见同目录的 [GITHUB.md](GITHUB.md)。
