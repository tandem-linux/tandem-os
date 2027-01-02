# tandem OS · 原生 Rust Wayland 桌面

Debian 13 amd64 上的原生 Rust Wayland 桌面环境与 Agent 运行平台。桌面与核心服务由 Rust 主导（零 Sway、零旧版 Qt 桌面依赖），围绕 **Smithay 定制合成器（`tandem-compositor`）**、**GPUI 桌面外壳（`apps/shell`）** 与 **Rust ACI 行动总线（`services/aci`）** 构建。

系统六层架构与仓库边界见 [ARCHITECTURE.md](ARCHITECTURE.md)，桌面与原生应用 UI 强制设计规范见 [docs/DESIGN-GUIDELINES.md](docs/DESIGN-GUIDELINES.md)，模块入口见 [docs/MODULES.md](docs/MODULES.md)，当前路线图见 [docs/ROADMAP.md](docs/ROADMAP.md)。

## 核心组成

- **L5 桌面体验层（`apps/shell/crates/tandem-shell`）**：单进程多 `zwlr-layer-shell-v1` GPUI 桌面外壳，包含 V4 液态玻璃背景与壁纸、顶部栏（`TopBar`）、浮动扩展坞（`TandemDeck`）、右侧控制中心抽屉（`RightDrawer`）、`///` 全局启动器、通知弹窗（`ToastOverlay`），以及遵循 [DESIGN-GUIDELINES.md](docs/DESIGN-GUIDELINES.md) 的 16 个内置原生应用（文件、设置、软件中心、系统监视器、截图、磁盘工具、归档实用工具、密码与密钥、预览、视频、文本编辑、提醒事项、时钟、AI 助手、隐私与安全性、本地模型）与独立 Live 可视化系统安装器（`tandem-installer`）。详见 [apps/shell/README.md](apps/shell/README.md)。
- **L4 核心服务层（`apps/shell/crates/tandem-core`，`#![forbid(unsafe_code)]`）**：通过 `TANDEM_COMP_SOCKET` JSON IPC 与事件流驱动合成器，内置 `org.freedesktop.Notifications` 通知服务、`org.kde.StatusNotifierWatcher` SNI 托盘、Finder 级文件元数据/排序/回收站与撤销、Dual-SquashFS + LUKS2 安装引擎（配合 `tandem-installd`）、剪贴板历史、亮度/媒体/设备状态、主题配置及各内置应用领域服务。
- **L2 Wayland 合成器（`tandem-compositor`）**：基于 `pop-os/cosmic-comp`（Smithay）软分叉，提供 niri 风格的声明式 JSON IPC、`EventStream` 与 `tandem_glass_v1` 物理折射液态玻璃管线（协议定义见 `apps/shell/protocols/tandem-glass-v1.xml`）。
- **L3-A Rust ACI 行动总线（`services/aci`、`services/window-actions`、`services/task-actions`）**：零 UI 依赖的 Rust 协议、UDS/D-Bus 管理器、SDK、MCP 桥接与原子动作提供方，配合 `services/file-actions` 事务安全内核。
- **L3-B A2UI 声明式界面通道（`services/wish-gateway`、`workers/wish-model`）**：零第三方依赖的 Go 流式网关与可选本机 Qwen3 清单适配器。
- **L1 系统平台支撑（`platform/boot`、`platform/systemd`、`platform/diagnostics`）**：Debian 13 Plymouth 开机主题、systemd 用户按需套接字单元以及只读目标机诊断工具。

## 本地构建与验证

在 Debian 13 amd64 环境中，准备 Rust 稳定工具链（支持 edition 2024）、Go 1.22+、Node.js 18+、Python 3.11+ 与常规 Wayland/Vulkan 开发库后，从仓库根目录执行：

~~~bash
# 构建 GPUI 桌面外壳与 Go 网关
./build.sh

# 按模块构建
./build.sh --shell       # apps/shell (tandem-shell + tandem-installd)
./build.sh --installer   # Live 可视化系统安装器 (tandem-installer + tandem-installd)
./build.sh --aci         # services/aci 工作区
./build.sh --agent       # services/aci + window-actions + task-actions
./build.sh --gateway     # services/wish-gateway

# 零风险预览可视化系统安装器（Mock 模式，不触碰宿主磁盘）
./run.sh --installer --mock

# 运行离线检查与测试
./scripts/check.sh

# 构建 Debian 13 安装包（apps/shell/dist/，附 SHA256SUMS）
./build.sh --deb apps/shell/dist
~~~

更多 `tandem-shell` 与 `tandem-compositor` 打包及并行会话安装说明见 [apps/shell/README.md](apps/shell/README.md)。

## 目录约定

~~~text
AGENTS.md                  开发者与自动化 Agent 架构边界及 UI 设计强制护栏
apps/shell/                原生 Rust Wayland 桌面（tandem-shell、tandem-core、tandem-installer/installd、协议、着色器与 Debian 打包）
services/aci/              独立 Rust ACI 协议、管理器、CLI、MCP 与 Python SDK（与 tandem-linux/aci 树哈希同步）
services/window-actions/   Rust 窗口布局与受限桌面动作提供方
services/task-actions/     Rust 任务、日历、音频与跟进清单调度器
services/file-actions/     Linux 原子批量改名/移动事务层与安全测试
services/wish-gateway/     Go 流式 A2UI 网关与本地规则引擎
workers/wish-model/        可选本机 Qwen3 推理与受限 A2UI 帧适配器
platform/boot/             可选 Plymouth 开机主题及检查
platform/systemd/          用户级按需套接字与服务单元
platform/diagnostics/      目标机只读 Wayland / logind / 电源诊断脚本
experiments/aci/           ACI 函数声明清单与 Bubblewrap 隔离探针
scripts/  tests/           仓库检查、ACI 兼容性校验与单元验证
docs/  .github/workflows/  架构文档、UI/HIG 设计规范、模块地图、路线图与 CI 工作流
~~~

> 注：`apps/shell/session/sddm-theme/` 保留用于当前 SDDM 登录管理器的主题接入；桌面主体、合成器、核心服务与 ACI 均完全基于 Rust，零 Qt 桌面依赖。

## 许可

主仓自有代码与文档采用 [MIT + NO CLAUDE License 1.0](LICENSE)（`LicenseRef-MITNC-1.0`）；`apps/shell` 工作区独立声明见 `apps/shell/Cargo.toml`；内嵌 ACI 适用 [services/aci/LICENSE](services/aci/LICENSE)；第三方组件与模型遵循各自许可。
