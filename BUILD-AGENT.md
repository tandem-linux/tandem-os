# 从源码重建任务中心和离线组件

本目录与 `tandem-os`、`aci` 放在同一级。桌面构建使用 `tandem-os/services/aci` 内置的工作区。要核对独立仓库，在 `tandem-os` 下执行 `python3 -B scripts/check-release.py --aci ../aci`。

## 构建和测试附加组件

在 amd64 Linux 下使用普通账户、Rust 稳定版、Go、Python 3.11+ 和常规编译工具。从本目录运行以下命令，每次使用新输出目录。VM 基础桌面仍由 Debian 13 环境单独编译。

~~~bash
out="$HOME/tandem-build/agent-$(date +%Y%m%d-%H%M%S)"
bash stage-agent.sh "$out"
~~~

[stage-agent.sh](stage-agent.sh) 使用 Cargo.lock 构建窗口和任务提供方、ACI 管理器、CLI、MCP 和 Rust 示例，另行编译 Go 网关并复制 Python SDK。脚本会跑任务调度和跨语言测试，全部通过后才生成输出目录。已准备好匹配 Cargo.lock 的离线缓存时也可设置 `CARGO_NET_OFFLINE=true`。当前 WSL 环境保留了一份本地依赖快照，可在执行脚本前运行下列命令使用。

~~~bash
export CARGO_HOME="$HOME/tandem-build/offline/cargo"
export CARGO_NET_OFFLINE=true
~~~

## 独立登录版

登录镜像使用[单独的构建目录和命令](DEVELOPMENT.md#构建与复验)。新机器先用 `dev.sh bootstrap` 准备 Debian 开发环境，再编译登录版桌面和定制锁屏。无需模型时，显式传入 `TANDEM_LOGIN_NO_MODELS=1`，并省略三个模型路径。下方 `build.sh` 仅描述普通自动登录镜像。

## 放进镜像

按 [README](README.md) 先准备好 Debian 构建环境。以下命令使用专用 Linux 构建目录，需在同一终端执行，使变量 `out` 保留上一步的值。此处的模型目录是本次 WSL 环境中准备好的离线副本，其他机器请使用各自的解包位置。省略 `TANDEM_AI_DIR` 仍可用任务中心。

~~~bash
sudo bash build.sh native
sudo env TANDEM_EXTRAS="$out" \
    TANDEM_AI_DIR="$HOME/tandem-qwen-test/debian13" \
    TANDEM_VM_DIR=/mnt/h/tandem-linux/vm bash build.sh image
~~~

带模型的版本还会检查权重和依赖的校验值，在独立目录安装推理环境。图片检索和手记整理使用本机索引与规则。Qwen3 单独用于助手意图分类和许愿画室。

## 在客户机试用 SDK

启动虚拟机后按 **Super+Enter** 打开终端，运行以下命令。

~~~bash
python3 -B /opt/tandem/sdk/python/check.py /opt/tandem
python3 -B /opt/tandem/sdk/python/check_workflow.py /opt/tandem
python3 -IB /opt/tandem/sdk/python/check_inbox.py /opt/tandem
python3 -IB /opt/tandem/sdk/python/test_markdown_tasks.py
~~~

第一项在临时配置下启动独立管理器，以 Python 客户端调用 Rust 文本处理服务，再从 Rust CLI 调用 Python 分组提供方。第二项使用同一组示例组件，检查多步授权、结果验证、断线后核对状态和逆序撤销。示例数据不包含桌面文件。测试不会向外部应用开放手记或清单的写入权限。

第三项用临时目录验证本机待办的首次建库、重复提交、用户接管和归档。实际使用中的本机待办另存于用户数据目录，使用未加密的 SQLite 数据库。撤销会保留归档记录。第四项在临时目录核对 Markdown 文件的创建、手动编辑保护、并发调用和中断恢复。桌面使用 `$HOME/Documents/Tandem` 保存文件与隐藏的 `.state` 回执目录。

Windows 上也可从本目录运行 `./vm.ps1 task-test`，在全新写入层测试桌面工作流。该命令会切换 `resume` 指向的最近一次会话。
