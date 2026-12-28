# tandem OS · Debian 13 本地虚拟机

本仓库自有的构建脚本、工具和文档采用 [MIT + NO CLAUDE License 1.0](LICENSE)（`LicenseRef-MITNC-1.0`）。第 2 条规定了对 Anthropic 等相关方的限制和独立使用者的例外。分发副本或实质性部分时，请保留版权声明与完整许可。桌面、ACI、Debian 软件包、其他第三方组件、模型及素材分别适用各自的授权。

## 快速上手

需要一张开机即可试用、关机后清空临时数据的光盘时，见 [Live ISO 构建和复验](LIVE.md)。已在无硬盘、无网卡的独立 KVM 里分别跑通 BIOS 与 UEFI 启动。下文是可保存写入层的本地登录镜像。

本分支包含构建脚本和测试。镜像、模型及登录凭据均未上传。按[准备步骤](DEVELOPMENT.md#新机器首次准备)检出主线桌面，由 Debian 13 的 Qt 6.8 构建登录页、桌面、索引和图形工具。已有的 Qt 5 体验版可以继续运行。

本构建机的完整 GPU 登录版位于 `H:\tandem-linux\vm-login\debian13-20261228-090418-gFNOXH`，可在设置中改密和选择锁屏时间，也能直接整理所选照片，无需创建索引。

在本机构建目录双击 **[open-login.cmd](open-login.cmd)** 即可打开这份 GPU 登录版。也可在 `tandem-distro` 目录打开 **PowerShell 7**，运行下方命令。

~~~powershell
.\login.ps1 gpu build debian13-20261228-090418-gFNOXH open
~~~

1. 首次启动会校验基盘并创建独立的写入层，可能需要几十秒。以后用同一条命令继续上次的工作。若窗口已打开，直接切回该窗口。
2. 登录账户为 `tandem`。按 **F1** 打开提示，再点「显示密码」。这里只能查看当前基盘的初始密码。改过密码后请用新密码。点击虚拟机窗口，输入密码并按回车。
3. 首次登录可直接按 **Ctrl+Shift+K** 输入「打开文件和手记，左右分屏」，核对后再允许和确认。请先关闭设置等其他窗口，最小化仍算打开。若两窗均已打开，可说「把文件和手记并排显示」。
4. 在「文件 → 图片」选中一两张示例图，按 **Ctrl+Shift+K** 点「手记和清单」，再点「分析」。核对图片数量，允许本次读取，预览后可取消或保存。按 **Ctrl+Shift+J** 查看回执。有多份结果时，点「历史记录」可按标题、日期或时间查找。
5. 也可以说「下周一早上九点提醒我交报销单」。看清日期和正文后再确认，点「查看日历」核对。想输入中文，先将 Windows 输入法切到英文，再在来宾输入框按 **Ctrl+空格**。
6. 从「设置 → 账户与登录 → 管理」更改密码或空闲锁屏时间。新时限在下次登录后生效。[操作说明](DEVELOPMENT.md#账户与登录)
7. 按 **Ctrl+K** 搜索 `Firefox` 或「终端」。按 **Ctrl+Alt+Page Up / Page Down** 切回桌面或返回应用。普通启动默认离线，访问网络服务需关机后[按次联网](DEVELOPMENT.md#按次联网)。
8. 点击 Dock 右侧废纸篓或「文件」侧栏的「废纸篓」，用后退箭头回到原目录。手记请点窗口右下角的「手记废纸篓」。在短屏上可用滚轮、方向键或菜单上下箭头查看更多选项。

本次快捷方式启动独立的新版本。已有登录版的数据仍在原写入层，运行 `.\login.ps1 gpu build debian13-20261228-053026-JjfEF9 open` 可继续原来的桌面。

**关闭查看器后虚拟机仍在运行。** 要释放内存，先保存工作，再用下表的 `stop` 关机。虚拟机默认无网卡，宿主保留管理通道，只适合演示和测试数据。

**没有这份基盘？** 以上命令依赖本机 Ubuntu WSL2 中的构建记录和初始密码文件，以及带 Tk、Pillow 的 Windows Python。请按[登录版构建与复验](DEVELOPMENT.md#构建与复验)创建自己的镜像，使用新目录的完整名称替换命令中的构建号。没有模型时可选 [`TANDEM_LOGIN_NO_MODELS=1`](DEVELOPMENT.md#选择镜像)，跳过上面的分屏步骤。仅需自动登录的基础桌面时，见[从源码构建](#在-ubuntu-或-debian-重新构建)。

## 管理这个版本

每次都保留 `gpu build` 和区分大小写的完整构建号。省略构建号会操作默认登录版，省略 `gpu` 会操作软件渲染版。即使使用同一个基盘，它们也有各自的磁盘和会话。

| PowerShell 7 命令 | 用途 |
| --- | --- |
| `.\login.ps1 gpu build debian13-20261228-090418-gFNOXH open` | 首次启动、关机后继续，或连接运行中的无网卡桌面 |
| `.\login.ps1 gpu build debian13-20261228-090418-gFNOXH open-online` | 关机状态下按次启用 IPv4，可访问局域网和互联网。关机后普通启动恢复离线 |
| `.\login.ps1 gpu build debian13-20261228-090418-gFNOXH info` | 查看运行、暂停、KVM 和本次启动的网卡模式 |
| `.\login.ps1 gpu build debian13-20261228-090418-gFNOXH check` | 核实登录页或桌面及实际渲染器。暂停时请先恢复 |
| `.\login.ps1 gpu build debian13-20261228-090418-gFNOXH view` | 仅重新连接已运行的虚拟机 |
| `.\login.ps1 gpu build debian13-20261228-090418-gFNOXH wake` | 查看器关闭时也能恢复暂停，仍须解锁 |
| `.\login.ps1 gpu build debian13-20261228-090418-gFNOXH stop` | 请求正常关机，保留本版本的文件。暂停时先恢复再关机 |

[指定登录镜像版本](DEVELOPMENT.md#指定登录镜像版本) · [暂停与恢复](DEVELOPMENT.md#暂停与恢复) · [本版验证记录](ACCEPTANCE.md#2026-12-28-登录版交接) · [历史版本与验证](#历史版本与验证)

## 常用快捷键

| 按键 | 用途 |
| --- | --- |
| **Ctrl+Shift+K** / **Ctrl+Shift+J** | 分别打开本机助手和任务中心 |
| **Ctrl+K** / **Ctrl+空格** | 打开桌面搜索 / 在输入框里切换客体拼音。请先将 Windows 输入法切到英文 |
| **Ctrl+Alt+Page Up / Page Down** | 在桌面、浏览器和终端的现有工作区之间切换 |
| **Ctrl+Alt+Shift+L** | 从浏览器、终端或桌面锁定当前会话 |
| **Ctrl+L** | 在「文件」中输入路径或共享地址 |
| **Ctrl+Alt+L** / **Ctrl+Q** | 锁屏 / 打开注销确认，Esc 取消 |
| **Ctrl+Alt+W** | 登录后打开欢迎页，选择「暂停虚拟机」并确认，桌面先锁屏再暂停 |
| **F2** | 恢复已暂停的虚拟机，也可点「恢复」。随后输入密码解锁 |
| **Alt+L** / **Ctrl+K** | 在登录版选择或搜索「终端」和「Firefox 浏览器」 |
| **Super+Enter** | 在支持该快捷键的自动登录版打开客体终端 |

## 试用功能

想用样图试一遍，打开「文件 → 图片」，在「搜索与索引」中选用当前目录，开启「图片文字」并确认。等三张示例图完成索引后，按 **Ctrl+K** 搜「几时开会商量技术开发安排」，可找到 `会议通知.png`。清除索引会停止监听、移除缓存并保留原图。

| 功能与步骤 | 可以这样试 |
| --- | --- |
| [桌面播放控件](DEVELOPMENT.md#用桌面卡片控制-firefox) | 添加「正在播放」小组件，在 Firefox 播放媒体后切回桌面，直接暂停或继续 |
| [出行备忘](DEVELOPMENT.md#出行备忘与副本核对) · [进程隔离](DEVELOPMENT.md#隔离第三方清单应用) · [跟进清单](DEVELOPMENT.md#另存跟进清单) | 在助手输入「把差旅报销截图交给出行备忘」。复核两张凭证并保存，点「核对应用」单独确认创建副本。点「核对副本」，勾选仅副本中的差异，核对后另存。新清单可单独撤销 |
| [先看方案](DEVELOPMENT.md#先看方案) · [本机待办](DEVELOPMENT.md#从报销图片到本机待办) | 手动选图后告诉助手「帮我整理一下」，或直接说「把差旅报销截图加入本机待办」。保存清单后仍需单独确认创建待办。取消后可用「继续上次任务」找回回执 |
| [Markdown 清单](DEVELOPMENT.md#先看方案) · [在文件中显示](DEVELOPMENT.md#在文件中显示) | 说「把差旅报销截图保存为 Markdown 清单」，或从清单的「本机待办 → 切换应用」进入。点「核对 Markdown」，检查路径和未完成项再确认。文件保存在文稿的 `Tandem` 目录，保存或归档后可定位 |
| [按画面找照片](DEVELOPMENT.md#后台索引与中文语义检索) | 索引有实拍照片的目录后，搜「一只猫的脸部特写」，无需开启图片文字。也可在任务中心输入「找出猫的照片，整理成手记」，手动勾选候选。实拍测试集另存 |
| [分屏和临时相册](DEVELOPMENT.md#一句话分屏和固定临时相册) | 打开手记和文件，手选一至四张本机照片，告诉助手「把文件和手记左右分屏，用选中的照片做一个临时相册」 |
| [日历提醒](DEVELOPMENT.md#用助手设置和撤销提醒) · [从提醒继续原任务](DEVELOPMENT.md#从提醒继续原任务) | 保存手记或清单后点「稍后提醒」，或说「2分钟后提醒我继续上次任务」。点通知或日历里的「继续」回到原回执。重新登录后可说「查看上次提醒」或「撤销上次提醒」 |
| [声音、通知与日历](DEVELOPMENT.md#声音通知与日历) · [系统服务](DEVELOPMENT.md#系统服务) | 在控制中心调节音量、静音或切换默认输出，支持 WSLg 播放。通知支持应用按钮。点右上角时间，在提醒事项旁点「设置时间」。设置可查看供电与设备状态，有线网络可在隔离网络中单独测试 |
| [移动设备](DEVELOPMENT.md#移动设备) · [网络共享](DEVELOPMENT.md#网络共享) | 从文件侧栏确认挂载移动卷，或用地址栏连接 SMB、SFTP。默认不接入宿主磁盘或外部网络，共享复验使用客体内的测试服务 |

## 历史版本与验证

[全部验收记录](ACCEPTANCE.md)按日期和构建号列出测试环境、校验值及结果。若要复现早期登录版，请将上面各条 `gpu build` 命令中的构建号一并换成下表中的对应值。

| 历史登录版构建号 | 验证记录 |
| --- | --- |
| `debian13-20261228-041725-1UkGLN` | [浏览器与锁屏恢复](ACCEPTANCE.md#2026-12-28-浏览器与锁屏恢复) |
| `debian13-20261228-014931-iCRXuN` | [跟进清单](ACCEPTANCE.md#2026-12-28-另存跟进清单) · [分屏与临时相册](ACCEPTANCE.md#2026-12-28-一句话分屏和固定临时相册) |
| `debian13-20261228-013747-3NCm8e` | [文件定位](ACCEPTANCE.md#2026-12-28-在文件中显示) |
| `debian13-20261228-012215-bBPHmj` | [暂停与恢复](ACCEPTANCE.md#2026-12-28-暂停与恢复) |
| `debian13-20261228-010116-KkrEFL` | [提醒与同名清单](ACCEPTANCE.md#2026-12-28-提醒与同名清单) |
| `debian13-20261228-001710-eL7EGW` | [出行备忘与只读副本核对](ACCEPTANCE.md#2026-12-28-出行备忘与只读副本核对) |

### 其他会话的入口

以下命令只管理各自的会话。要重连或关闭上面的完整构建，请回到[管理这个版本](#管理这个版本)。

| 会话 | 命令和用途 |
| --- | --- |
| [默认登录版](DEVELOPMENT.md#独立登录版) | `.\login.ps1 gpu` 打开默认 GPU 会话，用 `.\login.ps1 gpu check` 检查、`.\login.ps1 gpu view` 重连、`.\login.ps1 gpu stop` 关机。去掉 `gpu` 管理默认软件渲染版 |
| [集成预览版](DEVELOPMENT.md#集成预览版) | `.\gpu.ps1 preview open`。在图片目录选两张凭证，告诉助手「把选中的文件移到文稿」，核对目的地后确认。用「撤销上次移动」复核反向路径。`.\gpu.ps1 preview password` 查看[锁屏初始密码](DEVELOPMENT.md#锁屏与系统时间) |
| [新版体验](DEVELOPMENT.md#锁屏与系统时间) | `.\gpu.ps1 demo open` 单独创建写入层，**F1** 查看初始密码，`.\gpu.ps1 demo stop` 关机 |
| [文件助手版](DEVELOPMENT.md#文件助手版) | `.\gpu.ps1 rename open`。选两张凭证，点助手的「所选文件加前缀」和「分析」，核对名称后确认。用「撤销上次批量改名」恢复 |
| [本机待办版](DEVELOPMENT.md#助手与本机待办版) | `.\gpu.ps1 inbox open`。建立图片索引后，在助手点「手记和清单」再点「分析」，核对结果并保存。点「打开清单」后单独核对本机待办 |
| [GPU 候选版与拼音输入](DEVELOPMENT.md#在-windows-中试用) | `.\gpu.ps1 open`。各自动登录版要继续关机前的工作，请按对应版本说明使用 `resume` 和 `view`。启用[离线试装与回退](UPDATES.md)后，`open` 恢复所选会话 |

在 PowerShell 7 用 `.\gpu.ps1 sessions` 查看会话，用 `.\gpu.ps1 load` 检查 CPU、内存、显示设备、WSL 换页与可用的 NVIDIA 整卡统计。`.\gpu.ps1 preview renderer` 专查集成预览版的渲染器。查看器可单独重开以使用缩放优化，客体端的像素比对需要带[局部刷新](DEVELOPMENT.md#试用局部刷新)的新基盘。已运行的虚拟机继续使用原基盘。

[开发与诊断](DEVELOPMENT.md) · [升级验收](ACCEPTANCE.md#2026-12-27-试装回退和切回新版) · [重建 Rust、Python SDK 和 Go 附加组件](BUILD-AGENT.md) · [准备本地模型](model/README.md)

## 原版自动登录开发镜像

下面的 `vm.ps1` 命令只针对原版开发会话。QEMU 从虚拟硬盘启动 Debian 13 amd64 内核。systemd 通过 PAM 创建普通用户 `tandem` 的 Wayland 会话，再调用项目自带的 `session/start.sh` 进入 Sway 和 Qt 桌面。默认使用 4 个虚拟 CPU、4 GiB 内存和软件渲染。无窗口模式固定为 1440 × 900，GTK 窗口可以随宿主尺寸自动调整。虚拟机没有网卡，也不挂载宿主的文档目录。

### 在 Windows 中使用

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

### Windows 窗口

如果 WSLg 未弹窗，在本目录执行 `.\vm.ps1 view` 即可接入当前会话。这个本地查看器使用 Windows Python、Tk 和 Pillow，通过 WSL 标准输入输出与 QEMU 的本机套接字传递画面和键鼠事件，不监听网络端口。它适合检查桌面和操作菜单，画面有刷新延迟，不支持宿主输入法或剪贴板同步。关闭查看器会保留虚拟机运行，按需用 `.\vm.ps1 stop` 正常关机。

如果已经关机，用下面的命令继续上次会话。想要一份全新环境时，将第一行换成 `.\vm.ps1 start`。

~~~powershell
.\vm.ps1 resume-headless
.\vm.ps1 view
~~~

### 试用任务中心

含 `tandem-tasks` 和 `aci-manager` 的构建支持这个流程。按 **Ctrl+Shift+J**，通过任务中心的索引设置选择 `/home/tandem/Pictures`。该目录里有用项目 Qt 测试工具生成的三张示例图，其中两张含「差旅报销」。索引授权由桌面用户操作，构建脚本不会预先授权目录。

再次打开任务中心，点击「整理差旅报销手记」，确认查找范围，复核原图、预览草稿并确认保存。可以从手记定位原图，或从任务中心撤销创建。开启图片文字识别后，Tesseract 可以提取中英文。按 **Super+Enter** 可在虚拟机中打开终端。

### 镜像和证据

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
