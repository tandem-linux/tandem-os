# tandem OS 4.1 预览二 · 复验记录

Debian 13 amd64，Wayland，C++/QML 桌面，Rust ACI，Go 许愿网关。包版本为 `4.1.0~preview2-1`，源码从本地 c22f46d 及工作树导出。三段无声实录来自私有 Sway 的真实 1440 × 810 输出，Mesa llvmpipe 软件渲染，24 fps H.264。录制没有改变现有登录服务。此前的 B 版窗框、桌面和文件管理器录像见 [首版记录](PREVIEW-4.1.md)。

| 文件 | 时长 | 重点 |
| --- | ---: | --- |
| qwen-light.mp4 | 22.67 秒 | 本地模型生成清单、勾选、双列改造、启动倒计时及结束通知 |
| qwen-dark.mp4 | 21.96 秒 | 深色主题演示相同流程，改造后再次点选以验证绑定 |
| mcp-approval.mp4 | 18.29 秒 | SDK 宿主申请接入，本机配对，选图，同时分屏和创建临时相册，再次批准后组合撤销 |

前两段通过 Qt 测试驱动输入，使用真实 Qwen3 模型。第三段在没有检查器的普通应用入口运行，使用私有 D-Bus、模拟 login1、Wayland 虚拟指针和官方 MCP Python SDK。宿主按指定任务发起工具调用，用户确认由测试驱动模拟。尚未把对话模型接入控制链。三段均非实体显卡或实机登录录像。

## 如何试用交付包

只解包即可从本机 Wayland 终端试用。下面的命令需要在有桌面运行依赖的机器执行。模型和第三方 Python SDK 都是可选项，安装包不包含模型数据、npm 运行时依赖、任何令牌或预授权。

~~~sh
dpkg-deb -x tandem-os_4.1.0~preview2-1_amd64.deb ./tandem-preview2
cd ./tandem-preview2/opt/tandem
./run.sh --windowed --offline
~~~

离线选项只走默认规则。真实模型演示请按 [模型运行手册](../workers/wish-model/README.md) 准备权重，将 source_dir 设为解包后程序目录下 tools/wish-model 的绝对路径。随后运行带 --check 和 --interactive 的两条命令。此入口单独启动临时配置的测试桌面。中文文稿检索按 [BGE 手册](../workers/semantic/BGE-ZH.md) 另行配置。

日常桌面默认关闭 Agent。按 [宿主指南](AGENT.md) 选配 MCP Python SDK 1.29.0。先运行 `python3 -IB tools/tandem_host.py split-album`，记下转发端的进程号。桌面选择「布局与临时相册」，25 秒内核对号码并允许接入。先打开手记再打开文件，选择 1 至 4 张本机样本图。宿主只得到数量和窗口状态。逐次核对本机预览并决定是否执行和撤销。若要隔离 MCP 桥接，可在启动桌面时设置 TANDEM_MCP_SANDBOX=1，须安装支持用户命名空间的 Bubblewrap。

## 计时与回测

- **模型生成**　Qwen3-0.6B Q4_K_M，CPU 3 线程，受限 JSON 输出。模型决定标题、事项和编辑要求，本机转换器分配 ID、保留原绑定并下发 A2UI。明暗主题各重复 3 次同一旅行清单和编辑操作，6/6 均观察到标题先出现且清单未完成，随后全部可操作。模型已加载，使用 Qt Quick 软件后端，首窗中位数 947 ms，提交到清单可用 2553 ms，编辑提交到完成 1370 ms。计时包括输入和检查开销，未包含录像。只代表该小样本。
- **取消和故障**　真实模型流在显示标题后取消，未完成窗口消失。再次提交后出现不同标识的单一新窗口，并通过勾选与改造。另以四项采购清单验证网关。模拟上游独立验证截断、跨窗口消息和取消回退。真实模型未做全套故障注入。
- **中文检索**　6 篇文档、8 张图片、26 条查询、5 轮。BGE 量化后同义改写首位命中 0/6 → 6/6，原词及相似图标仍各 6/6。130 次查询的中位数 0.397 → 5.805 ms，工作进程峰值常驻内存约 59.4 MiB。未加载图文模型，文字找图 0/8。Qwen3 与 BGE 均核对了固定的公开镜像归档和文件摘要，未独立比对 Hugging Face 源站权重。
- **配对和撤权**　签入前无 MCP 响应。检查拒绝、原进程退出但连接描述符仍在、25 秒未配对、60 秒无人申请、撤权、锁屏与失焦。转发进程号和内核 pidfd 无法证明软件发布者身份，可信账户仍是前提。桌面仅保存最近一次且不超过 60 秒的撤销回执。应用或用户改变状态时可能提前作废。
- **文件恢复**　自建临时样本的多对象事件日志经过 16 个进程中断场景及 64 次连续改名、逆序撤销。监督进程保留工作目录句柄。未开放日常文件写权限，尚未验证跨整机重启、断电及长期审计。
- **窗口和打包**　私有无头 Sway 的独立 Qt 窗口使用只读焦点观察器验证授权、失焦、同名进程和重新绑定。niri 只跑过离线协议用例。Debian 和便携包已各自解包，对照二进制、QML、模型脚本和运行库。解包的 Debian 程序通过 SDK、真实模型清单、临时启动和正常退出。便携程序通过分屏、相册和组合撤销。交付目录保留可直接解包的 Debian 文件，避免重复存储相同运行库。

## 源码验证入口

在主仓根目录执行。真实模型复验需要先按模型手册准备运行时。录屏路径必须是新文件。测试使用私有 Wayland、授权测试服务和临时数据。

~~~bash
services/file-actions/test.sh
node workers/wish-model/frames.test.mjs
platform/wayland-lab/check.sh --gtk --pixels --focus
TANDEM_MCP_SANDBOX=1 TANDEM_TEST_IDLE=1 apps/desktop/tests/window-actions.sh live
TANDEM_MCP_SANDBOX=1 apps/desktop/tests/window-actions.sh sdk
TANDEM_MCP_SANDBOX=1 apps/desktop/tests/window-actions.sh album
TANDEM_MCP_SANDBOX=1 SDK_MOVIE="$PWD/mcp-approval.mp4" apps/desktop/tests/window-actions.sh sdk
TANDEM_TEST_CANCEL_FIRST=1 python3 -IB workers/wish-model/replay.py --runtime "$runtime" --theme light
scripts/review-wayland.sh light /tmp/tandem-review "$runtime"
scripts/review-wayland.sh dark /tmp/tandem-review "$runtime"
~~~

当前安装包提供桌面和可选会话。实体 GPU、设备、登录、跨进程玻璃、真实外部宿主、完整 Shortcuts 图形构建、远端 CI 及正式发布仍待验，详见 [12 项清单](ROADMAP.md)。
