# tandem OS 4.1 预览十六 · 助手断开之后

## 把窗口交还给用户

用[日常接入](AGENT.md)配对一个能申请临时相册和布局调整的客户端。打开文件和手记，在文件里选两张测试照片。批准创建临时相册、文件在左和手记在右的请求。

1. 在顶部停止助手。临时相册撤下，助手失去权限。两个窗口仍保持左右分屏。
2. 打开「窗口 → 恢复助手调整前的布局…」。卡片显示即将恢复的应用和目标布局。打开菜单和卡片都不会改变布局。
3. 浅色录像选择「恢复布局」，两扇窗口回到自由布局。深色录像选择「保留当前」，窗口仍并排。两个主题都可以任选其一。选完后重启，桌面不再询问。
4. 先手动改动目标窗口，即使把它再挪回来，旧恢复点也不能覆盖后来的操作。超过 24 小时、更换虚拟桌面或记录已替换时也会拒绝。最多保留最近一次布局变更。只建相册不会替换旧布局。

卡片和[菜单](../apps/desktop/qml/DesktopMenu.qml)复用[本机恢复组件](../apps/desktop/qml/LayoutRestore.qml)。提交前重新核对当前登录会话、已保存的原始记录和目标窗口状态。用户可以恢复的是窗口模式。文件内容、选图和 Agent 连接不会随之恢复。此操作不向 MCP 开放。

## 三个故障如何复现

| 操作 | 修复前 | 修复后 |
| --- | --- | --- |
| 建立临时相册，切走再返回 | 预览十五的旧客户端仍连接，临时相册仍显示 | 更换虚拟桌面时先终止日常授权。返回原桌面后，旧回执在新连接里也无效。只读客户端同样退出 |
| 登录服务暂不回复，在本机点恢复，按 Ctrl+Alt+L，机器缺少锁屏程序，再让登录服务回复 | 首次构建提前返回，旧回复仍改变了布局 | 快捷键统一进入系统锁屏流程，等待中的确认失效，原分屏和本机选择保留。未安装锁屏程序时设备仍然没有锁定 |
| 样本连续改名 64 次，撤销 63 次，最后一次撤销的意图落盘后中断 | 重启能查到待撤销记录，但无法为新请求预留位置 | 确认文件未移动后，中止的撤销另计。重新批准后可恢复两份原件。累计 128 次中止撤销会停止新写入，保留历史，需人工处置 |

第三项是[临时文件事务测试](../services/file-actions/README.md)。以真实临时文件复验，含 30 秒授权到期、并发抢锁和外部终止。没有启用日常 MCP 文件改写。桌面进程终止测试也不等于对整机掉电和磁盘故障的验收。

## 连接和撤销

Rust 窗口提供方在给出选项及执行写请求前复用权限检查。即使能读到旧回执，丢失写权限后也不能据此提出撤销。Python 宿主在撤销前重新发现工具，核对版本、权限、焦点、照片数量和布局。用户接管、服务忙或可用工具变化时停止。

临时工作区启动默认只提供读取。显式传入 --allow-layout 后才启用布局请求。临时模式不持久化恢复点，切换桌面时使旧请求失效。上面的断开客户端行为针对日常桌面连接。只控制 tandem 自有应用。实验窗管的约束见[协议核对](../platform/wayland-lab/AGENT-PROTOCOLS.md)。

## 复验

使用 Debian 13、未占用的私有 Wayland 测试环境、Sway、grim、测试 D-Bus 及[沙盒依赖](../apps/desktop/MCP-SANDBOX.md)。从源码根目录运行。用 TANDEM_DESKTOP_DIR 指向解开的 opt/tandem，并将 ACI_BIN_DIR 指向同一目录。使用软件 OpenGL 录屏还需 ffmpeg。TANDEM_RESTART_MOVIE 设置为未使用的 MP4 绝对路径，CAPTURE_DIR 设置为独立的截图目录。

