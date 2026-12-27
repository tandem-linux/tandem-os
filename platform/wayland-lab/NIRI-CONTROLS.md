# 自有窗口的最大化、还原和最小化

## 实测结论

在 Bubblewrap 私有环境中，外层为单输出无头 Sway，内层为 niri 26.04 Winit。两个后端都只运行本次测试创建的 Qt 5.15 客户端。对照组直接连接外层 Sway，另外两组连接全新的内层 niri。

| 后端与初始布局 | 初始位置和尺寸 | 绿灯最大化后 | 还原后 | 黄灯最小化后 |
| --- | --- | --- | --- | --- |
| Sway 浮动 | (305,193) 670×414 | 保持原位和尺寸 | 仍为原浮动窗口 | 仍有焦点且可见 |
| niri 浮动 | (305,193) 670×414 | (0,0) 1280×800，进入平铺布局 | (305,193) 670×414，再次浮动 | 仍有焦点且可见 |
| niri 平铺 | (0,0) 670×800 | (0,0) 1280×800，保持平铺 | (0,0) 670×800，保持平铺 | 仍有焦点且可见 |

两组 niri 均确认收到 Qt 发出的 `set_maximized`，并观察到 Qt 从 Windowed 变为 Maximized。再次点击绿灯，客户端发出 `unset_maximized`。恢复后 Qt 回到 Windowed，窗口 ID、工作区、原始位置、尺寸与浮动状态一致。原生 `MaximizeWindowToEdges` 在同一窗口上切换两次，得到与 xdg 请求相同的最大化和恢复结果。实验关闭了边框与间隙，只有一个 1280×800 输出。本次没有发送全屏请求。

Sway 上的同一浮动窗口发出最大化请求后，合成器几何和 Qt 窗口状态均未改变。随后调用 `showNormal()` 没有发送冗余的还原请求。

三个场景均发出 `set_minimized`，稳定观测时标题栏仍在真实合成帧中可见，窗口仍被聚焦，位置和尺寸未改，Qt 报告 Windowed。接着点击窗口中央的“恢复窗口”调用 `showNormal()`，未观察到新的最大化、最小化或全屏相关 xdg 请求。此处没有发生实际隐藏，因而不能声称测试过从最小化状态恢复。

## 如何复验

按 [NIRI.md](NIRI.md) 准备普通用户、Bubblewrap、可执行内存盘、Qt 5.15、C++17、Sway、niri 26.04 和 Mesa。另需 grim 和 Python 的 Pillow。使用解包依赖时可设置同文档的 SWAY_LAB_PREFIX、NIRI_LAB_LIBS、TANDEM_QT_RUNTIME。

~~~sh
cd platform/wayland-lab
export NIRI_LAB_BINARY="$(command -v niri)"
./check-niri-controls.sh
~~~

[启动器](check-niri-controls.sh) 在内存盘构建原有 Qt 测试客户端，进入独立的用户、进程、网络、挂载命名空间。没有挂载宿主显示套接字、主目录或登录会话。外层关闭 Xwayland，内层关闭 xwayland-satellite。仅在私有合成器上创建测试指针。退出时临时日志和原始帧均不保留。

[测试驱动](niri-controls.py) 通过实际点击 [Controls.qml](Controls.qml) 中继承的公共标题栏发送请求。核对客户端 Wayland 轨迹、Qt 状态信号、Qt 绘制尺寸、合成器聚焦窗口几何与外层真实渲染帧。首个观测在点击后约 0.8 秒进行。部分 niri 平铺窗口缺少位置字段，测试用关闭按钮的红色轮廓定位，允许 1 像素取整差异。悬停图案会遮住圆心，单个像素不足以判断窗口是否隐藏。

原生切换仅在私有 niri 中执行。测试固定了自有子进程 pidfd 和 app_id，并检查 niri 套接字对端 PID 与 UID。每次操作前核对原窗口、工作区及焦点，再把绑定的窗口 ID 写入固定的 MaximizeWindowToEdges 请求。脚本不接受要控制的窗口 ID、命令或 IPC 路径，没有将原生请求转交 Agent 或日常桌面。独立的只读焦点检查保持原样。

## 源码依据和边界

- niri v26.04 的 src/handlers/xdg_shell.rs 第 409、491 行分别处理最大化和取消最大化。src/layout/workspace.rs 第 1323 行附近会记录窗口是否应恢复为浮动。
- src/input/mod.rs 第 1644–1658 行区分 MaximizeColumn 与 MaximizeWindowToEdges。这里比较的是针对具体窗口的后者。
- src/niri.rs 第 2261 行仅向 xdg 客户端声明 Fullscreen 和 Maximize。锁定的 Smithay 源码 src/wayland/shell/xdg/mod.rs 第 1137 行为默认空的 minimize_request，niri 没有提供对应的最小化处理。标准 xdg-shell 也没有通用的 unset_minimized 请求。

实验没有验证其他合成器、物理显示器或完整桌面任务栏。要对用户显示“已最小化”，仍需能证明窗口已实际隐藏的后端和真实的恢复路径。
