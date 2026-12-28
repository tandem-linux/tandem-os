# tandem OS 的独立 Wayland 会话

本页适用于 Debian 13 amd64。安装包会添加一个可选的登录会话、应用程序和一套 SDDM 登录主题。安装时不会修改默认会话、登录管理器、现有用户的 Sway 配置或开机服务。桌面管理的窗口限于 tandem 自有应用。

包内附带两个可选的 systemd 用户套接字。安装时不会主动启用。升级前关闭旧版桌面。卸载前停用已启用的套接字并停止两个用户服务。命令见 SERVICES.md。

按 **Alt+L** 打开启动器或按 **Ctrl+K** 搜索。在输入前，标题栏会按当前功能和可用宽度列出本机助手、任务中心和锁屏的快捷键。也可从左上角品牌菜单进入「键盘快捷键」。

## 安装和首次登录

1. 在安装包所在目录核对发布方提供的校验值。可先执行下面的模拟安装，检查将要安装的依赖。
2. 运行正式安装命令。等待安装完成，保存工作并注销。首次尝试建议保留一个可用的其他桌面会话。
3. 在登录界面的会话列表中选择 **tandem OS**，使用本机账户登录。登录管理器可能记住你手动选择过的会话。
4. 在 SDDM 登录的专用会话中，点顶部菜单的「注销…」或按 Ctrl + Q，先保存工作，再点「注销」。默认选中「取消」，回车不会注销，Esc 返回原桌面。其他启动方式保留「退出 tandem OS」。桌面退出后对应的 Sway 会话结束并返回登录界面。

### 在应用和桌面之间切换

在当前独立登录版，按 **Ctrl+Alt+Page Up** 或 **Ctrl+Alt+Page Down** 轮换本显示器已有的 Sway 工作区。Firefox 页面和终端进程保持打开。按 **Ctrl+Alt+Shift+L** 可以直接从浏览器或终端锁屏。桌面原有的 **Ctrl+Alt+L** 锁屏、**Ctrl+Alt+左/右** 切换内部桌面仍可用。改动在下一次启动新版会话时生效。

### 打开终端

在已安装 `foot` 的 SDDM 独立登录版中，按 **Alt+L** 点「终端」。也可以按 **Ctrl+K**，搜索「终端」或 `foot` 后按回车。终端占用单独的 Sway 工作区。完成工作后在空闲的 shell 提示符下按 **Ctrl+D** 或输入 `exit`。如果仍在终端工作区，会返回桌面。

仅本机前台用户可以从这两个入口启动终端。启动参数固定，搜索框里的内容不会成为命令。助手没有终端执行权限。使用当前登录用户的普通 shell，命令对该用户的文件生效。

### 打开浏览器

启用了 `TANDEM_BROWSER=1` 的 SDDM 虚拟机登录版提供中文 Firefox ESR。在前台按 **Ctrl+K** 搜索「浏览器」或 `Firefox`，按回车打开空白页。也能从 **Alt+L** 的应用列表启动。在「新闻订阅」中点击标题可以读原文。天气详情下方的来源链接会打开 Open-Meteo 网站。

Firefox 在单独的 Wayland 工作区运行。**Ctrl+W** 关闭当前标签页，关闭最后一个窗口后会回到原桌面。已切到其他工作区或浏览器工作区仍有其他窗口时，桌面不会抢焦点。浏览器配置保存在当前用户的 `~/.local/share/tandem/firefox-esr/`。接入网络后，访问网站将按浏览器的隐私设置进行。

虚拟机默认无网卡，仍可打开空白页和本机服务。桌面的 `--offline` 选项还会关闭浏览器入口和卡片外链。浏览器只接受前台用户的点击或按键。搜索框文字不会成为 URL，助手没有浏览器控制权限。新闻链接按订阅地址规则复核，HTTP 仅限本机回环。网页加载及后续跳转由 Firefox 处理。

### 账户与登录

