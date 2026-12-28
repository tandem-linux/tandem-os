# 试用分辨率和刷新率

从 SDDM 登录 tandem 独立会话，进入 **设置 → 设备与输出 → 显示模式**。每个接口先列出当前分辨率和刷新率。找到对应显示器，在所需模式旁点 **试用**。不改其他屏幕，也不写入 Sway 配置。

- 看清新画面后点 **保留**，新模式在本次登录内有效。
- 点 **恢复原模式**、按 Esc、关闭面板、切走桌面或锁屏都会取消试用。若暂时看不见画面，请先等待 15 秒。回读到新模式后开始计时，到期请求恢复原模式。
- 如果只显示当前模式，可以点 **重新读取**。可试用项须来自 Sway 上报的模式表，旧模式也必须在表中。当前版本还要求试用后至少有 960 × 600 逻辑像素。无头输出、部分虚拟显示器和自定义时序可能没有可选模式。
- **检测外接屏** 仍用于 DDC 亮度调节。跨屏移动窗口见[跨屏切换与应用窗口](DISPLAY-WINDOWS.md)。

## 范围和保护

[登录设置](../apps/desktop/LoginPreferences.h) 沿用本机活动会话与锁屏检查，试用和保留前都要重新核对。界面只提交本次读取的行号和代次。安装版通过当前用户的 Sway 套接字和固定的 `/usr/bin/swaymsg` 控制输出，不接受自填命令、接口或时序。普通开发窗口没有该入口。

[模式控制](../apps/desktop/DisplayModes.h) 使用独立线程跟踪 15 秒期限，界面停止处理事件也不会延长试用。写入前重读接口、设备标识、原模式、缩放与布局，切换后回读确认。恢复时如设备已断开、套接字已被替换、输出参数被外部更改或无法确认状态，会停止写入。状态读取与模式切换是分开的 IPC 操作，无法保证与外部工具同时操作的原子性。

若合成器失去响应、显示设备故障或桌面进程被强制终止，线程无法保证恢复。专用登录会话的原有启动脚本会在桌面进程结束后退出本次 Sway。模式控制本身不会退出、重启或重载合成器。

## 私有验证

需要普通用户、Sway 与 swaymsg、Qt 6 开发包、Qt Quick Controls、Qt Test、C++17 和 pkg-config。以下命令从源码根目录执行。

```sh
work=$(mktemp -d)
c++ -std=c++17 -fPIC apps/desktop/tests/display-modes.cpp \
  -o "$work/display-modes" $(pkg-config --cflags --libs Qt6Core)
"$work/display-modes"
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
  /usr/lib/qt6/bin/qmltestrunner -input apps/desktop/tests/tst_DisplayModes.qml
```

[原生测试](../apps/desktop/tests/display-modes.cpp) 只控制自己创建的无头 Sway。Sway 1.11 无头输出上报空模式表，测试先核对真实客户端的只读行为，再仅向测试作业提供候选列表。模式写入、回读、拔屏和外部改动均经过该私有 Sway。Qt 6.10.2 实测将第一屏从 1366 × 768、60 Hz 切到 1280 × 720、59.940 Hz，全程不运行界面事件循环，在 15.014 秒时回读到原模式。另验证主动恢复、保留、拒绝旧状态、外部改动不覆盖和拔屏后第二屏不变。

[界面测试](../apps/desktop/tests/tst_DisplayModes.qml) 在 1366 × 768 离屏环境中用模拟后端点击设备页实际入口，核对试用、确认防误触、主动恢复、Esc、离开当前页面和保留。两项测试分开执行，未验证实体显示器、物理断连或 SDDM 登录后的实际切换。
