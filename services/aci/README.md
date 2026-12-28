# tandem ACI · 独立 Rust 工程

tandem OS 的独立 Rust ACI 工作区。可以独立构建，无需桌面图形框架、模型权重或 API 密钥。此目录可放入 tandem-os/services/aci，也可以作为独立仓库使用。

第三方应用可用 [Python 标准库 SDK 与文本分组示例](sdk/python/README.md) 接入本机 Unix 套接字。指南包含 Python 和 Rust 双向调用、Qt 接入方法、权限及取消行为。

## 快速复验

Debian 13 amd64 验证环境使用 Python 3.13、Rust 1.96+、Cargo、C 链接器和 dbus-daemon。Rust 代码使用 edition 2024。初次从源码构建会从 crates.io 下载 Cargo.lock 锁定的依赖。

~~~bash
# 源码包需要执行以下两行。预编译的验证包可跳过
./build.sh
cargo test --workspace --release --locked

# 从本目录执行。仅操作临时用户目录、私有 D-Bus 及本机 Unix 套接字
./scripts/check.sh
~~~

要复验文管，请准备已构建的 tandem 桌面或解压 4.0 便携包。参数是其中包含 run.sh 的目录。以下命令单独执行可选测试，无需登录桌面或外部显示器。

~~~bash
python3 -B scripts/check_qt.py /path/to/tandem-os-4.0-linux-x86_64
~~~

MCP 查询依次得到不可用、0、1、2、不可用，对应文管尚未打开、打开、选择一个、选择两个、最小化。此示例使用隔离的测试会话与样本文件。不要将真实用户桌面的测试接口对外开放。

## 目录

| 路径 | 职责 |
| --- | --- |
| crates/aci-protocol | 应用声明、动作、类型、版本、输入输出和错误契约 |
| crates/aci-uds | 本机 Unix 套接字、JSON-RPC 分帧、全双工通信 |
| crates/aci-sdk | 调用方和提供方 Rust 接口 |
| crates/aci-manager | 注册、授权、路由、超时、取消、日志 |
| crates/aci-cli | 本地管理和诊断工具 |
| crates/aci-mcp | MCP stdio 服务，提供三个发现工具和一个调用工具 |
| sdk/python | Python 3.11+ 客户端、常驻提供方、分组示例和跨语言集成测试 |
| providers/system-* | 6 个系统提供方，默认不注册 |
| examples/cli-* | 常驻处理和按需调用示例 |
| providers/tandem-catalog | 查询四项桌面原型声明，单独复验见[说明](providers/tandem-catalog/README.md) |
| examples/tandem-selection-demo | 测试用常驻只读提供方，配合 scripts/check_qt.py 读取样本文管选择数量 |

## 接入与维护

- [架构、权限与接入边界](ARCHITECTURE.md) · [ACI 协议](docs/design-docs/aci.md) · [验收结果](ACCEPTANCE.md)
- 6 个核心包、6 个系统提供方、两个命令行示例、策略模板和两份隔离测试均保持在独立 Cargo 工作区内自洽构建。
- 预编译测试包只附加 Linux x86_64 的核心程序和验证所需的示例、文本及文件提供方。其他系统提供方可自行构建。所有安装和注册由用户决定，脚本不会安装到已登录会话或写入实际用户策略。
- 配置模板见 config/aci.toml。默认拒绝未列入策略的提供方，未授权客户端仅可发现目录。单独启动 target/release/aci-manager --uds-only 时，调用方设置 ACI_TRANSPORT=uds。默认模式兼容 D-Bus。MCP 服务复用相同的管理器和策略，不监听 TCP。
- 如同时维护独立 ACI 仓库，升级协议、策略、错误契约或锁文件后请运行下列检查；校验桌面同步清单时传入主仓目录。

~~~bash
python3 scripts/verify_source.py --tandem /path/to/tandem-os
cargo fmt --all --check
cargo check --workspace --all-targets --release --locked
cargo clippy --workspace --all-targets --release --locked -- -D warnings
~~~

## 许可

ACI 自有代码、SDK、示例和文档采用 [MIT + NO CLAUDE License 1.0](LICENSE)（`LicenseRef-MITNC-1.0`）。这是源码可用许可。第 2 条排除 Anthropic 及其定义的相关方。第 2(c) 条保留独立用户为自身目的选择工具的权利。

分发副本或实质性部分时，请随附完整许可并保留版权声明。第三方代码和依赖仍适用各自的许可。
