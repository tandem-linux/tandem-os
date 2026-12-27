# tandem OS 4.1 预览十 · 桌面重启后恢复布局

## 怎样看这两段录像

浅色版选择「恢复布局」。文件和手记回到分屏前的自由窗口，文件仍在最前。深色版选择「保留当前」，两窗保持左右分屏。两次都使用安装包解出的程序和临时目录中的两张壁纸副本。

1. 在设置里核对本次 Agent，批准连接。打开手记和文件，选中两张照片。测试客户端通过 MCP 请求把照片放到临时相册，并让文件居左、手记居右。
2. 看到照片预览后再确认。分屏完成，右下角出现临时相册。测试程序对这个桌面进程发出 SIGKILL。进程重启期间会短暂露出空白的 Wayland 背景。
3. 再次启动时，窗口还在原位，照片卡片已经消失。顶部卡片说明助手已断开，展示恢复目标。只有本机用户能决定如何排列窗口。录像在选择生效后结束。
4. 回测会再强制结束桌面一次。重新启动不应重复提示。重新授权另一条连接，读取两窗布局，核对旧撤销、相册与选区全部失效。

录像为隔离 Sway 上的真实 Qt 画面。指针和 MCP 客户端由[回测程序](../apps/desktop/tests/layout-restart.py)驱动。使用模拟 login1 和软件 OpenGL。H.264 输出每秒 24 帧，包含重复帧。真实 Qwen3 的自然语言分屏、相册、撤销与画室编辑另行测试。

一次并发回测发现 MCP 进程退出时管道还有未读字节。原断言未保存内容，无法事后认定其类型。[Rust 服务端](../services/aci/crates/aci-mcp/src/main.rs)在授权变化后可能发送无载荷的 notifications/tools/list_changed。回测现在对响应间及退出前的附加消息逐条解析，只允许这个无载荷的通知。额外结果、请求编号、非空参数或异常 JSON 都会使验收失败。连接必须关闭，还要检查下一次会话必须重新授权。

## 恢复范围

- [SessionLayout.h](../apps/desktop/SessionLayout.h) 将新会话和最近一笔布局变更随 desktop.ini 一起原子保存。只覆盖自有的文件、手记、设置和画室窗口，一次一至两窗。允许自由、左半屏、右半屏和最大化。
- 新增的 agentLayoutRecoveryV1 记录只含版本、时间、桌面编号、应用和前后模式、冲突校验值。里面没有路径、标题、原图、正文、MCP 回执或凭据。原会话和手记照常使用各自的配置项。校验值检测误改，无法阻止持有同一账号的程序重放整份历史配置。
- 即时撤销仍限 60 秒。布局恢复点按本机时钟保留最多 24 小时。选任一项都会清除记录，关闭原操作的撤销提示也会放弃该笔恢复。只创建相册、已有分屏时重复建相册都不应清掉较早的有效布局。
- [启动卡片](../apps/desktop/qml/LayoutRestore.qml) 不向模型开放。修改目标窗口、切换桌面、手动接管或记录冲突会使旧决定无法应用。锁定或未通过本机会话复核时不能执行。这里没有恢复文件、撤销第三方窗口、掉电恢复或解锁验证。
- 候选版曾出现点击卡片时手记抢焦点的情况。修正 [Main.qml](../apps/desktop/qml/Main.qml) 的按下事件处理后，新增检查点击前后的活动窗口和堆叠顺序。另一次模拟锁定时，隐藏的卡片虽然不再执行恢复，迟到的点击仍会落到下层窗口。现在 [SystemServices.h](../apps/desktop/SystemServices.h) 区分锁定提示和锁屏程序的就绪信号。[桌面事件过滤器](../apps/desktop/main.cpp) 在收到锁定提示、请求锁屏或确认锁屏时拦截新指针按下与滚轮。这个防护不代替合成器锁屏。

## 复验

在 Debian 13 amd64 上，从解压出的 tandem-os 主仓运行。将 deb 放在该目录的上一级。依赖见[预览九](PREVIEW-4.1.9.md)与[沙盒](../apps/desktop/MCP-SANDBOX.md)。私有会话另需可运行的无头 Sway、grim、D-Bus、bubblewrap、Qt 5 开发头与可用的用户命名空间。录制需要 FFmpeg 和软件 OpenGL。默认录制脚本不读取日常用户目录。

~~~sh
work="$(mktemp -d)"
dpkg-deb -x ../tandem-os_4.1.0~preview10-1_amd64.deb "$work"
export TANDEM_DESKTOP_DIR="$work/opt/tandem" TANDEM_MCP_SANDBOX=1
export ACI_BIN_DIR="$TANDEM_DESKTOP_DIR"
bash apps/desktop/tests/session-layout.sh
testcase=apps/desktop/tests/window-actions.sh
TANDEM_RESTART_GL=1 TANDEM_RESTART_DEBUG=1 CAPTURE_DIR="$work/light" \
  TANDEM_TEST_THEME=light TANDEM_RESTART_CHOICE=restore \
  TANDEM_RESTART_MOVIE="$work/light.mp4" bash "$testcase" layout-restart
TANDEM_RESTART_GL=1 TANDEM_RESTART_DEBUG=1 CAPTURE_DIR="$work/dark" \
  TANDEM_TEST_THEME=dark TANDEM_RESTART_CHOICE=keep \
  TANDEM_RESTART_MOVIE="$work/dark.mp4" bash "$testcase" layout-restart
TANDEM_RESTART_CHOICE=edit bash "$testcase" layout-restart
TANDEM_RESTART_LOCK=1 bash "$testcase" layout-restart
TANDEM_RESTART_REPEAT=1 bash "$testcase" layout-restart
bash "$testcase" album
bash "$testcase" lock-shortcut
~~~

若要自己编译，先按[独立窗口的构建说明](../platform/wayland-lab/UNIFIED.md)准备协议文件，执行 TANDEM_BUILD_MENU=1 bash apps/desktop/build.sh。源码和 deb 都没有打包模型权重。按[本机助手](AGENT.md)准备 Qwen3、Node 和离线 MCP SDK 后，可再执行以下检查。

~~~sh
"$TANDEM_DESKTOP_DIR/tools/local-assistant" --studio --check
TANDEM_TEST_STUDIO=1 bash apps/desktop/tests/window-actions.sh local
~~~

完整状态见[十二项进度](ROADMAP.md)。另见[发布检查](RELEASE-CHECKS.md)、[隔离升降级](../platform/session/UPGRADE-CHECK.md)、[订阅](RSS-CHECK.md)及[天气](WEATHER-CHECK.md)。
