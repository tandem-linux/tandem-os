# tandem OS · 本地 Debian 13 虚拟机

[离线试装桌面包与回退](UPDATES.md) · [升级验收记录](ACCEPTANCE.md)

**从副本另存跟进清单**　运行 `.\login.ps1 gpu build debian13-20261228-014931-iCRXuN`。登录后打开[出行备忘与副本核对](DEVELOPMENT.md#出行备忘与副本核对)，勾选副本里需要继续处理的差异，再核对和另存。新清单可以单独撤销。此版也包含文件定位和暂停功能。

**在文件中显示**　登录版 `.\login.ps1 gpu build debian13-20261228-013747-3NCm8e` 同时支持[文件定位](DEVELOPMENT.md#在文件中显示)和暂停。保存或归档 Markdown 清单后点「在文件中显示」，文件窗口会短暂标出目标文件。

**先锁屏再暂停**　运行 `.\login.ps1 gpu build debian13-20261228-012215-bBPHmj` 打开[带暂停功能的独立构建](DEVELOPMENT.md#暂停与恢复)。登录后按 **Ctrl+Alt+W**，点「暂停虚拟机」并确认。按 **F2** 或点「恢复」后输入登录密码。暂停仍占用内存，需要退出时请保存工作并正常关机。

**GPU 开机登录版**　在此目录的 PowerShell 7 运行 `.\login.ps1 gpu`，打开[独立的 SDDM 登录窗口](DEVELOPMENT.md#独立登录版)。账号 `tandem`，按 **F1** 查看当前镜像的初始密码，直接输入后按回车。**Ctrl+Alt+L** 锁屏，**Ctrl+Q** 注销回到登录页。关闭窗口后用 `.\login.ps1 gpu view` 重新连接，关机用 `.\login.ps1 gpu stop`。使用 `.\login.ps1 gpu check` 核实显卡。去掉 `gpu` 则操作原有软件渲染登录版，两版使用独立磁盘。

**保留旧版，试用新镜像**　在构建机上运行 `.\login.ps1 gpu build debian13-20261228-010116-KkrEFL`。这个窗口拥有[独立的磁盘与会话](DEVELOPMENT.md#指定登录镜像版本)，再次运行会恢复该版本。

**回到指定任务**　保存手记或清单后，点「稍后提醒」并修改时间，或在助手输入「2分钟后提醒我继续上次任务」。核对标题和时间后确认。点通知或日历中的「继续」即可回到原回执。[同名清单复测](DEVELOPMENT.md#从提醒继续原任务)

**让助手设提醒**　按 **Ctrl+Shift+K** 输入「明天早上九点提醒我交报销单」。核对日期、时间、正文后确认，点「查看日历」即可看到它。按 **Esc** 放弃。重新登录后可输入「查看上次提醒」或「撤销上次提醒」。[复测方法和限制](DEVELOPMENT.md#用助手设置和撤销提醒)

**声音、通知与日历**　[新登录版](DEVELOPMENT.md#声音通知与日历)可以从控制中心音量旁的箭头切换默认输出，直接点击通知里的应用按钮。点右上角时间打开日历，在「提醒事项」旁点「设置时间」即可添加定时提醒。

**试用出行备忘**　运行 `.\login.ps1 gpu build debian13-20261228-001710-eL7EGW` 打开带[示例清单应用](DEVELOPMENT.md#出行备忘与副本核对)的登录版。在「文件 → 图片」建立带图片文字的索引，按 **Ctrl+Shift+K** 输入「把差旅报销截图交给出行备忘」。核对两张凭证并保存清单，点「核对应用」确认创建独立副本。之后点「核对副本」可以并排查看两边的内容。

**移动盘与共享目录**　打开「文件」，从侧栏挂载[移动设备](DEVELOPMENT.md#移动设备)。按 **Ctrl+L** 可输入 [SMB 或 SFTP 地址](DEVELOPMENT.md#网络共享)。登录版默认不连接外部网络，验收使用客体内部的测试服务。

**按画面找照片**　在[带图文模型的新镜像](DEVELOPMENT.md#后台索引与中文语义检索)里为自己的照片目录建立索引，按 **Ctrl+K** 输入「一只猫的脸部特写」。不必开启图片文字识别。想整理手记时，按 **Ctrl+Shift+J** 输入「找出猫的照片，整理成手记」。画面推测的候选需手动勾选。基盘仅有三张示例截图，实拍测试集单独存放。已经启动的虚拟机仍使用原基盘。

**离线搜索**　在[带中文模型的预览镜像](DEVELOPMENT.md#后台索引与中文语义检索)中，打开「文件 → 图片」，在「搜索与索引」中选用当前目录，开启「图片文字」并确认。完成后按 **Ctrl+K** 搜「几时开会商量技术开发安排」，可找到样例 `会议通知.png`。清除索引会停止监听并移除缓存，原图保留。

**音量与设备状态**　在[新版集成预览](DEVELOPMENT.md#系统服务)的控制中心拖动音量或点扬声器静音。「设置」显示实际输出设备和供电状态。支持 WSLg 播放，默认没有网卡。需要查看有线状态时，可以单独启动隔离网络。已打开的会话会继续使用原来的基盘。

**锁屏与解锁**　在新版[集成预览版](DEVELOPMENT.md#锁屏与系统时间)按 **Ctrl+Alt+L**。点一下虚拟机窗口，输入密码，按回车解锁。账号是 `tandem`。在本目录的 Windows PowerShell 7 中运行 `.\gpu.ps1 preview password` 可打开本机初始密码窗口。每个镜像的初始密码不同，已改过密码时请使用新密码。

**保留已打开的旧版**　运行 `.\gpu.ps1 demo open` 可用独立写入层打开「新版体验」。在该窗口按 **F1** 查看对应的初始密码。用完可运行 `.\gpu.ps1 demo stop` 关机。

**保存可编辑清单**　在[集成预览版](DEVELOPMENT.md#先看方案)按 **Ctrl+Shift+K** 输入「把差旅报销截图保存为 Markdown 清单」。核对方案、授权范围和图片，保存清单后点「核对 Markdown」。检查完整路径和未完成项后点「确认保存」。文件在文稿目录的 `Tandem` 文件夹中。也可从已有清单进入「本机待办 → 切换应用」。

**检查卡顿**　在 PowerShell 7 进入本目录，执行 `.\gpu.ps1 load` 查看各台虚拟机的 CPU、内存、显示设备、WSL 换页和可用的 NVIDIA 整卡统计。要核对集成预览版实际使用的渲染器，可执行 `.\gpu.ps1 preview renderer`。详见[诊断与启动](DEVELOPMENT.md)。

**先看方案**　[本机助手新入口](DEVELOPMENT.md#先看方案)支持在「文件」里选图后按 **Ctrl+Shift+K** 说「帮我整理一下」，根据实际可用的功能选择结果。也可以直接说「把差旅报销截图加入本机待办」，先复核检索和清单生成步骤，最后单独确认创建待办。

**输入时的局部刷新**　[新版 GPU 镜像](DEVELOPMENT.md#试用局部刷新)先比对像素再传送变化区域，Windows 查看器缩放时复用未变化的部分。现有会话可单独重开查看器使用缩放优化。客体端的优化需要新基盘。

**从一句话到本机待办**　[新版集成预览](DEVELOPMENT.md#从报销图片到本机待办)可在 **Ctrl+Shift+K** 的助手中选择「本机待办」。首次设置图片索引后，复核报销截图并保存手记、清单，再核对未完成项。点击「确认创建」才写入独立应用。取消后可以说「继续上次任务」找回已保存的结果。

**集成预览版**　进入本目录执行 `.\gpu.ps1 preview open`。打开「文件」中的「图片」，点选两张凭证。按 **Ctrl+Shift+K** 输入 `把选中的文件移到文稿`，分析后核对目的地再确认。使用 `撤销上次移动` 可核对反向路径。该版保留批量改名、任务中心和独立待办。可先运行 `.\gpu.ps1 sessions` 检查已有会话和内存占用。详见[集成预览版](DEVELOPMENT.md#集成预览版)。

**试用文件助手**　进入本目录执行 `.\gpu.ps1 rename open`。打开「文件」里的图片目录，点选两张凭证，按 **Ctrl+Shift+K**，选择「所选文件加前缀」并点「分析」。核对两对名称并确认。可用「撤销上次批量改名」复核和恢复。这个版本保留任务中心与本机待办功能，拥有独立写入层。见[启动与冷启动复验方法](DEVELOPMENT.md#文件助手版)。

[GPU 候选版与拼音输入](DEVELOPMENT.md) · [重建 Rust、Python SDK 和 Go 附加组件](BUILD-AGENT.md) · [准备本地模型](model/README.md) · [虚拟机验收记录](ACCEPTANCE.md)

**试用本机助手与独立待办**　运行 `.\gpu.ps1 inbox open`，按 **Ctrl+Shift+K** 打开本机助手。点「手记和清单」再点「分析」。首次使用请先将「搜索与索引」设为图片文件夹并开启图片文字。检查搜索结果、预览并确认保存，点「打开清单」后可单独核对「本机待办」。这套命令使用独立的 H 盘镜像和写入层，旧开发会话可继续使用。

这份开发镜像在 QEMU 中从虚拟硬盘启动 Debian 13 amd64 内核。systemd 通过 PAM 创建普通用户 `tandem` 的 Wayland 会话，再调用项目自带的 `session/start.sh` 进入 Sway 和 Qt 桌面。默认使用 4 个虚拟 CPU、4 GiB 内存和软件渲染。无窗口模式固定为 1440 × 900，GTK 窗口可以随宿主尺寸自动调整。虚拟机没有网卡，也不挂载宿主的文档目录。

## 在 Windows 中使用

本机已在 Ubuntu WSL2 中准备好 QEMU 和构建目录。在此文件所在目录打开 PowerShell 7，运行以下命令之一。

| 命令 | 作用 |
| --- | --- |
| `.\vm.ps1 gui` | 用 WSLg 打开图形窗口。默认新建写入层，启用离线试装后恢复所选会话 |
| `.\vm.ps1 view` | 用 Windows Python 窗口连接已运行的虚拟机，关闭窗口后虚拟机继续运行 |
| `.\vm.ps1 stop` | 请求 Debian 正常关机，保留本次写入层 |
| `.\vm.ps1 resume` | 重新打开上次启动的虚拟机，继续使用其中的文件 |
| `.\vm.ps1 start` | 无窗口启动一次全新的测试会话 |
| `.\vm.ps1 resume-headless` | 无窗口恢复上次会话 |
| `.\vm.ps1 check` | 等待登录完成，检查 logind、Sway、Qt 进程与可见窗口 |
| `.\vm.ps1 capture` | 保存虚拟屏幕的 PNG，打印 Linux 文件路径 |
| `.\vm.ps1 info` | 查看运行状态和 KVM 是否启用 |
| `.\vm.ps1 logs` | 查看桌面服务及普通用户会话的日志 |
| `.\vm.ps1 exec uname -r` | 在虚拟机内以 `tandem` 用户运行命令 |
| `.\vm.ps1 key ctrl shift j` | 发送组合键，打开任务中心 |
| `.\vm.ps1 click 720 450` | 在默认分辨率下单击指定像素 |
| `.\vm.ps1 smoke` | 自动启动、等待桌面、截图并正常关机 |
| `.\vm.ps1 task-test` | 从干净写入层热键启动任务中心，保存手记、重启再撤销，记录截图与源文件校验值。要求包含任务组件和样本 |
| `.\vm.ps1 stage-upgrade /mnt/h/.../tandem-desktop-vm.deb SHA256` | 在关机后复制会话并试装新版，通过桌面检查和冷启动后才切换 |
| `.\vm.ps1 history` | 查看当前会话和已验收的升级记录 |
| `.\vm.ps1 rollback` | 在关机后切换到最近一次相关升级的另一侧。两边写入相互独立 |
| `.\vm.ps1 verify-desktop` | 核验已启动虚拟机的桌面包状态与文件，输出版本号 |
| `.\vm.ps1 upgrade /mnt/h/.../tandem-desktop-vm.deb` | 早期测试脚本在临时虚拟机内原地安装，直接重启桌面，无法通过该命令回退 |

启动器读取 WSL 默认用户，解析镜像目录后立即切到普通用户，只为这个进程添加 KVM 设备组，不修改账户或设备权限。如果 PowerShell 限制执行脚本，本机 Ubuntu 默认用户的 UID 为 1000，可在此目录直接运行 `wsl.exe -d Ubuntu -u root -- bash launch.sh 1000 gui`。用 `stop` 正常关机。请先关机再切换模式。每次使用 `start`、`smoke` 或 `task-test` 都会创建独立写入层，并让 `resume` 指向最新会话。

默认启用项目的 5 分钟锁屏。每份镜像的测试账户使用单独生成的密码，初始密码文件保存在各自的 WSL 构建目录，供本机管理员需要时查看。常规开发镜像重启会自动登录，独立登录版则需要密码。所有开发镜像都保留宿主测试通道，适合存放演示数据。不要用它们存放私人资料。

## Windows 窗口

如果 WSLg 未弹窗，在本目录执行 `.\vm.ps1 view` 即可接入当前会话。这个本地查看器使用 Windows Python、Tk 和 Pillow，通过 WSL 标准输入输出与 QEMU 的本机套接字传递画面和键鼠事件，不监听网络端口。它适合检查桌面和操作菜单，画面有刷新延迟，不支持宿主输入法或剪贴板同步。关闭查看器会保留虚拟机运行，按需用 `.\vm.ps1 stop` 正常关机。

如果已经关机，用下面的命令继续上次会话。想要一份全新环境时，将第一行换成 `.\vm.ps1 start`。

~~~powershell
.\vm.ps1 resume-headless
.\vm.ps1 view
~~~

## 试用任务中心

含 `tandem-tasks` 和 `aci-manager` 的构建支持这个流程。按 **Ctrl+Shift+J**，通过任务中心的索引设置选择 `/home/tandem/Pictures`。该目录里有用项目 Qt 测试工具生成的三张示例图，其中两张含「差旅报销」。索引授权由桌面用户操作，构建脚本不会预先授权目录。

再次打开任务中心，点击「整理差旅报销手记」，确认查找范围，复核原图、预览草稿并确认保存。可以从手记定位原图，或从任务中心撤销创建。开启图片文字识别后，Tesseract 可以提取中英文。按 **Super+Enter** 可在虚拟机中打开终端。

## 镜像和证据

- 在这台电脑上，成品保存在 `H:\tandem-linux\vm\debian13-时间戳-随机后缀\`。每次构建创建新目录。WSL 的 `/var/tmp/tandem-distro/current` 指向最近一次校验成功的构建。
- `tandem.qcow2` 是独立的 BIOS 启动盘，逻辑容量 8 GiB。相邻的 `SHA256SUMS`、`packages.tsv`、`payload.sha256` 记录镜像校验值、Debian 包版本和应用文件校验值。可在 Linux 中进入镜像目录执行 `sha256sum -c SHA256SUMS`。
- 每个 `run-*` 目录存放写入层 `session.qcow2`、串口日志和截图。写入层依赖原始镜像的绝对路径，保留会话时请一起保留原始镜像。Windows 启动器的当前会话目录记录在 WSL 用户的 `~/.local/state/tandem-vm/path`。直接以 root 使用 Linux 脚本时，测试状态单独存放于 `/var/tmp/tandem-distro/run`。
- 测试通道为宿主运行用户私有目录下的 QMP 与 QEMU Guest Agent Unix 套接字。客户机代理本身有管理权限。不要在日志可能记录命令的测试通道中传入密码、令牌或其他敏感信息。
- `tandem-desktop-vm.deb` 只用于本地测试虚拟机中的应用升级。该包不会更新内核、引导器或外部模型。优先使用[独立写入层试装](UPDATES.md)，从可信构建记录取得 SHA-256。镜像、运行记录与模型不写入源码目录。

## 在 Ubuntu 或 Debian 重新构建

使用带有 loop 设备、私有挂载命名空间的 amd64 Linux 环境，以 root 身份在本目录中执行。宿主需要近期版本的 Debian 签名密钥和支持 trixie 的 debootstrap。

```bash
apt-get install --no-install-recommends debootstrap debian-archive-keyring \
  qemu-system-x86 qemu-system-gui qemu-utils seabios extlinux syslinux-common \
  e2fsprogs fdisk util-linux rsync openssl python3 ca-certificates wget
export TANDEM_SOURCE="$(realpath ../tandem-os)"
bash build.sh bootstrap
bash build.sh native
bash build.sh image
bash vm.sh smoke
```

- `bootstrap` 用签名校验过的 Debian trixie 仓库建立 Linux 原生文件系统和编译环境，安装 `packages` 中的包。默认使用 Debian 官方源，可用 `DEBIAN_MIRROR` 选择镜像站。此处首次构建使用 `https://mirrors.aliyun.com/debian`。
- `native` 把原生桌面、索引、会话文件复制进专用根目录，再在 Debian 内编译。仅修改了 QML 或资源时可以使用 `bash build.sh refresh`，它会先检查 C++ 和编译脚本是否有变化。
- `image` 在独立挂载命名空间中用临时文件创建磁盘分区，安装 EXTLINUX、测试登录单元、桌面应用和示例数据。它检查 ELF 依赖、离屏 QML 加载和 QCOW2 结构，最终核对磁盘校验值。中间的稀疏文件保留在 Linux 文件系统，成功后自动移除。
- 默认只构建 Qt 桌面及文件索引。打包含 Agent 的镜像前，在安装了 Rust、Go 和 Python 的普通用户环境中运行 `bash stage-agent.sh ~/vm-extras`。脚本会生成 `aci-manager`、`aci-cli`、`aci-mcp`、`tandem-windows`、`tandem-tasks`、`tandem-wish-gateway`、`cli-normalizer` 和 Python SDK。用 `TANDEM_EXTRAS=/home/用户名/vm-extras bash build.sh image` 将它们放到虚拟机的 `/opt/tandem/`。请确认该目录不含私钥或用户配置。启动后用 `.\vm.ps1 exec python3 -B /opt/tandem/sdk/python/check.py /opt/tandem` 核验 Python 与 Rust 互操作。
- 可选环境变量包括 `TANDEM_BUILD_DIR`（专用 Linux 工作目录）、`TANDEM_VM_DIR`（成品根目录）、`TANDEM_IMAGE`（选择指定 QCOW2 文件）、`TANDEM_SAMPLES=0`（构建时不加示例图）、`TANDEM_TCG=1`（无 KVM 时使用软件模拟）、`TANDEM_BOOT_TIMEOUT`（默认 100 秒）。
- 如要包含可选的本机模型，在构建时指定 `TANDEM_AI_DIR`，其中包含预先准备好的 Qwen3、独立 Node 和 Python 离线组件。脚本调用 `model/install.sh`，将其安装到 `/opt/tandem-ai`。只有实际安装的镜像才为桌面设置模型环境。使用 `.\vm.ps1 exec /opt/tandem/tools/local-assistant --studio --check` 做推理和生成测试，按 **Ctrl+Shift+K** 使用助手。模型自检不会申请桌面权限。
- 默认开发镜像使用专用普通用户自动登录。独立登录版另装 SDDM。两种模式均不含磁盘安装程序。物理 GPU、多屏、电源和实体机安装仍需单独验收。

## 脱离构建目录运行

镜像内置引导程序、内核、桌面和全部已选组件。将 `tandem.qcow2` 复制到另一台 Linux x86_64 开发机，核对 `SHA256SUMS` 后即可单独启动，无需安装源仓库。以下命令要求普通用户能够访问 KVM，有 GTK 图形会话，宿主已安装支持 zstd 的 QEMU 和 SeaBIOS。保留基础磁盘和写入层的相对位置。

```bash
qemu-img create -f qcow2 -F qcow2 -b tandem.qcow2 trial.qcow2
qemu-system-x86_64 -machine q35 -accel kvm -cpu host -m 4096 -smp 4 \
  -drive file=trial.qcow2,format=qcow2,if=virtio -nic none -display gtk,gl=off \
  -vga none -device virtio-vga,xres=1440,yres=900 -device qemu-xhci -device usb-tablet
```
