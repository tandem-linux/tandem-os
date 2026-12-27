# tandem OS 4.1 预览版 · 复验记录

这是首版历史记录。预览二起增加进程配对和真实模型复验，当前步骤见 [预览二](PREVIEW-4.1.2.md) 和 [Agent 指南](AGENT.md)。

本轮产物是 Debian 13 amd64 原生桌面、可选 Sway 会话和自有应用。安装包版本为 `4.1.0~preview1-1`。主仓从 `c22f46d` 加上本地工作树改动导出，版本号用于区分之前的 4.0 包。完整范围、限制和仍需实测的工作见 [路线图](ROADMAP.md)。

## 看实录

| 文件 | 操作 | 采集 |
| --- | --- | --- |
| windows-light.mp4 | 设置、拖动、平铺、最小化、文管预览、最近使用、许愿与分屏 | 1440 × 810，33.21 秒，740 次采样 |
| windows-dark.mp4 | 同一流程的深色主题 | 1440 × 810，33.42 秒，709 次采样 |
| agent-album.mp4 | 当前会话授权、改选失效、两张图片临时卡片、组合分屏与撤销、同名替换保护 | 1440 × 810，24.50 秒，555 次采样 |

三段均由真实 Qt 程序在新建的无头 Wayland 输出上录制，Mesa llvmpipe 执行 OpenGL。帧按实际采集时间写入 24 fps H.264，无音轨。前两段以应用检查器定位，使用虚拟指针和键盘事件驱动。第三段使用普通桌面入口、私有 D-Bus、模拟的本机登录状态和真实 ACI/MCP。它通过协议测试客户端发出请求，没有调用对话模型。展示时间分组的静态截图使用 12 个本地样本，在隔离测试配置中设置了昨天和本周的使用时间。

## 启动和授权

解开便携包进入其目录，在本地 Wayland 会话运行 `./run.sh --windowed --offline`。在设置里手动开启权限。需要隔离 MCP 子进程时，在安装 Bubblewrap 且允许用户命名空间的机器上用 `TANDEM_MCP_SANDBOX=1 ./run.sh --windowed --offline` 启动。普通桌面默认没有授权。检查器和 --fresh 不提供当前桌面的连接。离线开关只约束桌面中的部分联网功能。

使用已有 MCP 宿主的 stdio 配置，启动解包目录下的 `tools/tandem-agent --current`。同账户的首个连接可以在本机开启后的 60 秒内接入。切出整个桌面会撤权，须先准备好宿主。接入时保持桌面前台。绝不把本机 Shell、任意指针输入或完整磁盘授权给模型。只读和普通布局权限均不提供临时相册。

选择「布局与临时相册」后同时打开手记和文件，将文件留在前台，选中两张本机图片。通过 `get_context` 获取当前 revision。调用 `request_album`，输入仅需 revision 和可选的 `split_notes: true`。确认后复读，检查左、右布局与 album_visible。用结果中的新 revision 和 receipt 调用 `request_undo`，本机确认后再读一次。撤销只适用于最近一次未被用户修改的操作，时限最长 60 秒。停止权限会移除临时相册，保留已确认的布局。

## 真实执行过的检查

- C++17 桌面和 Rust 组件构建通过，Rust 四项单测、Clippy 和格式检查通过。独立 Wayland 实验覆盖两个 Qt 进程、GTK 对照、装饰切换、1×／2× 和分屏。
- 明暗标题栏及窄窗回归通过。真实磁盘临时目录覆盖最近使用、星标、标签、预览、双栏、拖放、重命名、还原与搜索。桌面、小组件和许愿卡片回归通过。
- 连接模式覆盖只读、逐次本机确认、取消、策略降权、断连、锁屏和未更新 LockedHint 时切走焦点。相册覆盖拒绝注入路径、重选、替换、透明像素、去除元数据、单独撤销及组合撤销。
- Bubblewrap 下的 MCP 桥接验证了匿名只读授权、网络和主目录隔离、资源上限及回收。独立的重命名试验覆盖八个中断点或恢复冲突，只操作自建临时样本。
- 本地 A2UI 规则与模拟事件流覆盖双列、计时器、勾选保留、跨窗拒绝、截断和取消。Wi-Fi、蓝牙和 DDC/CI 使用模拟服务及测试设备数据。
- 解开 .deb 与便携包，对照工作树二进制和 QML，校验 Qt 运行时。解包的 .deb 程序在沙盒模式下通过临时相册和同时分屏撤销。便携包两次首次查询分别用时 2.07 秒和 1.82 秒，包含进程启动，不含模型和人工确认。
- 未更改宿主登录服务或启动项，未发布 GitHub 远端。缺少实体机、真实模型和 GPUI 完整依赖，未据此宣称整机、生成质量、物理 GPU 性能或 Shortcuts 图形版通过。

## 源码复验入口

先按根目录 README 安装依赖并构建。部分图形和沙盒测试需要 Sway、Qt Wayland、私有总线、grim、Bubblewrap 和允许非特权命名空间的测试环境。所有指令从主仓根目录执行。

~~~sh
apps/desktop/tests/album-grant.sh
apps/desktop/tests/system.sh
apps/desktop/tests/window-actions.sh launcher
TANDEM_MCP_SANDBOX=1 apps/desktop/tests/window-actions.sh live
TANDEM_MCP_SANDBOX=1 apps/desktop/tests/window-actions.sh album
services/file-actions/test.sh
platform/wayland-lab/check.sh --gtk --pixels
scripts/review-wayland.sh light /tmp/review-light
scripts/review-wayland.sh dark /tmp/review-dark
~~~

文管的 `tests/files.py dark --history`、`tests/window-frame.py light` 和 `tests/wish-replay.py --theme dark` 等测试从 apps/desktop 目录在独立 Wayland 测试桌面运行。真实模型与硬件另见 [语义检索](../apps/desktop/SEMANTIC.md)、[模型网关](../apps/desktop/WISH-GATEWAY.md)、[设备诊断](../platform/diagnostics/README.md)。