从 SDDM 进入独立桌面后，打开「设置 → 账户与登录 → 管理」。登录和锁屏使用同一个本机账户。安装了 `foot`、`python3` 和 `passwd` 时，可点「更改密码」。系统会在独立终端里依次提示输入当前密码、新密码和重复的新密码。每次输入后按回车，屏幕不回显字符。在提交前按 Esc 可以取消。密码由 [Debian 的 passwd](https://manpages.debian.org/trixie/passwd/passwd.1.en.html) 读取，桌面和 ACI 不接收密码。虚拟机查看器的 F1 提示只保留基盘初始密码。

自动锁屏可选 1、5 或 15 分钟。偏好保存在 `~/.config/tandem/idle-seconds`，重新登录后生效，不重启本次会话的 `swayidle`。未设置时默认 5 分钟。TTY 和开发窗口不显示账户页。

安装示例中的包名按实际下载的文件名替换。

~~~bash
apt -s install ./tandem-os_4.1.0~preview22-1_amd64.deb
sudo apt install ./tandem-os_4.1.0~preview22-1_amd64.deb
~~~

若只想在现有 Linux 桌面里试用程序，可运行下面的命令。它以窗口模式启动，使用临时数据，不注册系统通知服务。

~~~bash
/opt/tandem/run.sh --windowed --fresh --offline
~~~

## 会话的行为

- 登录管理器加载 /usr/share/wayland-sessions/tandem.desktop，运行 /opt/tandem/session/start.sh。也可在本机独立 TTY 通过 PAM 登录后以普通用户手动运行该入口。请勿在其他图形桌面内启动第二个登录会话。
- 入口使用独立的 sway.conf，禁用 Xwayland，不启动外部应用菜单、面板或其他桌面。Sway 负责显示器、输入和合成。tandem OS 负责其自有窗口、工作空间、菜单和 Dock。
- 桌面通过 run.sh --notifications 启动，只在通知总线名空闲时提供通知服务。会话优先沿用用户 D-Bus，没有可用的总线时使用 dbus-run-session。许愿网关不会自动启动。
- Super + L、空闲达到当前时限和 logind 的锁定信号会请求 swaylock。外部发起的睡眠由 `swayidle -w` 的 `before-sleep` 处理器等待锁屏确认。桌面菜单的手动锁定通过就绪信号确认锁定。密码验证由系统 PAM 和 swaylock 负责。
- 在上述 Sway 会话内从桌面菜单或欢迎页点「睡眠」并确认，桌面会先撤销当前助手审批并重新向 logind 查询权限。只在允许非交互睡眠时启动本次锁屏。收到本次 `--ready-fd` 就绪信号后，重新检查登录会话、电源状态与锁屏进程，再调用一次 `Suspend(false)`。授权需交互、锁屏失败、等待超过 8 秒、会话状态变化或提前解锁都会放弃未发出的睡眠请求。锁屏后系统拒绝睡眠，会在解锁后提示。其他桌面沿用各自的电源和锁屏策略。
- 配套的 Debian 13 登录镜像检测到专用暂停设备时设置 `TANDEM_VM_PAUSE=1`。欢迎页（Ctrl+Alt+W）和桌面菜单会显示「暂停虚拟机」。客体收到同样的 logind 请求后，由镜像提供的 systemd 服务核实本次锁屏并请求宿主暂停虚拟 CPU。查看器按 F2 或点「恢复」后仍需解锁。暂停期间保留内存，不能关闭宿主或当作保存磁盘快照。仅设置环境变量不会安装这些服务。该镜像的 SDDM 主题配置 `PowerMode=session-only`，登录前隐藏睡眠入口。
- 在 Debian 13 的 KVM 软件渲染和 VirGL 登录桌面上已复验取消、暂停、恢复、原生锁屏和返回同一桌面。虚拟机暂停不覆盖物理设备的睡眠与唤醒。实体机的电源与显卡恢复需单独验证。
- 此保护依赖活动的本地 logind 会话、支持会话锁协议的合成器和正常工作的 swaylock。logind 的 InhibitDelayMaxSec 限制了睡眠前的最大等待时间。强制休眠、锁屏程序失败或缺失 logind 时无法保证睡眠前锁定。首次使用请先在目标设备上验证手动锁屏、密码解锁和睡眠恢复。离开机器前应确认锁屏实际生效。
- 如果空闲监控进程意外退出，启动器关闭对应的桌面与 Sway 会话。会话清理只处理本次启动的进程和 IPC 套接字。桌面运行需要可用的 Wayland 图形驱动。电源、背光、网络等权限仍受系统策略限制，详见 SYSTEM.md。

## 锁屏外观

装有 `session/tandem-lock` 的版本会在锁屏后直接显示日期、时间、用户名和密码框。键盘始终可以输入，按退格删除、Esc 清空、回车验证。大写锁定和验证失败会显示在密码框下方。锁屏使用会话壁纸，和 SDDM 登录页分开。可在「设置 → 日期与时间 → 查看详情」核对本机时区、网络校时服务和同步状态。

这个版本基于 [Debian 13 的 swaylock 1.8.2 源码](https://packages.debian.org/source/trixie/swaylock)。定制部分只负责绘制和时钟刷新，界面不读取密码内容，仅按缓冲区长度画出有限数量的圆点。快捷键、菜单和空闲锁定仍由同一套 Wayland 锁和系统 PAM 处理。安装时保留发行版的 swaylock 和 PAM 配置。未安装定制程序时调用系统自带的 swaylock。

在 Debian 13 构建环境准备 `build-essential pkg-config meson ninja-build libpam0g-dev libaudit-dev libgdk-pixbuf-2.0-dev libpango1.0-dev libcairo2-dev libxkbcommon-dev libwayland-dev wayland-protocols python3 curl`，在源码根目录执行以下命令。脚本会校验上游归档的 SHA-256，强制启用 PAM，再生成二进制、许可证和校验清单。输出目录必须是全新目录。

~~~bash
curl -fLO https://deb.debian.org/debian/pool/main/s/swaylock/swaylock_1.8.2.orig.tar.gz
bash platform/session/locker/build.sh swaylock_1.8.2.orig.tar.gz ./locker-output
export TANDEM_LOCK_DIR="$PWD/locker-output"
~~~

后续在同一环境运行 `platform/session/stage.sh` 或镜像构建脚本。桌面程序也需要从本次源码构建，旧桌面的菜单入口仍直接调用系统自带的 swaylock。

## 可选的 SDDM 主题

登录页和桌面锁屏采用相同的时钟、头像和密码框布局。登录页由 SDDM 显示，校验由 SDDM 和系统 PAM 完成。上次登录的账户或唯一一个可见的本机账户会自动填入，光标直接落在密码框。按回车登录。需要其他账户时点击用户名或「切换账户」，输入用户名后按回车。左下角可选择桌面会话，右上角可临时切换明暗外观。电源操作需再次确认，按 Esc 可取消。

在单独的 Debian 13 虚拟机中，SDDM 和用户桌面分别运行自己的 Sway。注销会结束用户桌面并返回登录页，再次登录会创建新的桌面会话。锁屏解锁则保留原会话。虚拟机使用专用登录配置，普通桌面包不修改系统默认登录方式。

仅适用于已使用 SDDM Qt 6 的机器。其他登录管理器可以选择 Wayland 会话，但不会读取这个主题。无需更改默认登录管理器。先在现有图形桌面内用测试模式预览，不输入真实密码。

~~~bash
sddm-greeter-qt6 --test-mode --theme /usr/share/sddm/themes/tandem
~~~

若预览缺少模块，请确认已安装 qml6-module-qtquick、qml6-module-qtquick-controls、qml6-module-qtquick-window、qml6-module-qtquick-templates、qml6-module-qtqml、qml6-module-qtqml-models 和 qml6-module-qtqml-workerscript。不要在预览失败时启用主题。

要启用主题，先检查 /etc/sddm.conf 及 /etc/sddm.conf.d/ 中是否已有主题设置，并备份自己需要调整的配置。使用 sudoedit 编辑一个新的 /etc/sddm.conf.d/90-tandem.conf 文件，按需创建父目录，写入以下内容。

~~~ini
[Theme]
Current=tandem
~~~

如果 /etc/sddm.conf 中已有 Current 配置，它的优先级更高。下次正常重启系统后核对主题，避免在有用户登录时重启显示管理器。主题默认按本机时间切换，也能在登录界面用右上角按钮临时切换明暗。

## 还原和卸载

先移除自己新增的主题设置或还原备份，在下一次启动确认原登录界面可用。若主题无法加载，可在独立 TTY 登录，撤销该配置后正常重启。切换到其他桌面会话后再卸载。

~~~bash
sudo apt remove tandem-os
~~~

卸载不会删除个人资料。启动器没有写入系统默认会话设置。用户数据保留在用户的 XDG 配置和数据目录内。

## 从已解压的发布包构建

从同版本仓库根目录执行 platform/session/stage.sh。第一个参数是已解压且来源可信的完整 [系统 Qt 6 桌面包](THIRD_PARTY.md)，须保留原始许可、QT6-DEPENDS 和 SHA256SUMS。不要传入独立 Agent 包或旧版随包运行时。第二个参数指定已有目录下全新的 .deb 文件，第三个可选参数是 Debian 版本号。构建使用普通用户权限。

~~~bash
deb=./tandem-os_4.1.0~preview22-1_amd64.deb
./platform/session/stage.sh /path/to/tandem-os-4.1-preview22-linux-x86_64 "$deb"
dpkg-deb --info "$deb"
dpkg-deb --contents "$deb"
~~~

脚本从源码树读取会话文件和完整的 platform/session/sddm 主题，在输出目录下建立全新的临时目录。dpkg-deb --root-owner-group 只为包内的文件设置 root 所有者，不需要对构建机执行安装或更改权限。若目标文件已存在，请选择新的文件名。
