# GPU 候选版与中文输入

## 在 Windows 中试用

本机已为候选版准备了单独的 H 盘目录和 WSL2 构建环境。打开 PowerShell 7，进入 `tandem-distro` 目录执行 `.\gpu.ps1 open`。默认在没有运行中 GPU 会话时新建写入层。若上次已正常关机，希望继续使用其中的文件，请改用 `.\gpu.ps1 resume`，然后运行 `.\gpu.ps1 view`。

| 命令 | 用途 |
| --- | --- |
| `.\gpu.ps1 open` | 启动新候选会话或连接已运行的 GPU 会话，等待登录后打开 Windows 查看器 |
| `.\gpu.ps1 view` | 仅连接已运行的 GPU 虚拟机，每次只连接一个查看器 |
| `.\gpu.ps1 start` | 新建独立写入层并无窗口启动 |
| `.\gpu.ps1 resume` | 使用上次 GPU 会话的写入层无窗口启动 |
| `.\gpu.ps1 info` | 检查 QEMU 和 KVM 状态 |
| `.\gpu.ps1 check` | 等待登录，检查 Sway、Qt 窗口、显示端口权限以及 VirGL 上下文 |
| `.\gpu.ps1 renderer` | 在客体 Wayland 会话中运行 Qt 5 GL 探针 |
| `.\gpu.ps1 logs \| Select-String GL_RENDERER` | 在启动后查看桌面自身的图形渲染器日志 |
| `.\gpu.ps1 capture` | 在当前写入层目录保存 Wayland 截图 |
| `.\gpu.ps1 stop` | 请求 GPU 虚拟机正常关机。关闭查看器不会自动关机 |

打开桌面搜索按 **Ctrl+K**。将 Windows 输入法切到英文，在搜索框内按 **Ctrl+空格** 切换客体的英文和拼音。输入 `wenjian`，按空格可选中「文件」。中文候选来自 Debian 的 Fcitx5 本机词库。窗口内的组合键可能被宿主输入法拦截，调试时可用 `.\gpu.ps1 key ctrl spc` 将组合键直接送到虚拟机。

这套启动配置在本机使用 WSL2、KVM、QEMU 的 SDL offscreen、VirGL 和 Mesa D3D12。默认优先使用 NVIDIA 适配器。查看器依赖 Windows Python、Tk 和 Pillow。WSL 需要支持 SDL 及 VirGL 的 `qemu-system-gui`、Mesa D3D12 驱动以及可用的 `/dev/dxg` 和 `/dev/kvm`。可在 WSL 中指定 `MESA_D3D12_DEFAULT_ADAPTER_NAME` 选择其他适配器，需在本机重新验证。若看到 `llvmpipe`，该上下文运行在 CPU 上。若宿主不支持此 GPU 路径，仍可使用原有 [CPU 启动入口](README.md)。

## 原版与候选版相互独立

| 入口 | WSL 构建根目录 | H 盘成品 | WSL 用户状态目录，位于 `~/.local/state` |
| --- | --- | --- | --- |
| `vm.ps1` | `/var/tmp/tandem-distro` | `tandem-linux\vm` | `tandem-vm` |
| `dev.sh` 无窗口 CPU 测试 | `/var/tmp/tandem-distro-dev` | `tandem-linux\vm-dev` | `tandem-vm-dev` |
| `gpu.ps1`、`gpu.sh` | `/var/tmp/tandem-distro-dev` | `tandem-linux\vm-dev` | `tandem-vm-gpu` |

构建候选版只更新独立目录中的 `current`。CPU 和 GPU 可以从同一个候选基础盘创建各自的写入层，互不共用套接字、进程号或上次会话指针。内核、内存和硬盘带宽依然是宿主共享资源。自动测试会占用相应的会话指针，适合在单独的开发会话中运行。候选版每次构建单独生成测试账户的解锁文件，仅保存在 WSL 的 `/var/tmp/tandem-distro-dev/<镜像目录名>.unlock`。

只有 `gpu.sh` 会提供 `org.tandem.display.0` 设备。udev 只给 `tandem` 用户授予该设备的读写权限。会话启动时检测到此设备才使用 GLES2 并输出 Qt 图形日志，普通 CPU 模式继续使用 Pixman 和软件 GL。查看器通过开发用户私有目录下的 Unix 套接字接收画面。该通道没有 TCP 监听端口，虚拟机不挂载宿主个人目录。

## 重建候选盘

在 Ubuntu WSL 的 `tandem-distro` 目录以 root 身份执行。首次构建可从已有的 Debian 13 编译环境复制，约需 2 GiB，另为打包预留数 GiB 的 Linux 空间。若没有已有编译环境，用 `bash dev.sh bootstrap` 代替前两条命令。WSL 的默认桌面用户 UID 为 1000，其他账户请设置 `TANDEM_DEV_UID`。QEMU 始终以普通用户运行。

```bash
bash dev.sh prepare
bash dev.sh extras
bash dev.sh native
TANDEM_EXTRAS=/home/administrator/tandem-build/agent-multi \
TANDEM_AI_DIR=/home/administrator/tandem-qwen-test/debian13 \
    bash dev.sh image
```

- `prepare` 仅复制 Debian 根文件系统，遇到已有开发根目录会停止。已有环境无需再次运行。更新开发依赖可执行 `bash dev.sh extras`。若 Debian 软件索引过期，请先用 `bash dev.sh bootstrap` 更新。
- `native` 从相邻的 `tandem-os` 复制源码并编译桌面。附加组件与离线模型分别按 [组件构建说明](BUILD-AGENT.md) 和 [模型说明](model/README.md) 准备。省略两项路径可制作只含原生桌面的测试盘。
- 开发入口默认启用 `TANDEM_PINYIN=1`、`TANDEM_GL_TOOLS=1` 和 `TANDEM_INPUT_CHECKS=1`。分别用于拼音配置、图形辅助程序和测试剪贴板工具。原版构建入口默认关闭。按需在准备与打包前设置开关。关掉选项不会卸载之前已经装入开发环境的软件包。
- `image` 将图形代码复制到 Debian 编译环境，再由 `graphics/build.sh` 生成 `/usr/local/bin/tandem-display`。系统级图形工具、输入法和模型随磁盘交付，单独升级桌面应用包不会安装这些系统组件。

## 回归验证

在独立的空闲 CPU 开发会话运行 `bash dev.sh pinyin-test`，或在空闲的 GPU 候选会话运行 `.\gpu.ps1 pinyin-test`。测试从全新写入层启动，通过虚拟键盘输入拼音，截图记录候选词和上屏结果，在隔离的来宾剪贴板中精确比对「文件」，随后关机。测试期间不传输宿主剪贴板。含任务组件和示例图片时，可用 `bash dev.sh task-test` 复验保存与撤销。

在 WSL 里执行 `TANDEM_TEST_INPUT=1 bash gpu.sh task-test` 可从一份全新的 GPU 写入层连续验证任务、冷启动、撤销和拼音。包含 SDK 或本地模型时，脚本还会执行其自检。

检查 GPU 传输时，请先确保当前 GPU 会话只用于测试、没有查看器连接。运行 `.\gpu.ps1 start`，等待 `.\gpu.ps1 check` 成功后，执行 `python.exe graphics/check-display.py`。脚本通过虚拟键盘打开和关闭任务中心，检查收到的 JPEG 区块能否组成 1440 × 900 的完整画面，在工作区 `.lab` 下保存一张测试截图。完成后执行 `.\gpu.ps1 stop`。详见 [验收记录](ACCEPTANCE.md)。
