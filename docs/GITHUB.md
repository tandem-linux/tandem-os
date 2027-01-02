# tandem OS · GitHub 入库和日常维护

[tandem OS](https://github.com/tandem-linux/tandem-os) 的 `main` 分支包含原生 Rust 桌面外壳、ACI 行动服务、A2UI 网关与平台支撑工具。[独立 ACI](https://github.com/tandem-linux/aci) 的 `main` 与主仓 `services/aci` 按 Git 树哈希校验。

## 仓库地图

~~~text
tandem-os/
├── AGENTS.md             工程边界与 UI/HIG 设计规范强制护栏
├── apps/shell/           原生 Rust Wayland 桌面（tandem-shell、tandem-core、tandem-installer/installd、会话与 Debian 打包）
├── services/
│   ├── aci/              Rust ACI 协议、调度器、MCP 与 Python SDK
│   ├── window-actions/   Rust 窗口动作提供方
│   ├── task-actions/     Rust 任务动作调度器
│   ├── file-actions/     原子文件改名/移动事务层与测试
│   └── wish-gateway/     Go A2UI 流式网关
├── workers/wish-model/   可选本机 Qwen3 清单适配器
├── platform/
│   ├── boot/             Plymouth 开机主题
│   ├── systemd/          用户级按需套接字与服务单元
│   └── diagnostics/      目标机只读诊断脚本
├── experiments/aci/      App Functions 声明清单与 Bubblewrap 探针
├── tests/                systemd 单元验证脚本
├── scripts/              统一离线检查与 ACI 兼容校验
├── docs/                 架构文档、UI/HIG 设计规范（DESIGN-GUIDELINES.md）、模块地图与路线图
├── .github/workflows/    GitHub Actions 工作流
├── build.sh              根构建入口
└── run.sh                根启动入口
~~~

模块职责见 [MODULES.md](MODULES.md)，桌面与原生应用 UI 规范见 [DESIGN-GUIDELINES.md](DESIGN-GUIDELINES.md)，分层架构见 [../ARCHITECTURE.md](../ARCHITECTURE.md)。

## 本地检查

从仓库根目录执行：

~~~bash
./build.sh
./scripts/check.sh
git status --short
~~~

构建 Debian 13 安装包（零 Sway、零旧版 Qt 桌面依赖）：

~~~bash
./build.sh --deb apps/shell/dist
~~~

## 日常变更与发布

- **按任务开分支**：一次提交聚焦一个明确的行为变更。涉及跨进程协议或 `tandem_glass_v1` / ACI 契约时，协议定义、实现与测试一起提交。
- **保持工作树干净**：不要将 `target/`、`dist/`、`*.deb`、`*.tar.gz`、模型权重（`*.gguf` / `*.onnx` / `*.safetensors`）、私有凭据或本地测试录屏提交进仓库。
- **同步 ACI 树摘要**：变更 `services/aci/` 后需同步独立 `tandem-linux/aci` 仓库并更新 `scripts/aci-compat.json`，通过 `python3 -B scripts/check-release.py --embedded-only` 校验。
- **发行物通过 Releases 分发**：发布时提供 `.deb` 安装包、`SHA256SUMS`、系统依赖清单及升级/回退说明，并随附完整许可声明。
- **许可与第三方权利**：主仓自有代码采用 [MITNC-1.0](../LICENSE)（`LicenseRef-MITNC-1.0`），`apps/shell` 见 `apps/shell/Cargo.toml`，`services/aci` 见 [services/aci/LICENSE](../services/aci/LICENSE)；壁纸、图标、字体与第三方依赖需独立核对授权。
