# tandem OS · 系统分层与组织仓库映射

组织：`github.com/tandem-linux`

tandem OS 是面向「原生液态玻璃体验」与「让 Agent 可以放心、快速使用」的 Rust 主导 Linux Wayland 桌面环境。系统按六层职责解耦：**L2 合成器**、**L4 核心服务与 Agent 运行时**、**L3-A 行动总线（ACI）** 与 **L5 桌面体验外壳** 均以 Rust 为主力语言构建（零 Sway、零旧版 Qt 桌面依赖），桌面外壳同时作为用户交互层与最终信任锚点（权限审批、接管即停与单步/逆序撤销）。

## 分层架构设计图

```mermaid
flowchart TD
    L5["L5 桌面体验层 (apps/shell · GPUI) — TopBar · TandemDeck · RightDrawer · Launcher · 内置应用与审批 UI"]
    L4["L4 核心服务与 Agent 运行时 (tandem-core · workers) — 通知/SNI托盘/文件/剪贴板 · 本机模型 · 沙盒与撤权"]
    L3A["L3-A ACI 行动总线 (tandem-linux/aci) — Rust 协议 · UDS/D-Bus · 授权路由 · 原子动作与撤销"]
    L3B["L3-B A2UI 界面通道 (services/wish-gateway) — Go 流式网关 · 受限组件 Schema · 状态保留与回滚"]
    L2["L2 Wayland 合成器层 (tandem-compositor) — Smithay / cosmic-comp · JSON IPC · tandem_glass_v1 折射管线"]
    L1["L1 系统服务层 (System Services) — Debian 13 · systemd · D-Bus · SDDM · Plymouth · 诊断"]

    L5 -->|"用户意图 / 本机审批 / 渲染宿主"| L4
    L4 -->|"执行原子动作"| L3A
    L4 -->|"推送流式界面"| L3B
    L3A --> L2
    L3B --> L2
    L2 --> L1
    L5 -.->|"通过 TANDEM_COMP_SOCKET 通信"| L2
    L5 -.->|"桌面自有应用注册为 Provider"| L3A
```

```text
      ┌──────────────────────────────────────────┐
      │   L5  桌面体验层 (apps/shell · GPUI)     │
      │ TopBar/Deck/Drawer/Launcher/内置应用/审批 │
      └────────────────────┬─────────────────────┘
                           │ 用户意图 / 审批 / 领域调用
      ┌────────────────────▼─────────────────────┐
      │ L4  核心服务与 Agent 运行时 (tandem-core) │
      │ 通知/托盘/文件/剪贴板 · 模型/沙盒/撤权    │
      └───────────┬──────────────────┬───────────┘
                  │ 调系统/应用动作   │ 推流式界面
 ┌────────────────▼─────┐  ┌─────────▼────────────┐
 │ L3-A  ACI 行动总线   │  │ L3-B  A2UI 界面通道  │
 │ Rust协议/路由/撤销   │  │ Go流式网关/Schema    │
 └────────────────┬─────┘  └─────────┬────────────┘
                  └────────┬─────────┘
      ┌────────────────────▼─────────────────────┐
      │  L2  Wayland 合成器 (tandem-compositor)  │
      │ Smithay/cosmic-comp · JSON IPC/液态玻璃   │
      └────────────────────┬─────────────────────┘
      ┌────────────────────▼─────────────────────┐
      │  L1  系统服务层 (Debian 13 / systemd)    │
      │  D-Bus/SDDM/Plymouth/设备/只读诊断       │
      └──────────────────────────────────────────┘
```

## 仓库与目录映射

现阶段以 **`tandem-linux/tandem-os`** 与 **`tandem-linux/aci`** 同步维护，两仓之间通过 `scripts/aci-compat.json` 校验 `services/aci` 的精确 Git 树哈希保持一致；合成器基于独立工作树 `cosmic-comp`（软分叉为 `tandem-compositor`）联合构建和打包：

