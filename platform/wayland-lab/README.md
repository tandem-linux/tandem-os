# 原生 Wayland 窗口实验

[预览十九的小屏系统菜单](COMPACT-MENU.md)验证了双窗上方的滚轮与键盘交互，并单独测试菜单查询断开时的窗口切换。

这里验证[路线图第 04 项](../../docs/ROADMAP.md)的两个问题。自有应用拆成独立进程后能否继续用 B 标题栏，以及能否和其他客户端共存而不叠加第二行标题。结果见[验收记录](ACCEPTANCE.md)。

[预览九](../../docs/PREVIEW-4.1.9.md) 在私有 niri 会话测试菜单与标题栏重叠、拖到另一行后松开、按住菜单锁屏和两种恢复顺序。普通桌面保留原有窗口内菜单。

[双屏平铺拖放](OUTPUTS.md)记录 B 版标题栏的裸左键对照、Super 拖动、窗口交换和边缘并排。带录像的入口是 ./check-outputs.sh --record-tiled。

[niri 平铺换位与拖动模糊](REORDER.md)记录普通左键、双窗身份和撤权检查、原版合成器的玻璃失效及实验对照。

## 复跑

在 Debian 13 以普通用户运行。基本依赖为 g++、pkg-config、qt6-base-dev、qt6-declarative-dev、qt6-wayland、qml6-module-qtquick、qml6-module-qtquick-window、qml6-module-qtquick-controls、qt6-svg-plugins、sway、dbus-daemon 和 python3。完整模式另需 python3-gi、gir1.2-gtk-3.0 和 grim。推荐安装 fonts-noto-cjk。

~~~sh
cd platform/wayland-lab
./check.sh
./check.sh --gtk --pixels
~~~

脚本将 C++ 客户端编译到临时目录，使用私有 D-Bus、独立 XDG 目录、两个虚拟输出和软件渲染。测试时禁用 Xwayland。Sway IPC 的路径来自本次创建的目录，目标容器按子进程 PID 定位。脚本只使用自建会话，不安装系统服务，不连接 ACI 或 Agent。正常退出后删除临时客户端和协议日志。环境需允许创建本机 Unix 套接字。

- 默认运行同时启动两个 Qt 进程。一个走 Qt 的标准装饰协商，另一个使用无框 QQuickView 并在 [Native.qml](Native.qml) 中直接载入桌面的 [WindowBar.qml](../../apps/desktop/qml/WindowBar.qml)。[probe.py](probe.py) 同时检查 Sway 窗口树、Wayland 协议事件和 Qt 实际帧及焦点。
- `--gtk` 增加独立的 GTK 3 测试窗口。检查有实际分配高度的 GtkHeaderBar，并确认 Sway 没有额外标题栏。
- `--pixels` 在私有显示器的两个缩放级别分别读取内存图像，检查 B 三色窗控的中心位置和颜色。测试不保存屏幕图像。若变更设计颜色或布局，需要同步确认取样点。
- 常规构建使用系统 Qt 5 开发包。自备 SDK 可像主仓构建脚本一样设置 QT_BASE_INCLUDE 和 QT_DECL_INCLUDE。使用整套便携 Qt 的运行时可另设 TANDEM_QT_RUNTIME，其下应有 lib、plugins 和 qml。

## 接入建议

1. 自有应用优先复用标题栏组件。独立进程将拖动、最小化等动作交给 QWindow 和合成器，不能照搬同一 QML 场景里的窗口坐标计算。当前适配器用于验证显示、焦点和缩放，布局按钮只提供本窗操作。真实系统布局需经桌面侧的可信接口完成。
2. 对自绘标题栏的应用保留客户端装饰。测试配置中为两个已知的自绘样本单独设置 `border none`。对请求服务端装饰的普通 Qt 窗口则保留服务端标题栏。窗口的 app_id 仅作显示规则匹配，不能据此授权。
3. 若期望其他应用的服务端标题也显示完整 B 效果，需在支持自定义装饰和材质的合成器上验证装饰绘制与窗口背后的取样。xdg-decoration 仅协商绘制方，不传递 QML 样式。不要给客户端跨应用截图权限来模拟玻璃。Sway 的常规边框配置不能完成系统级自定义 B 绘制。

现阶段保留现有 Sway 会话即可继续开发自有应用。正式切换合成器前仍需对候选平台验证阴影、圆角裁剪、动态模糊、多屏分数缩放、输入命中、锁屏和设备性能。

只读 Agent 窗口适配实验与候选协议见 [Rust 窗管与 Agent 协议核对](AGENT-PROTOCOLS.md)。

独立 Qt 进程的只读焦点授权另见 [Sway 焦点适配与复验](FOCUS.md)。

使用实际 niri 的独立命名空间、平铺与浮动窗口检查见 [niri 焦点实验](NIRI.md)。

[独立预览窗与真实 Dock](FRAME.md) 记录了受限 Sway 适配器、明暗实录和断线回收。另见 [Sway 与 niri 的原生请求对照](NIRI-CONTROLS.md)。

[同场双窗与动态玻璃](UNIFIED.md) 包含 niri 模糊区域、收起恢复、独立锁屏及双窗权限测试。
