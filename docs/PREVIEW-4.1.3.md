# tandem OS 4.1 预览三

本版可以在桌面输入中文，让本机助手给出一个具体操作。当前只支持四件事，查看自有窗口、文件与手记分屏、将已选照片展示为临时相册、一次完成分屏和相册。程序目标是 Debian 13 amd64 Wayland，使用 C++ / Qt Quick、Rust ACI、官方 MCP Python SDK 与可选的本机 Qwen3。默认不启动助手，不提供任意程序控制。

## 先看录像

交付目录有 assistant-light.mp4 和 assistant-dark.mp4，分别长 32.58 秒和 33.46 秒，均为 1440 × 810 的 H.264 文件，保留窗口动画。点开任一段可以看到完整过程。

1. 在普通桌面打开手记和文件，选择两张本机样本图。
2. 顶栏打开助手，点例句填入「把文件和手记左右分屏，用选中的照片做一个临时相册」，再点「分析」。这一步实际启动 Qwen3。没有手工填入模型结果。
3. 用户允许本次进程接入。MCP SDK 只发现 get_context 和 request_album 两个动作，后者必须同时分屏。核对照片后点击「分屏并固定」。
4. 文件在左，手记在右。临时相册切到第二张。点击桌面「撤销」，两窗恢复自由布局，照片卡移除。宿主复读状态，结束本次连接。

录像取自解包后的 Debian 程序，使用隔离的无头 Sway、虚拟指针、测试 login1 与软件图形渲染。两次分别捕获 630、633 张实际输出，视频以每秒 24 帧封装，渲染慢时可重复画面。文件已经完整解码并抽查第二张照片和恢复画面。桌面没有启用检查器。测试用的 Python 启动脚本只复制宿主公开事件用于断言，用户输入、路径、回执和授权令牌不写进事件。不能把这个结果视为实体 GPU 性能、真实密码解锁或真人操作验收。

## 解包运行

可先用普通用户在空目录验证，无须改动登录管理器。需要可用的本机 Wayland 图形会话和相应依赖。助手使用的模型、Node、Python SDK 不在程序包中。普通桌面可单独运行。

~~~sh
sha256sum -c SHA256SUMS.txt
dpkg-deb -x tandem-os_4.1.0~preview3-1_amd64.deb preview3
cd preview3/opt/tandem
QT_QPA_PLATFORM=wayland ./run.sh --windowed
~~~

使用助手时，按同目录 AGENT.md 的「本机中文助手」准备可信运行时，先执行 `./tools/local-assistant --check`，再执行 `./tools/local-assistant`。顶栏「助手」或 Ctrl+Shift+K 打开输入框。关闭面板即取消未授权请求。已应用的操作保留最近一次、最长 60 秒的撤销能力。手动调整窗口或断开连接会令撤销凭据失效。若要恢复，先点「撤销」。仅停止连接时临时相册消失，已调整布局可以保留。

## 验收范围

| 检查 | 结果和边界 |
| --- | --- |
| 中文请求 | 4 个桌面例句通过，9 个改写通过 8 个，另 15 个不支持的请求全部拒绝。其中 13 个由输入检查拦截，2 个启动了模型。没有执行错误动作。「把手记和文件平铺开来」被拒绝。部分例句也出现在提示词里，结果用于回归，不代表开放式对话能力 |
| 推理耗时 | 本轮实际启动模型的 15 次请求，从哈希检查到隔离进程退出中位数 4045 毫秒。包含模型加载，不含 SDK 启动、授权与桌面渲染。测试期间共享 CPU，不可与上版已经预热的清单首帧直接比较 |
| 安全 | 推理、MCP 分别隔离。模型异常输出、损坏权重、输入过长和任务不匹配均拒绝。锁屏打断分析、取消配对、同账户其他进程抢先连接均未能取得窗口权限。4 种本机模式经 Qt 操作测试，Rust 8 项单测通过。受信任宿主、管理器、Qt 进程未整体沙盒化 |
| 文件事务 | 9 组内核测试和 136 次独立进程调用覆盖正向、撤销、中断、重复提交、撤权、同名替换和日志损坏。仅操作临时样本。不能抵御已控制同一账户密钥的对手和旧快照回放。未开放日常 MCP 文件写入，未测试断电或机器重启 |
| 文件检索 | 颜色和空间分布使用已有 8 × 8 RGB 签名。8 组生成图回归和项目两张壁纸通过，同批样本用于调整阈值。抽象场景找图仍是 0/8。未引入新的视觉语义模型 |
| 设备 | 诊断测试 12 项通过。私有双屏第二屏从 2 倍调到 1 倍再恢复，观测到多屏、配置变化和恢复 3 项。登录、锁屏、睡眠和唤醒四项实体证据仍缺失 |
| 构建 | 完整桌面包和便携包解包后对比程序、QML、模型辅助脚本及 Qt 校验表，通过只读选区、私有 D-Bus 和 UDS、跨仓版本核对。本轮提供 Debian 包、源码、实录和验收记录。未在实体系统安装，没有发布到远程仓库 |

首次高负载录制启动时的画面仍黑，测试提前点击导致手记未打开，助手报告前提不足，没有执行。另一次配对测试在返回原工作区后超时。测试现在等到实际画面可见，预留了桌面防误触时间。权限时限和二次确认保留。最终结果见交付目录 checks.json。

## 源码复验

在源码根目录先按 README.md 准备构建环境并完成 `./build.sh --agent`。文件事务测试还需要 libssl-dev、Python 3。低层 Rust 单测在 services/window-actions 下运行。模型测试需先配好 AGENT.md 的三个环境变量。图形测试使用私有无头 Wayland、grim 和虚拟指针，录制还需 ffmpeg。运行桌面测试的 Python 解释器须安装 mcp 1.29.0，必要时先激活相应虚拟环境。

~~~sh
(cd services/window-actions && cargo test --locked)
services/file-actions/test.sh
python3 -IB workers/semantic/test_visual.py
python3 -IB services/indexd/service_test.py
python3 -IB apps/desktop/tests/local-isolation.py
python3 -IB apps/desktop/tests/local-requests.py
apps/desktop/tests/window-actions.sh local
TANDEM_MCP_SANDBOX=1 TANDEM_TEST_IDLE=1 apps/desktop/tests/window-actions.sh live
TANDEM_MCP_SANDBOX=1 apps/desktop/tests/window-actions.sh sdk
TANDEM_MCP_SANDBOX=1 apps/desktop/tests/window-actions.sh album
LOCAL_MOVIE="$PWD/light.mp4" apps/desktop/tests/window-actions.sh local
TANDEM_TEST_THEME=dark LOCAL_MOVIE="$PWD/dark.mp4" apps/desktop/tests/window-actions.sh local
platform/diagnostics/headless.sh --sequence
~~~

Debian 包封装后，源码实验另在无头 Sway 内启动了真实 niri v26.04，已核对自有窗口的平铺与浮动状态、错误身份拒绝和进程退出。详见 [niri 复验](../platform/wayland-lab/NIRI.md)。包内路线图是封装时快照，源码版包含这次追加验证，发布程序不依赖 niri。

完整路线见 [ROADMAP.md](ROADMAP.md)。原 Rust 窗管的项目身份仍不确定。当前实际运行的是 Sway 测试会话中的自有桌面窗口，未接管第三方应用。独立进程的 Wayland 验证、外部宿主、实体设备和发布限制分别见 [独立窗口](../platform/wayland-lab/ACCEPTANCE.md)、[Agent](AGENT.md)、[诊断](../platform/diagnostics/ACCEPTANCE.md) 和 [跨仓检查](RELEASE-CHECKS.md)。
