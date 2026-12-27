# tandem OS 4.1 预览十三 · 换屏与授权

可以在桌面设置里为本机进程临时开通窗口访问。屏幕重排时，确认卡可能移到指针下方，Qt 窗口的逻辑尺寸却不一定改变。本版在检测到显示配置变化时断开原授权。自有应用及用户选中的文件保持原状，未提交的操作和临时相册会收回。显示器切回来也不会自动重连。

## 日常桌面的改动

- [Qt 屏幕信号与权限收回](../apps/desktop/WindowActions.cpp)覆盖当前屏幕、增减输出、显示区域、方向和像素密度。切换过程中先让恢复提示失效，在下一轮事件处理中重新开放本机选择。旧的异步登录检查结果作废。
- [原生输出监听](../apps/desktop/WaylandOutputs.h)使用 Qt 已连接的 Wayland 显示对象。独立订阅 wl_output 的出现、移除、当前输出模式、缩放和几何事件。只管理自己创建的代理。没有截屏、输入或修改屏幕配置的接口。其他屏幕变化也会保守地关闭现有连接。仅看到重复通告时可能也需要重连。
- 只读连接、待审批和临时相册共用原来的同步撤权逻辑。会话中断后，Agent 不能拿旧回执继续操作。已提交的布局交给本机用户处理。详见[操作说明](AGENT.md)。

### 构建与复测

使用 Debian 13、Qt 5.15 的开发包、qtbase5-private-dev、libwayland-dev 与 libwayland-bin。Qt 平台接口属于私有头文件，应配合目标 Qt 版本构建。构建脚本可通过 TANDEM_OUTPUT_QPA 指定包含 qpa 目录的 QtGui 版本目录，TANDEM_BLUR_INCLUDE 可覆盖 Wayland 开发头目录。自动模式缺少头文件时只使用公开 Qt 信号，无法承诺检测同逻辑尺寸、同整数缓冲区倍率的变化。发布构建显式启用原生监听，缺少必需的头文件将构建失败。已编入监听的程序若不能取得原生显示连接，会禁用日常 Agent 接入。

~~~sh
TANDEM_BUILD_OUTPUT_WATCH=1 bash apps/desktop/build.sh
export TANDEM_MCP_SANDBOX=1
bash apps/desktop/tests/window-actions.sh display
TANDEM_TEST_THEME=dark bash apps/desktop/tests/window-actions.sh display
TANDEM_RESTART_REVIEW=1 TANDEM_RESTART_DISPLAY=1 TANDEM_RESTART_LOCK=1 \
  bash apps/desktop/tests/window-actions.sh layout-restart
bash apps/desktop/tests/window-actions.sh live
bash apps/desktop/tests/window-actions.sh sdk
~~~

完整打包另外启用可选的 TANDEM_BUILD_MENU=1，使用[发布构建所需的 Wayland 协议文件](RELEASE-CHECKS.md)。测试依赖见[验收说明](AGENT-ACCEPTANCE.md)。可将 TANDEM_DESKTOP_DIR 与 ACI_BIN_DIR 一同指向已解开的包目录。测试会在隔离 HOME、独立 D-Bus、无头 Sway 和模拟登录服务中运行，输入来自私有指针。仅使用合成数据。

| 检查 | 结果 |
| --- | --- |
| 确认卡显示时，1440×810 的输出切到 2160×1215、150% 再返回，桌面逻辑尺寸和焦点不变 | 预览十二的连接 4 秒内仍未退出。十三主动断开，迟到的点击没有最大化设置 |
| 只读连接从 150% 切到 200%，桌面逻辑尺寸和整数缓冲倍率都没变 | 旧连接退出，再次授权后才能读取 |
| 选两张样例图并创建相册，再增加一块虚拟屏幕 | 桌面保持焦点，临时相册收回，断开第二屏、重新接入后没有旧回执或相册 |
| 强制结束桌面、重启后按住恢复按钮，换屏再松开 | 原布局记录仍在，允许重新选择 |
| 将登录服务的确认回复延迟到输出模式发生变化之后 | 预览十二仍执行旧选择。十三丢弃迟到的确认，允许本机重新选择，第二次重启不会重复提示 |

## 独立窗管实验

以下能力在源码中的私有合成器运行。没有变更日常登录会话或把合成器 IPC 提供给 Agent。

- [Sway 双屏](../platform/wayland-lab/OUTPUTS.md)使用两个相同 app_id、不同 PID 的 Qt 窗口。扩展了[只读观察器](../platform/wayland-lab/FOCUS.md)对输出及窗口矩形的核对。实测 54 个逻辑像素的 B 版标题栏在 125% 和 150% 下分别约为 68 和 81 个物理像素。
- [niri 焦点](../platform/wayland-lab/NIRI.md)在初始事件中交叉核对活动工作区、全局焦点和活动窗口。只用自有进程，私有锁屏可使未继续查询的旧授权失效。
- [niri 缩放对照](../platform/wayland-lab/NIRI-SCALE.md)保留 150% 时原始越界结果及辅助调整结果。测试程序根据经核对的窗口和输出做居中、缩小及复原。只验证了嵌套的单输出，未接入日常窗管，仍需适配菜单与 Dock 的工作区。
- [双窗口实录](../platform/wayland-lab/UNIFIED.md)使用预览十三的桌面程序和配套的实验适配器，检查标题栏模糊、菜单、Dock、收起与恢复。一次并行启动时适配器报 WouldBlock 并退出，独立新会话重跑成功，未放宽超时或自动补发动作。不能据此承诺日常启动可靠性或硬件帧率。

[安装回退](../platform/session/UPGRADE-CHECK.md) · [总路线图](ROADMAP.md)
