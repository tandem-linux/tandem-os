# Sway 上的 B 版窗控与真实 Dock

本文记录预览七的单窗流程。预览八另有 [双窗流程](PAIR.md)，包含从菜单和 Dock 激活可见窗口的 F 请求以及新的失效测试。

本实验运行两个独立的 Qt 进程。桌面进程加载正常的 Main.qml 和 Dock.qml，另一个进程用公共 [NativeFrame.qml](../../apps/desktop/qml/NativeFrame.qml) 展示两张随桌面分发的照片。两者都是 Sway 的真实 xdg-toplevel。最小化后照片窗口从工作区移入 Sway 的隐藏暂存区。点击 Dock 上的“预览”把原窗口移回。没有复制窗口像素来充当恢复后的窗口。

## 重现

在 Debian 13 普通用户环境安装 [Qt 和 Sway 依赖](README.md)，另需 Bubblewrap、可执行的 /dev/shm、允许用户命名空间的内核、Python 3.11 以上版本、Pillow、grim、支持 Rust 2024 的 Cargo。录制另需支持 libx264 的 FFmpeg。Rust 使用本机缓存，离线环境需预先有 sway-frame/Cargo.lock 中的依赖。以下路径相对仓库根目录。

~~~sh
bash apps/desktop/build.sh
export TANDEM_OUTPUT_DIR="$(mktemp -d)/frame"
export TANDEM_FRAME_RECORD=1
bash platform/wayland-lab/check-frame.sh
cat "$TANDEM_OUTPUT_DIR/frame.json"
~~~

需要在线准备公开的锁定依赖时可先执行 cargo fetch --locked --manifest-path platform/wayland-lab/sway-frame/Cargo.toml。若已解包本版 deb，可跳过编译桌面，把 TANDEM_FRAME_DESKTOP 设置为解包目录下 opt/tandem 的绝对路径，TANDEM_QT_RUNTIME 设为其中的 runtime 路径。仍需开发工具编译独立预览进程和 Rust 适配器。SWAY_LAB_PREFIX 可指定包含 bin/sway、bin/grim 的受信任软件树。只使用可信路径。

不设置 TANDEM_FRAME_RECORD 时跳过视频编码。不设置 TANDEM_OUTPUT_DIR 时只打印验收结果。目录必须此前不存在。测试创建独立的挂载、网络、用户和 PID 命名空间，使用临时 HOME、单个 HEADLESS-1 输出及软件渲染。不会连接现有 Wayland、X11、D-Bus 或个人文件。合成器配置关闭 Xwayland。

## 用户操作与权限

[原生请求对照](NIRI-CONTROLS.md) 中 Sway 的最大化及最小化请求都未产生预期几何或可见性变化。niri 可以正常放大和还原，最小化仍没有隐藏。这里只为私有 Sway 中的自有窗口增加了适配。没有改动合成器源码、日常登录服务或外部应用。

- [启动器](frame.py) 只把两个预先分配的匿名 SOCK_SEQPACKET 端点分别交给桌面和预览进程。桌面端要求临时、离线、窗口化和明确启用测试入口。排除检查器、Agent 工作区及配对。既有 [焦点观察器](FOCUS.md) 保持只读。
- [Rust 适配器](sway-frame/src/main.rs) 单独持有已连接的 Sway IPC、两个 pidfd 和两个专属通道。检查 IPC 对端凭据、pidfd 的内核进程号及退出状态，并固定窗口号、工作区、屏幕几何和客户端角色。只接受直接属于工作区的单个浮动叶子和桌面平铺叶子。SO_PEERCRED 对匿名套接字证明的是创建它的父进程，通道安全还依赖启动器独占分配和不泄露描述符。
- [Qt 通道](../../apps/desktop/NativeTask.h) 在旧单窗流程中使用三个单字节请求。预览端可发送 Z 切换放大和 M 隐藏，桌面端发送 R 恢复。操作前复核身份与焦点，命令只用固定数字容器号和已校验的几何、工作区号。每次读取合成器结果后才通知 Qt。没有对 Agent 暴露写入口。
- 放大保留顶栏和 Dock，记录原始位置和尺寸。先放大再隐藏，恢复后仍可还原到初始位置。黄色按钮先在自己的半透明表面内执行 245 毫秒收起动画，恢复后展开 300 毫秒。红灯关闭过渡为 142 毫秒。独立窗框复用 [WindowBar.qml](../../apps/desktop/qml/WindowBar.qml)，使用渐变、半透明边缘、22 像素圆角和内留边阴影。Sway 实验没有跨应用背景模糊。真正的合成器背景模糊另见 [niri 对照](GLASS-NIRI.md)。
- 所有请求最多等待 2.8 秒。断线时取消 Dock 恢复入口。只有这个无未保存内容的临时只读预览会主动关闭。通用框架不会自动退出普通编辑器。账户和程序身份认证、合成器原子事务与长期崩溃恢复仍需要单独设计。

## 已验证行为

| 1440 × 810 虚拟屏 | 浅色 | 深色 |
| --- | --- | --- |
| 浮窗，含阴影留边 | (266,115) 908 × 580 | (266,115) 908 × 580 |
| 放大后 | (12,48) 1416 × 646 | (12,48) 1416 × 640 |
| 两轮隐藏与恢复 | 放大态、普通态均恢复 | 放大态、普通态均恢复 |
| 第二轮切图后恢复 | 保留另一张照片 | 保留另一张照片 |

测试同步检查合成器的窗口号、位置、尺寸、焦点、可见性和 Qt 状态。另对比原始合成图像中央区域的缩小像素，恢复后要求平均通道差低于 1，隐藏和切图后高于 15。第二轮在隐藏前重新授权，期间不查询，恢复后旧许可仍为 unavailable。关闭后确认桌面位于前台且 Dock 返回原有任务。失效测试分别终止适配器、终止桌面，以及在点击黄灯前暂停适配器，三种场景均无残留的隐藏预览。错误的合成器 PID 和不匹配的 pidfd 不能建立连接。

本次只在独占的单个数字工作区与一个自有预览窗验证。没有覆盖多个隐藏窗口、会话重启、用户手动操作暂存区、运行时换主题或热插拔。焦点校验与执行之间仍可能发生并发变化。禁止将该实验用作通用 IPC 服务。显示器缩放、旧授权失效和双屏标题栏拖动另见 [双屏实验](OUTPUTS.md)。
