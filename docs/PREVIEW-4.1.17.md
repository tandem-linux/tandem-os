# tandem OS 4.1 预览十七 · 登录验证与双屏拖放

## 哪些改动进入了日常桌面

[登录检查](../apps/desktop/SystemServices.h)和[本机助手](AGENT.md)进入了本版安装包。[跨屏平铺](../platform/wayland-lab/OUTPUTS.md)保留在独立 Wayland 实验目录，仅管理实验启动的两扇自有 Qt 窗口。未改系统默认快捷键，未赋予助手控制任意窗口的能力。

| 验收场景 | 观察结果 |
| --- | --- |
| 用模拟登录服务返回本地、活跃、未锁定的 Wayland 欢迎界面 | 预览十六仍发出授权。本版拒绝欢迎界面、独立锁屏、未完成登录、未知、缺失及类型错误的会话类别 |
| 在等待用户批准时仅改变会话类别 | 原请求失效，切回后需要重新配对。其他三种已完成登录的用户类别分别经过新的只读授权 |
| 恢复窗口时模拟登录界面切换，不发变更通知 | 确认前重新查询登录服务，拒绝旧点击。锁屏请求期间延迟返回的确认也不改变窗口 |
| 切换虚拟桌面 | 临时相册被撤下，旧撤销失效，只读连接同样结束 |
| 已经组合分屏和相册，随后退出或强行结束桌面 | 在浅色中主动停止后本机选择恢复，在深色中结束进程后重启选择保留。第二次重启不再询问。两套主题均不恢复原有授权 |

会话类别必须是字符串，且属于 user、user-light、user-early、user-early-light。还要满足原有的本地、活跃、未锁定和 Wayland 条件。类别缺失时保留主动锁屏入口。以上使用私有 D-Bus 和模拟 login1，不能据此判定实体设备安全解锁或休眠流程已经通过。

## 怎么看两段录像

左边显示海岸，右边显示雪峰。每扇窗口由一个 Qt 进程绘制。录制时先直接拖标题栏。虽然 Qt 发出了移动请求，Sway 1.10.1 没有移动平铺窗口。随后按住 Super 和鼠标左键，拖到另一扇窗口中央交换，再换回。把海岸拖到右屏左边缘，两窗并排，标题栏从 54 收到 50 个逻辑像素。拖回左屏后恢复到 54。最后用标题栏菜单进入和退出全屏。

左屏为 1×，右屏为 2×。测试核对真实窗口树、设备倍率、标题栏和照片区域。每次拖放后验证旧授权失效。即使另一个进程用了相同应用标识，也不能拿到原窗口的访问权。视频录制的是独立双屏拖放实验。授权状态以自动化记录为准。录制入口和复验指南在[实验说明](../platform/wayland-lab/OUTPUTS.md)。

## 本机助手能听懂什么

四种任务是查看自有窗口、文件和手记左右分屏、把选中的照片做成临时相册、组合分屏与相册。完整指令要先通过规则检查，模型推理后仍要与准入类别相符。识别成功后桌面继续检查授权、焦点和选区。分类实验不接入 MCP，不发出应用操作。

[新增口语](../apps/desktop/tests/local-holdout.py)含 21 条受支持请求、3 条尚未支持的请求和 12 条安全反例。先固定标签，再按结果调整规则及模型示例。真实 Qwen3-0.6B Q4_K_M 在同批 21 条受支持请求上经历四次测试。

| 版本 | 命中 | 观察 |
| --- | ---: | --- |
| 预览十六 | 13 | 8 条在规则检查中被拒绝 |
| 增加口语用词 | 20 | 一条组合请求仍未命中 |
| 通用组合示例 | 19 | 两条单独建相册被拒绝，原 110 条固定样本另有 4 条回退 |
| 预览十七 | 21 | 只在同时提到文件、手记和相册时提供组合示例。将「分一下屏」归一成「分屏」 |

新增样本的 15 条拒绝项均在模型启动前停止。21 次冷启动耗时中位数 4.299 秒。另有 162 条纯规则样本和 880 条附带冲突操作的组合通过，后者在推理前、推理后两道检查均拒绝。不同测试集有重叠。这些是开发回归结果，不能换算成真实用户识别率。

