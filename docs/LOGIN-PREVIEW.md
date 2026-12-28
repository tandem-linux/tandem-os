# Debian 13 登录版开发交接

用户在普通桌面说明想做的事，助手找到合适的应用，先说清要读什么、要改什么，再按用户的选择执行。切换应用、锁屏或文件发生变化后，相关操作需要重新核对。下面分别标明新构建及以往虚拟机的验收范围。实体机安装和正式发布还需要独立验证。

## 从哪里开始

在 Ubuntu Bash 中准备 Git、Python 3.11 以上、带 rustfmt 的近期 Rust 稳定版。将三个工作目录放在同一级。VM 工程位于桌面仓库的独立分支，单独检出可保留两份工作树。日常构建使用主仓内的 `services/aci`。独立仓库用于验证互操作和 SDK 示例。

```bash
git clone --single-branch --branch main https://github.com/tandem-linux/tandem-os.git tandem-os
git clone --single-branch --branch main https://github.com/tandem-linux/aci.git aci
git clone --single-branch --branch vm/tandem-distro https://github.com/tandem-linux/tandem-os.git tandem-distro
git -C tandem-os rev-parse HEAD:services/aci
git -C aci rev-parse 'HEAD^{tree}'
(cd tandem-os && python3 -B scripts/check-release.py --aci ../aci)
```

两次 `rev-parse` 的结果应与[兼容记录](../scripts/aci-compat.json)中的 `aci_tree` 一致。同一个 ACI 树可以被不同的仓库提交引用。

登录版使用 `main` 的桌面和索引服务，在 Debian 13 构建根内由 Qt 6.8 编译，着色器也在同一环境生成。在使用过 Qt 5 的构建机上，请重新执行原生构建，并新建登录镜像。既有体验窗口与旧写入层可继续使用。

- 已有镜像的构建机可从 `tandem-distro` 双击 `open-login.cmd`，或按[登录版说明](https://github.com/tandem-linux/tandem-os/blob/vm/tandem-distro/README.md)从 PowerShell 7 指定构建号打开。普通启动无网卡。
- 新主机需要按[构建与复验](https://github.com/tandem-linux/tandem-os/blob/vm/tandem-distro/DEVELOPMENT.md#构建与复验)准备 WSL2 和 Debian 开发目录。可先使用 `TANDEM_LOGIN_NO_MODELS=1` 验证无需模型的路径。模型、QCOW2、写入层和登录凭据只保留在构建机。
- 单用户为 `tandem`。查看器内按 **F1**，主动点「显示密码」查看该基盘的初始值。更改密码后使用新密码。宿主掌握虚拟机管理通道和初始密码，只在这里使用测试数据。

## 五分钟体验

1. 在登录页输入密码并按回车。登录后按 **Ctrl+Alt+L** 锁屏，直接输入密码并回车即可返回。设置中的「账户与登录」可改密、选择空闲锁定时长或暂停新助手任务。
2. 完整版首次进入桌面时，先按 **Ctrl+Shift+K** 说「打开文件和手记，左右分屏」。核对将打开的窗口，然后单独允许配对并确认布局。已有其他窗口时先关闭它们，包括最小化的窗口。两窗都打开时可以说「把文件和手记并排显示」。[分屏流程](AGENT.md#首次登录时分屏)
3. 打开「文件 → 图片」，按住 Ctrl 选中两张差旅样图。打开助手，点「手记和清单」和「分析」。先核对两张图片的读取范围，再预览结果。可只存一项，也可以取消。**Ctrl+Shift+J** 查看回执，多条记录时可按标题或本地日期查找。[手选流程](TASKS.md#只整理选中的图片)
4. 在刚创建的清单中试「把未完成项交给出行备忘」。装有开发者示例时可以确认新建副本。再问「这份清单交给了哪些应用？」。先看已存的交付记录，点核对按钮才会读取应用里的状态。差异可另存为跟进清单，原清单和副本都保留。[第三方应用接口](CHECKLIST-APPS.md)
5. 试「下周一早上九点提醒我交报销单」，核对具体日期再确认。也可以在任务回执里点「稍后提醒」。有可用输出时可说「把音量调到百分之三十」，检查设备与原音量后确认。恢复前会检查设备或音量是否已经变化。[任务与恢复](TASKS.md) · [系统控制](../apps/desktop/SYSTEM.md)

6. 在已保存的手记正文中选中几行，按 **Ctrl+Shift+K**，说「把手记选中的文字交给 Markdown 清单」。确认读取选区后可以逐行校对，保存清单与交付文件分别确认。[手记选区](NOTE-LISTS.md)

需要在显示器之间找回工作区时，按 **Ctrl+Alt+Home / End**。将一组外部窗口移到左屏或右屏时，按 **Ctrl+Alt+Shift+PgUp / PgDn**。见[显示器和窗口](DISPLAY-WINDOWS.md)。

## 已验证的范围

预览二十二的首轮验证使用 Debian 13、Qt 6.8.2、无模型镜像和独立写入层。SDDM 与用户桌面均经 VirGL、D3D12 使用 GTX 1660 SUPER。两次交互登录、两种锁屏、密码错误重试、解锁保留会话、注销保留偏好、查看器重连均通过。手记选区和跨屏快捷键另在隔离 Wayland 会话验收。下表还包括历史镜像及开发环境的测试范围。

| 路径 | 结果与边界 |
| --- | --- |
| 图形会话 | SDDM、PAM、Sway、定制锁屏、拼音、注销与重登。VirGL 通过 D3D12 调用了 GTX 1660 SUPER。客体模型仍用 CPU。Windows 查看器还需回读、编码、缩放与绘制 |
| 桌面与 ACI | Qt 前台选择、Rust 管理器及提供方、Python SDK、本机会话总线、私有套接字和 MCP 联调。具体授权限制仍由提供方执行。固定短句、模板和离线分类各有范围 |
| 文件和交付 | 手选图片不需要整目录索引。索引、OCR、按图文检索需分别满足条件。批量改名、跨目录移动、手记、清单、待办和提醒各走独立确认，保存后用回执复核与撤销。只读文件定位不会自动选中或赋予写权限 |
| 真实服务 | Debian 来宾内运行 NetworkManager、BlueZ、PipeWire、索引服务和桌面通知。公开源测试实际取得天气和 Debian 新闻。模拟无线设备、虚拟 USB 和本机回环共享的结果只覆盖相应环境 |

具体构建号、磁盘与安装包摘要以及本机验收目录见[虚拟机验收记录](https://github.com/tandem-linux/tandem-os/blob/vm/tandem-distro/ACCEPTANCE.md)。开发版不包含物理磁盘安装器。关闭查看器只会断开显示，需使用同一版本的 `stop` 才会关机。

## 接下来优先验证

1. 在有恢复手段的实体 Debian 设备上验证登录与改密、原生 GPU、多屏热插拔、无线与蓝牙真机、休眠唤醒和回退。虚拟机暂停不能代替硬件睡眠。
2. 用非样例数据继续核对中文指令和实际应用的互操作。扩大真实大相册与长会话性能测试，记录误匹配、冷启动、交互延迟与内存变化。
3. 做正式部署前的权限、升级、卸载、包签名、素材许可和持续集成验收。日常桌面助手没有任意终端执行或任意文件写入的权限。