| 架构层 | 所属仓库 / 来源 | 目录路径 | 职责边界 |
| --- | --- | --- | --- |
| **L1 系统服务层** | `tandem-linux/tandem-os` | `platform/{boot,systemd,diagnostics}/`、`apps/shell/{session,packaging,crates/tandem-installd}/` | Debian 13 会话与 `.deb` 打包、Dual-SquashFS Live 安装守护进程、systemd 按需套接字、SDDM 主题与锁屏封装、Plymouth 开机主题、目标机只读诊断 |
| **L2 Wayland 合成器层** | `tandem-compositor`（`cosmic-comp` 软分叉） | 外部构建源 + `apps/shell/protocols/tandem-glass-v1.xml`、`apps/shell/shaders/` | Smithay 合成器、niri 风格 `TANDEM_COMP_SOCKET` JSON IPC / `EventStream`、`tandem_glass_v1` Snell 折射液态玻璃管线 |
| **L3-A ACI 行动总线** | `tandem-linux/aci`（主仓 `services/aci/` 同步） | `services/aci/`、`services/window-actions/`、`services/task-actions/`、`services/file-actions/` | 零 UI 依赖的 Rust 协议/UDS/SDK/管理器/MCP、系统与桌面原子动作、文件事务安全与逆序撤销 |
| **L3-B A2UI 界面通道** | `tandem-linux/tandem-os` | `services/wish-gateway/` | Go 流式网关、受限声明式组件帧校验与失败回滚 |
| **L4 核心服务与 Agent 运行时** | `tandem-linux/tandem-os` | `apps/shell/crates/tandem-core/`、`workers/wish-model/`、`experiments/aci/` | UI 无关的 Rust 桌面与内置应用核心服务（`#![forbid(unsafe_code)]`）、安装器分区/加密编排、可选本机 Qwen3 适配器、Bubblewrap 隔离与权限边界验证 |
| **L5 桌面体验层** | `tandem-linux/tandem-os` | `apps/shell/crates/{tandem-shell,tandem-installer}/`、`apps/shell/assets/` | 单进程多 `zwlr-layer-shell-v1` GPUI 桌面外壳、16 个内置原生应用与 Live 可视化系统安装器（统一遵循 [docs/DESIGN-GUIDELINES.md](docs/DESIGN-GUIDELINES.md)） |

## 关键架构原则

1. **Rust 主导、零 Sway 与零旧版 Qt 桌面依赖**：桌面外壳基于 GPUI，合成器基于 Smithay，核心系统集成与 ACI 行动总线全部采用 Rust，消除旧版 C++/Qt 桌面与 Sway 粘合层。
2. **明确的安全与信任边界**：
   - `tandem-core` 启用 `#![forbid(unsafe_code)]`，与图形层解耦。
   - ACI（`services/aci`）坚持零 UI 依赖、按次/按对象最小授权、写操作必须经本地桌面宿主显式确认且支持逆序撤销。
   - 文件事务（`services/file-actions`）使用 `renameat2(RENAME_NOREPLACE)`、目录锁、版本校验与 HMAC 日志防篡改。
3. **干净的发行包边界**：`apps/shell/packaging/build-tandem-next-deb.sh` 直接产出面向 Debian 13 amd64 的独立 `.deb` 与 `SHA256SUMS`，支持与已有会话并行验证或 `--replace-default` 替换默认会话。

## 后续演进边界

- **独立合成器仓库**：将 `tandem-compositor`（`cosmic-comp` 软分叉）固定为独立的 `tandem-linux/tandem-compositor` 仓库并锁定版本。
- **完整可引导系统镜像与首次开机引导**：在 `tandem-linux/tandem-distro`（当前 `vm/tandem-distro` 分支）中将 `tandem-installer` / `tandem-installd` 集成进 Debian 13 Dual-SquashFS Live ISO 管线，并补齐首次开机引导（OOBE）与 APT 源配方。
- **对外预览包分发**：通过独立发布仓库挂载 Releases 产物、校验值与验收说明。