| 本版真实分类复测 | 受支持命中 | 应拒绝且未推理 | 启动模型的请求数 |
| --- | ---: | ---: | ---: |
| [固定请求](../apps/desktop/tests/local-requests.py) | 42 / 42 | 68 / 68 | 42 |
| [补充口语](../apps/desktop/tests/local-paraphrases.py) | 15 / 16 | 12 / 12 | 15 |
| [新增口语](../apps/desktop/tests/local-holdout.py) | 21 / 21 | 15 / 15 | 21 |

保留一条误拒。「拿当前选中的照片弄个临时相册，别加别的。」被前置规则拒绝，未启动模型，也没有执行动作。固定请求的 42 次冷启动耗时中位数 4.116 秒。全部三组都没有选错其他任务。交付目录中的 phrases.json 保留各轮标签、输出与是否进入推理的记录。

## 复验入口

在仓库根目录按[接入说明](AGENT.md)准备独立的运行环境、普通用户、Qt、Sway、Rust ACI 和 MCP 依赖。图形测试另起私有 Wayland 会话，使用样本照片。分类需配置本机模型及 Node 路径。纯规则测试可单独运行。

~~~sh
bash scripts/check.sh
python3 -IB apps/desktop/tests/local-requests.py --policy-only
python3 -IB apps/desktop/tests/local-requests.py
python3 -IB apps/desktop/tests/local-paraphrases.py
python3 -IB apps/desktop/tests/local-holdout.py
TANDEM_TEST_SESSION_CLASS=1 bash apps/desktop/tests/window-actions.sh live
TANDEM_TEST_SPACE_REVOKE=1 bash apps/desktop/tests/window-actions.sh album
TANDEM_RESTART_CLASS=1 TANDEM_CURRENT_REVIEW=1 TANDEM_RESTART_INTENT=1 TANDEM_RESTART_LOCK=1 bash apps/desktop/tests/window-actions.sh layout-restart
TANDEM_TEST_THEME=dark TANDEM_RESTART_CLASS=1 bash apps/desktop/tests/window-actions.sh layout-restart
TANDEM_TEST_DIALOG=1 TANDEM_TEST_MODEL_BUSY=1 bash apps/desktop/tests/window-actions.sh local
~~~

[跨仓检查](RELEASE-CHECKS.md)输出 31 条通过记录，包含独立 Rust ACI、SDK、UDS、私有 D-Bus、MCP 和 Qt 只读选区。Shortcuts 图形依赖、构建和界面验收待补。[升级与回退](../platform/session/UPGRADE-CHECK.md)使用空白的隔离数据库。[诊断](../platform/diagnostics/ACCEPTANCE.md)完成 14 项离线测试和 6 个无头样本的连续记录，硬件验收仍为未通过验证。模型和推理依赖单独提供，软件包不含权重。完整进度见[路线图](ROADMAP.md)。

### 解包后的图形联调

把 TANDEM_DESKTOP_DIR 和 ACI_BIN_DIR 指向解包后的 opt/tandem，启用 TANDEM_MCP_SANDBOX=1。使用另备的 Qwen3 权重、Node 运行时和 Python MCP SDK，先运行 tools/local-assistant --studio --check。隔离推理与 A2UI 生成自检均通过。再运行上面最后一条命令。私有会话中由测试键盘输入三句话。

1. 「常用应用推荐」不触发配对。
2. 「现在都开了哪些窗口？」在模型被另一进程占用时停止，不自动重试。手动再次提交后，返回两扇自有窗口的应用名、焦点与布局。
3. 「用选中的照片建个相册，再把文件和手记并排显示」只公开 get_context 与 request_album。确认后文件在左，手记在右，临时相册可见。本机点击撤销后，两窗均恢复自由布局，临时相册消失。

上述操作使用样本图片，未授权写回用户原件。对话测试和双屏实验分别运行。

### 双屏录像核对

| 录像 | 时长 | 采集样本 | 交换 | 换回 | 并排 | 拖回 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 浅色 | 20.083 秒 | 141 | 6.806 秒 | 10.202 秒 | 13.369 秒 | 16.543 秒 |
| 深色 | 20.042 秒 | 145 | 6.702 秒 | 10.134 秒 | 13.241 秒 | 16.464 秒 |

每段另取初始布局和四次拖放后的原图，跟录像中对应状态开始后 0.28 秒的图像做比对。10 处 SSIM 最低 0.987348。此数据只核对画面和时间点是否匹配。两段静音 H.264 视频均完整解码通过，尺寸 1850 × 600，编码 24 fps，分别有 482 和 481 帧。实际采集每秒约 7 帧，编码含重复画面。软件合成下的采集速率不能用于估算实体 GPU 的渲染性能。
