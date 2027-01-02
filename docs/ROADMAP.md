# tandem OS · 路线图（Rust 主线）

tandem OS 已全面切换为 **Debian 13 amd64 + 原生 Rust Wayland 技术栈**，移除了历史 C++ / Qt 6 / QML 桌面与 Sway 粘合层。目标是打造兼具液态玻璃质感与严格权限边界的原生 Linux 桌面及 Agent 操作平台。

## 已完成基础能力

- **L2 原生 Wayland 合成器（`tandem-compositor`）**：基于 Smithay / `cosmic-comp` 软分叉，落地 `TANDEM_COMP_SOCKET` 声明式 JSON IPC / `EventStream` 以及 `tandem_glass_v1` 物理折射液态玻璃着色管线。
- **L5 GPUI 桌面外壳与 16 个内置原生应用（`apps/shell/crates/tandem-shell`）**：实现单进程多 `zwlr-layer-shell-v1` 桌面（V4 多主题壁纸、顶栏 `TopBar`、浮动 `TandemDeck`、右侧控制中心 `RightDrawer`、`///` 全局启动器、通知弹窗），并沉淀 [DESIGN-GUIDELINES.md](DESIGN-GUIDELINES.md) 规范与 16 个第一方原生应用（文件 Finder、设置、软件中心、系统监视器、截图、磁盘工具、归档实用工具、密码与密钥、预览、视频、文本编辑、提醒事项、时钟、AI 助手、隐私与安全性、本地模型）。
- **Live 可视化系统安装器（`tandem-installer` + `tandem-installd`）**：落地无特权 GPUI 向导前端与特权 UDS 后端，支持 Dual-SquashFS 部署、UEFI 与 BIOS GPT 分区、独立 `/boot` + `argon2id` LUKS2 全盘根加密，以及 `--mock` / `--allow-loop-only` 安全验证模式。
- **L4 核心服务（`apps/shell/crates/tandem-core`）**：在 `#![forbid(unsafe_code)]` 约束下实现合成器 IPC、Freedesktop 通知守护、SNI 系统托盘、Finder 级文件元数据/排序/回收站与撤销、剪贴板历史、亮度/媒体/设备状态、主题同步及各内置应用领域引擎。
- **L3-A Rust ACI 行动总线（`services/aci`、`window-actions`、`task-actions`）**：完成协议、UDS/D-Bus 管理器、CLI、MCP、Python SDK 与原子文件事务内核（`services/file-actions`）。
- **Debian 13 独立打包**：`apps/shell/packaging/build-tandem-next-deb.sh` 支持零 Sway、零旧版 Qt 桌面依赖的 `.deb` 产出与并行会话部署。

## 下一阶段重点

1. **打通 GPUI 桌面与实时 Rust ACI 守护进程**：把 `services/aci`、`services/window-actions`、`services/task-actions` 和 `services/file-actions` 的实时 UDS/D-Bus 会话全链路接入 `tandem-shell` / `tandem-core` 的 AI 助手与隐私审计视图，闭环跨应用原子审批与一键逆序撤销。
2. **Dual-SquashFS Live ISO 镜像组装与 OOBE**：在 `vm/tandem-distro` 镜像管线中集成 `tandem-installer` / `tandem-installd`（`02-live.squashfs` 覆盖层），补齐首次开机引导（OOBE）与离线驱动仓库。
3. **实机硬件与多屏验收**：在实体 Debian 13 设备上完成原生 GPU（Intel/AMD/NVIDIA 混合显卡 Vulkan/GLES）、多屏热插拔、分数缩放、睡眠唤醒、锁屏与网络/蓝牙全链路验收。
4. **登录与锁屏进一步 Rust 化**：评估将当前 SDDM QML 登录主题（`apps/shell/session/sddm-theme/`）演进为原生 Wayland / Rust 登录器（如 `greetd` + GPUI greeter），实现端到端全栈统一。
