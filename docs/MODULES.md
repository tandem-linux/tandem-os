# tandem OS · 模块地图

主线为 Debian 13 amd64 上的原生 Rust Wayland 桌面环境与 ACI 运行平台（零 Sway、零旧版 Qt 桌面依赖）。下表按职责列出各核心模块及修改后的验证入口。

| 编号 | 模块与维护职责 | 实现入口 | 变更后重点检查 |
| --- | --- | --- | --- |
| 01 | 桌面外壳、液态玻璃与 16 个内置应用 UI（GPUI） | `apps/shell/crates/tandem-shell/src/`（含 `files_app.rs`、`settings_app.rs`、`apps/*.rs`、`glass_util.rs`）、`apps/shell/assets/` | 遵循 [DESIGN-GUIDELINES.md](DESIGN-GUIDELINES.md)；执行 `cd apps/shell && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings` 及 Wayland 截图复核 |
| 02 | 桌面与应用领域核心服务（`#![forbid(unsafe_code)]`） | `apps/shell/crates/tandem-core/src/`（`apps/*.rs`、`compositor.rs`、`notifications.rs`、`tray.rs`、`files.rs`、`clipboard.rs`、`installer.rs`、`settings.rs`、`theme.rs`、`catalog.rs`、`brightness.rs`、`media.rs`、`system_status.rs`、`connectivity.rs`） | `cd apps/shell && cargo test -p tandem-core` |
| 02b | Live 可视化系统安装器（GPUI 前端 + UDS 守护进程） | `apps/shell/crates/tandem-installer/`、`apps/shell/crates/tandem-installd/`、`apps/shell/session/tandem-install*` | `./build.sh --installer && cd apps/shell && cargo clippy -p tandem-installer -p tandem-installd --all-targets -- -D warnings` |
| 03 | 合成器协议与着色器 | `apps/shell/protocols/tandem-glass-v1.xml`、`apps/shell/shaders/`（配套 `tandem-compositor`） | 与 `cosmic-comp` 软分叉联合构建验证 |
| 04 | 会话入口、锁屏、SDDM 主题与 Debian 打包 | `apps/shell/session/`、`apps/shell/packaging/build-tandem-next-deb.sh` | `bash apps/shell/packaging/build-tandem-next-deb.sh apps/shell/dist` |
| 05 | Rust ACI 行动总线与 SDK | `services/aci/`（`aci-protocol`、`aci-uds`、`aci-sdk`、`aci-manager`、`aci-cli`、`aci-mcp`、`providers/`、`sdk/python/`） | `python3 -B scripts/check-release.py --embedded-only` 与 `cd services/aci && ./scripts/check.sh` |
| 06 | 窗口与任务 ACI 动作提供方 | `services/window-actions/`、`services/task-actions/` | `cargo test --locked` 与 `python3 -B services/task-actions/test.py` |
| 07 | 文件原子事务内核 | `services/file-actions/`（`rename_store.py`、`transaction.hpp`、`restart.hpp`） | `./services/file-actions/test.sh` 与 `python3 -IB services/file-actions/test_store.py` |
| 08 | A2UI 流式网关与可选本机清单模型 | `services/wish-gateway/`、`workers/wish-model/`、`platform/systemd/tandem-wish-gateway.*` | `go test ./...`、`tests/check-units.sh`、`node --test workers/wish-model/*.test.mjs` |
| 09 | Plymouth 开机主题 | `platform/boot/` | `python3 platform/boot/check.py` |
| 10 | 目标机只读诊断工具 | `platform/diagnostics/` | `python3 -IB platform/diagnostics/test.py` 与 `test-audit.py` |
| 11 | ACI 声明同步与沙盒探针 | `experiments/aci/app-functions.json`、`experiments/aci/sandbox_probe.py` | `python3 -B scripts/check-release.py --embedded-only` 与 `python3 experiments/aci/sandbox_probe.py` |

## 演进与解耦约定

- 桌面交互、面板、通知与内置应用统一留在 `apps/shell` 内由 `tandem-core` 与 `tandem-shell` 协作实现；只有需要独立权限边界、跨客户端复用或独立故障域时才拆分为独立服务。
- `services/aci/` 保持与独立仓库 `tandem-linux/aci` 的精确树哈希同步（由 `scripts/aci-compat.json` 校验），不得向 `services/aci/` 引入桌面 UI 依赖。
- 仓库协作、分支与发布规范见 [GITHUB.md](GITHUB.md)，兼容与打包校验见 [RELEASE-CHECKS.md](RELEASE-CHECKS.md)。
