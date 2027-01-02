# tandem OS · 构建、打包与 ACI 兼容检查

本页说明 `tandem-os` 主仓与独立 `aci` 仓库之间的兼容性验证，以及 Debian 13 原生 Rust 桌面安装包的构建校验。

## 1. Rust ACI 跨仓兼容检查

主仓 `services/aci` 与独立仓库 `tandem-linux/aci` 之间的锁定树摘要记录在 [aci-compat.json](../scripts/aci-compat.json)。需要 Linux、Python 3.11+、Git 与支持 edition 2024 的 Rust 稳定工具链（含 `rustfmt`）。

~~~sh
python3 -B scripts/check-release.py --embedded-only
python3 -B scripts/check-release.py --aci ../aci
python3 -B scripts/check-release.py --aci ../aci --runtime-target ../aci/target
~~~

- `--embedded-only`：检查主仓 `services/aci` 的 Git 树摘要、工作树状态、6 个核心 Rust 包的依赖边界以及 `experiments/aci/app-functions.json` 清单同步。
- `--aci`：额外比对独立 ACI 仓库与主仓 `services/aci` 的 Git 树对象，并检查 Rust 格式与脚本语法。
- `--runtime-target`：使用可信 Cargo 构建目录中的 `release/` 二进制运行私有 D-Bus、UDS、MCP 与 Python SDK 联调测试（需要 `dbus-daemon`、`dbus-bin`）。

## 2. 原生 Rust 桌面（`apps/shell`）构建与 Debian 13 打包校验

在 Debian 13 amd64 环境中构建并校验 `tandem-shell`、`tandem-compositor` 与独立 `.deb`：

~~~sh
# Rust 单元测试、Clippy 静态检查与 Release 构建
(cd apps/shell && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings)

# 构建 Debian 13 安装包并自动校验 SHA256SUMS
bash apps/shell/packaging/build-tandem-next-deb.sh apps/shell/dist

# 如需生成替换默认会话的纯 G5 包（tandem.desktop）
bash apps/shell/packaging/build-tandem-next-deb.sh apps/shell/dist-pure --replace-default
~~~

构建脚本会自动导出 `*.deb.info` 与 `SHA256SUMS` 并执行 `sha256sum -c --strict`。

## 3. 持续集成

- [ACI compatibility 工作流](../.github/workflows/aci-compat.yml)：自动校验内置 `services/aci` 树摘要与依赖边界；手动触发 `workflow_dispatch` 时可联动校验独立 `TANDEM_ACI_REPOSITORY`。
- [Rust ACI integration 工作流](../.github/workflows/aci.yml)：构建并验证 `services/aci`、`services/window-actions`、`services/task-actions`、`services/file-actions` 与 `workers/wish-model`。
- [Services and platform checks 工作流](../.github/workflows/check.yml)：验证 Go 网关、systemd 单元、Plymouth 开机主题、目标机只读诊断与 Rust 服务单测。

更多日常维护说明见 [GITHUB.md](GITHUB.md)。
