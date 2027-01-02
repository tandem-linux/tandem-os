# tandem OS · 路线图（Rust 主线）

tandem OS 已全面切换为 **Debian 13 amd64 + 原生 Rust Wayland 技术栈**，移除了历史 C++ / Qt 6 / QML 桌面与 Sway 粘合层。目标是打造兼具液态玻璃质感与严格权限边界的原生 Linux 桌面及 Agent 操作平台。

## 已完成基础能力

- **L2 原生 Wayland 合成器（`tandem-compositor`）**：基于 Smithay / `cosmic-comp` 软分叉，落地 `TANDEM_COMP_SOCKET` 声明式 JSON IPC / `EventStream` 以及 `tandem_glass_v1` 物理折射液态玻璃着色管线。
- **L5 GPUI 桌面外壳（`apps/shell/crates/tandem-shell`）**：实现单进程多 `zwlr-layer-shell-v1` 桌面，覆盖 V4 多主题壁纸与背景、顶栏（`TopBar`）、浮动 `TandemDeck`、右侧控制中心抽屉（`RightDrawer`）、`///` 全局启动器、通知弹窗以及内置文件管理、设置等应用框架。
- **L4 核心服务（`apps/shell/crates/tandem-core`）**：在 `#![forbid(unsafe_code)]` 约束下实现合成器 IPC、Freedesktop 通知守护、SNI 系统托盘、文件操作与撤销、剪贴板历史、亮度/媒体/设备状态与主题同步。
- **L3-A Rust ACI 行动总线（`services/aci`、`window-actions`、`task-actions`）**：完成协议、UDS/D-Bus 管理器、CLI、MCP、Python SDK 与原子文件事务内核（`services/file-actions`）。
- **Debian 13 独立打包**：`apps/shell/packaging/build-tandem-next-deb.sh` 支持零 Sway、零旧版 Qt 桌面依赖的 `.deb` 产出与并行会话部署。

## 下一阶段重点

1. **完善内置原生应用（`apps/shell`）**：将 `tandem-core` 与 `tandem-shell` 中的内置应用（任务、助手、模型管理、审计、系统监视、磁盘、软件商店、截图、归档、编辑器、密钥环等）从脚手架推进到完整可用状态。
2. **打通 GPUI 桌面与 Rust ACI 运行时**：把 `services/aci`、`services/window-actions`、`services/task-actions` 和 `services/file-actions` 直接接入 `tandem-shell` / `tandem-core`，建立原生本机审批弹窗、撤权边界与审计视图。
3. **系统级可视化安装器与 Live ISO**：结合 `vm/tandem-distro` 分支的 Debian 13 Live ISO 管线，补齐物理磁盘可视化安装器（优先评估 Rust/GPUI 前端或 Calamares/无头后端方案）与首次开机引导（OOBE）。
4. **实机硬件与多屏验收**：在实体 Debian 13 设备上完成原生 GPU（Intel/AMD/NVIDIA 混合显卡 Vulkan/GLES）、多屏热插拔、分数缩放、睡眠唤醒、锁屏与网络/蓝牙全链路验收。
5. **登录与锁屏进一步 Rust 化**：评估将当前 SDDM QML 登录主题（`apps/shell/session/sddm-theme/`）演进为原生 Wayland / Rust 登录器（如 `greetd` + GPUI greeter），实现端到端全栈统一。
