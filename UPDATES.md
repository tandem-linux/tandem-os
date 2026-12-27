# 离线试装与回退

这套命令为本地 Debian 13 测试虚拟机升级 `tandem-desktop-vm` 桌面包。试装使用独立的写入层，原会话在整个检查期间保持关机。内核、启动器、系统依赖和独立模型沿用原镜像。只使用你信任的本地构建包，包内安装脚本会以客体 root 身份执行。校验值用于核对文件，无法证明发布者身份。

**回退会切换整台虚拟机的磁盘。** 两边各自保留设置、文件和任务历史。升级后新建的文档在旧盘里看不到，切回新版就会重新出现。回退后在旧盘写入的内容也留在旧盘。请单独备份重要文件，工具不会合并两个分支。

## 在 Windows 上操作

下面以从文件助手版试装集成预览版桌面包为例。在本目录使用 PowerShell 7，先查看对应版本的会话。要操作其他版本，把所有命令中的 `rename` 换成 `inbox`、`preview` 或省略它。CPU 版使用 `.\vm.ps1` 和相同的升级子命令。窗口标题标识会话入口，已安装的版本以 `verify-desktop` 的结果为准。

```powershell
.\gpu.ps1 sessions
.\gpu.ps1 rename history
```

在原虚拟机里保存工作，关闭查看器再执行正常关机。窗口关闭后虚拟机仍在运行。如已关机，无需再执行 `stop`。使用 [验收记录](ACCEPTANCE.md) 里的包路径和独立取得的 SHA-256。路径必须是 WSL 可访问的绝对路径。

```powershell
.\gpu.ps1 rename stop
if ($LASTEXITCODE -ne 0) { throw '请检查关机状态' }
$package = '/mnt/h/tandem-linux/vm-preview/debian13-20261227-190259-tBHRBg/tandem-desktop-vm.deb'
$digest = 'd482aa8cb3a4d61d286f7408ed32d300d03ff38f968a916d1cdfc8ed56f04bef'
.\gpu.ps1 rename stage-upgrade $package $digest
if ($LASTEXITCODE -ne 0) { throw '试装未正常结束，请先查看 history' }
.\gpu.ps1 rename history
.\gpu.ps1 rename open
.\gpu.ps1 rename verify-desktop
```

试装要求包名、amd64 架构、已安装状态和文件清单正确，候选版本按 Debian 规则必须严格更新。遇到版本相同、包不完整、原桌面文件有改动或缺少依赖时，先处理相应问题。不要通过原地安装绕过检查。

要回退，请在当前会话保存工作并关闭查看器。以下命令切换到当前盘最近一次升级的另一侧。再次执行同一流程即可切回。

```powershell
.\gpu.ps1 rename stop
if ($LASTEXITCODE -ne 0) { throw '请检查关机状态' }
.\gpu.ps1 rename rollback
if ($LASTEXITCODE -ne 0) { throw '切换失败，请检查 history 和磁盘' }
.\gpu.ps1 rename open
.\gpu.ps1 rename verify-desktop
```

| 操作 | 适用情形 |
| --- | --- |
| `history` | 查看 `active` 所选目录和 `pairs` 中的升级记录。记录按时间顺序从 1 编号，`before`、`after` 中的版本是试装当时的值 |
| `rollback 1` | 在第一条记录的两侧切换。当前盘必须属于这条记录 |
| `select-upgrade 1 before` | 关机后直接选择第一次升级前的盘，即使后来新建了其他测试会话 |
| `select-upgrade 1 after` | 关机后直接选回第一次通过检查的盘 |
| `resume`、`view` | GPU 版关机后依次运行，明确恢复所选写入层并接入窗口 |
| `open` | GPU 版在已启用试装记录时自动恢复所选写入层。未启用记录且已关机时会新建写入层 |
| `start` | 主动新建写入层并将它选为当前会话。不会把旧版数据复制到这个新环境 |

## 检查过程与故障处理

1. 启动器锁定同一版本的本地状态目录，拒绝在查看器持锁、其他启动命令正在执行或仍有虚拟机进程标记、套接字时切换。遇到此类提示时，先核对 `sessions` 及相关进程。不要直接清除标记或强制终止虚拟机。
2. 检查静止的 QCOW2 写入层与独立基盘，复制该写入层并核对摘要。两份写入层都直接引用同一不可变基础镜像。请保留基础镜像、各写入层原路径及 [WSL 状态目录](DEVELOPMENT.md#原版与候选版相互独立)，移动或替换文件可能阻止后续启动。
3. 用私有套接字启动副本，检查登录、Wayland、可见桌面和包完整性。GPU 版还检查 VirGL。核对本地包、传输字节和客体文件摘要，在副本内试算并安装。随后验证桌面，正常关机并冷启动，检查新开机编号和安装版本，再次关机。
4. 再次检查两份写入层、原盘摘要和基础镜像摘要。先写升级记录，再原子替换 `path`，最后完成记录。若在写入记录与切换之间中断，`history` 中的 `uncommitted` 标识尚未启用的候选，`active` 仍指向原盘。若已切换，`history` 将该次试装计入已完成记录。
5. 若试装失败，先看 `history`，用 `resume` 恢复所选盘。失败的副本保留在日志所示目录，可能含有原盘的私人数据。若私有测试机未能确认关机，检查输出中的 `/tmp/td-update-…` 目录和对应进程。不要将未通过检查的副本接入日常会话。

旧的 `vm.ps1 upgrade` 保留给已有的一次性实验脚本，会直接改写运行中的客体。不要把它与离线试装混用。

## 独立复验

在 Ubuntu WSL 进入本目录，使用本机已准备的 QEMU、KVM 和 H 盘成品。前两项检查只用临时数据。第三项创建专用状态和测试盘，所需文件及其校验值固定在 [tests/lab-upgrade.sh](tests/lab-upgrade.sh)。该脚本不会连接已打开的桌面。

```bash
python3 -IB tests/test-updates.py
python3 -IB tests/test-upgrade-guest.py
sudo bash tests/lab-upgrade.sh
```

真实安装测试需要数次冷启动。日志、各阶段截图、包版本、开机编号、样本摘要和两份写入层位于本次输出的 `/mnt/h/tandem-linux/vm-tests/upgrade-…` 目录。

测试成功后，还可以用普通 WSL 用户离线复核磁盘。把下方路径换成本次的输出目录。脚本使用 `qemu-img` 在 `/var/tmp` 依次创建临时稀疏文件，用 `debugfs` 只读检查桌面文件、安装状态与测试文档。它需要保留原盘、试装失败的副本、正常升级的副本和两个参考安装包。

```bash
python3 -IB tests/check-upgrade-disks.py /mnt/h/tandem-linux/vm-tests/upgrade-20261227-192126-pvf9wEEj
```