~~~sh
bash apps/desktop/tests/session-layout.sh
bash apps/desktop/tests/album-grant.sh
python3 -IB apps/desktop/tests/host-options.py
TANDEM_TEST_SPACE_REVOKE=1 bash apps/desktop/tests/window-actions.sh album
TANDEM_CURRENT_REVIEW=1 TANDEM_RESTART_INTENT=1 TANDEM_RESTART_LOCK=1 bash apps/desktop/tests/window-actions.sh layout-restart
TANDEM_RESTART_REPEAT=1 TANDEM_RESTART_INTENT=1 TANDEM_RESTART_REVIEW=1 TANDEM_RESTART_DISPLAY=1 bash apps/desktop/tests/window-actions.sh layout-restart
TANDEM_CURRENT_REVIEW=1 TANDEM_RESTART_CHOICE=edit bash apps/desktop/tests/window-actions.sh layout-restart
TANDEM_CURRENT_REVIEW=1 TANDEM_RESTART_GL=1 TANDEM_TEST_THEME=light TANDEM_RESTART_CHOICE=restore bash apps/desktop/tests/window-actions.sh layout-restart
TANDEM_CURRENT_REVIEW=1 TANDEM_RESTART_GL=1 TANDEM_TEST_THEME=dark TANDEM_RESTART_CHOICE=keep bash apps/desktop/tests/window-actions.sh layout-restart
TANDEM_TEST_GRANT_TIMEOUT=1 bash services/file-actions/test.sh
~~~

两段实录由测试客户端通过 MCP 发送请求，使用包内 Qt、Rust ACI、窗口提供方和模拟登录服务。样本来自内置壁纸。重启检查在录屏结束后另行执行。录屏不涉及模型决策或实体显卡。对照[预览十五的本机对话](PREVIEW-4.1.15.md)、[打包检查](RELEASE-CHECKS.md)和[私有升级回退](../platform/session/UPGRADE-CHECK.md)。

### 录像与独立测试

| 录像 | 时长 | 看分屏 | 停止接入 | 打开窗口菜单 | 核对卡片 | 查看结果 |
| --- | --- | --- | --- | --- | --- | --- |
| 浅色恢复 | 25.125 秒 | 12.5 秒 | 15.3 秒 | 17.4 秒 | 20.1 秒 | 23.2 秒 |
| 深色保留 | 25.500 秒 | 12.5 秒 | 15.3 秒 | 17.4 秒 | 20.6 秒 | 23.7 秒 |

两段 MP4 均为 1440 × 810、H.264、无声，已完整解码。编码帧率 24 fps，浅色 603 帧、深色 612 帧。录制期间实际抓到 532 和 536 个画面，编码可能重复帧。该数值不能用于推断物理显卡帧率。每段另取五张 Wayland 原始截图，与各截图时间点之后 0.16 秒的视频画面逐项比对，十次 SSIM 均超过 0.996。此检查只校验原图与录像时间点是否对应。

Rust 窗口提供方 12 项单元测试通过。外部 Python SDK 的状态查询、分屏相册、拒绝和用户接管通过。独立 ACI、客户端与包内程序的跨仓检查共 31 项通过，包括 D-Bus 激活、UDS、MCP 和 Qt 只读选区。Shortcuts 图形依赖、完整界面构建和图形验收仍在等待。未发布到外部仓库。

另用安装包运行以下对话检查。本机 Qwen3 拒绝不支持的请求前没有发起配对。另一进程持有模型锁时手动重试前也没有连接。解除占用后，查询只读窗口、当前焦点和布局通过。组合操作仅向宿主公开 get_context 和 request_album。审批后文件靠左、手记靠右、临时相册可见，本机撤销后两窗均恢复自由布局，相册消失。

~~~sh
TANDEM_TEST_DIALOG=1 TANDEM_TEST_MODEL_BUSY=1 bash apps/desktop/tests/window-actions.sh local
~~~
