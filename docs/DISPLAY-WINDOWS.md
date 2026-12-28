# 跨屏切换与应用窗口

在 tandem 独立 Sway 会话中，从启动器打开浏览器或终端。按 **Ctrl + Alt + Shift + PgDn** 将应用所在工作区移到右屏，留在左屏的桌面随即可以继续使用。按 **Ctrl + Alt + Home** 或 **Ctrl + Alt + End** 轮换焦点，不用先关闭应用。更新会话配置后，保存工作并重新登录即可使用。

从启动器或搜索打开 Firefox 与终端后，两者可以同时运行。回到桌面，再点一次应用图标即可切回原窗口，浏览器页面和终端内容都会保留。改密工具运行时需先完成改密。关闭外部应用时，只有仍在它的专用工作区且该工作区已空，才会返回原桌面。

如果应用有多扇窗口、离开原来的专用工作区，或桌面不能核实启动进程，请用 **Ctrl + Alt + Home / End** 手动切换。把整个工作区移到另一块屏幕仍可保留关联。点新闻或天气链接时，系统不会把新网址发送给已运行的浏览器。

| 操作 | 快捷键 | 范围 |
| --- | --- | --- |
| 切换本屏工作区 | Ctrl + Alt + PgUp / PgDn | 仅当前显示器 |
| 向前或向后轮换工作区 | Ctrl + Alt + Home / End | 包含其他显示器。可重复按到目标窗口所在的工作区 |
| 移到左屏或右屏 | Ctrl + Alt + Shift + PgUp / PgDn | 整个工作区一起移动，保留同组窗口及焦点 |
| 当前外部窗口全屏或还原 | Ctrl + Alt + F | 仅浏览器和终端的专用工作区，其他显示器保持原状 |

若一块屏幕被拔出，Sway 会把它的工作区移到仍可用的显示器上。当前可见的可能是刚移回的应用，也可能是原来的桌面。用 **Ctrl + Alt + Home / End** 找回另一组窗口。只剩一块屏幕时也可用 **Ctrl + Alt + PgUp / PgDn**。重新接屏后，如需调整位置，先切换到目标工作区，再按移屏快捷键。

快捷键由 [Sway 会话配置](../platform/session/sway.conf) 提供，SDDM 登录后可在「键盘快捷键」中查看。Qt 桌面内部仍用 **Ctrl + Alt + ← / →** 切换桌面，用 **Ctrl + Alt + Shift + ← / →** 移动单个内部窗口。通过其他桌面直接启动 `run.sh` 时，外部应用由该桌面管理。本次改动不赋予助手操作第三方窗口的权限。

## 隔离复验

使用普通用户，准备已编译的 Qt 6 桌面、Sway 和 swaymsg、Python 3、GTK 3 运行库（Debian 13 的 `libgtk-3-0t64`）。Sway 需支持 headless 输出的 `create_output` 和 `output … unplug`。快捷键页测试还需 `qt6-declarative-dev-tools` 与 `qml6-module-qttest`。

```sh
python3 -B apps/desktop/tests/display-workspaces.py
python3 -B apps/desktop/tests/display-workspaces.py --workspace tandem-browser
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
  /usr/lib/qt6/bin/qmltestrunner -input apps/desktop/tests/tst_DisplayKeys.qml
```

[窗口测试](../apps/desktop/tests/display-workspaces.py) 仅使用新建的临时主目录和私有 Wayland、Sway 套接字。它从会话配置中取出导航按键，不启动登录脚本和锁屏程序。先在唯一的无头输出上校验输入通道，再添加第二屏，通过虚拟键盘向私有合成器发送真实组合键。测试直接读取 Sway 的窗口树，逐次比对进程、容器 ID、工作区、焦点、可见性、全屏状态与逻辑坐标。

在 Ubuntu WSL 的 Sway 1.11、Qt 6.10.2 软件渲染环境中，两种工作区各通过 16 个检查点。每轮运行一个实际的 Qt 桌面和两个独立 GTK 3 Wayland 客户端。该次运行的容器 ID 为 5、7、8，全程保持不变。

- 左屏 1280 × 800、1 倍缩放。两扇 GTK 窗口各占 640 × 800。移到右屏 1920 × 1200、2 倍缩放后，两扇窗口各占 480 × 600 逻辑像素。将焦点窗口全屏后占 960 × 600，切回时恢复原有平铺。
- 在右屏只有一个工作区时，原有 PgUp 仍停留在右屏。Home 能切回左屏全屏桌面，End 再回到刚才的 GTK 窗口。
- 拔出右侧模拟输出后，两扇窗口回到左屏。重新添加右屏并移入桌面，再拔出左屏，桌面保持焦点，原来的两扇窗口都可从剩余屏幕找回。单屏再次请求移屏仍可使用原桌面。
- [快捷键页测试](../apps/desktop/tests/tst_DisplayKeys.qml) 核对了 SDDM 与普通窗口的提示差异，以及 520、320、270 逻辑像素宽度下的标签与按键布局。

这两轮使用专用工作区名和独立 GTK 客户端，未启动 Firefox 或终端。上下排列的显示器可跨工作区切换，本页移屏快捷键只指定左右方向。真实显示器的插拔仍需在硬件上验证。

### 已运行的应用

用普通用户运行 `bash apps/desktop/tests/login-workspaces.sh`。需要 Qt 6 开发工具、C++17、pkg-config、bubblewrap 和支持无头输出的 Sway。测试在隔离的进程、挂载及网络环境中调用实际的 `LoginPreferences`，以独立 Qt 窗口代替浏览器、终端和改密工具。两块模拟屏幕分别为 1280×800 和 1920×1200，后者开启两倍缩放。

测试核对再次启动时的进程和窗口身份，验证取消请求、锁定、改密期间、窗口已移动及存在多个候选时的处理。也会检查关闭窗口后返回原工作区，以及其他窗口已占用工作区时不抢焦点。
