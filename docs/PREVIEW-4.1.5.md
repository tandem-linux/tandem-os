# tandem OS 4.1 预览五

这一版把本机指令绑定到发出时的窗口和照片，修复了画室中断后清单变窄的问题。主线为 Debian 13 amd64、Sway、Qt Quick 5.15、C++ 和 Rust ACI。操作范围限于自有应用。安装包提供桌面环境，不包含系统镜像、模型权重、Node 或 Python 依赖。

## 在手机上看

先打开交付目录的 tandem-review.html。顶部切换浅色和深色，视频下方点章节可跳过等待。下半页展示动态玻璃与静态模糊对照。不支持离线网页脚本的查看器可直接播放三个 MP4。

- duo-light.mp4 和 duo-dark.mp4 从本版安装包的解包目录启动，运行在私有 Sway，使用独立账号目录、测试登录状态和 Wayland 虚拟输入。两段都包含本机指令、允许接入、核对照片、文件与手记分屏、相册、撤销、流式生成旅行清单、勾选、改成双列和倒计时。1440 × 810，H.264，24 帧每秒封装，无声。
- niri/motion.mp4 为独立实验，两个真实 Qt 进程。前半浅色，后半深色。先移动下层背景，再放大上层窗口并复位。画面为合成器的 104 个采样帧，按每秒 8 帧播放，1280 × 800。播放速度不用于估算渲染性能。滑动比较器复用预览四的静态开关对照原图。

## 普通用户运行

先在可信的本机 Wayland 会话、空目录内解包。下面两种桌面启动方式任选其一。切换前先退出原会话。

~~~sh
sha256sum -c SHA256SUMS.txt
dpkg-deb -x tandem-os_4.1.0~preview5-1_amd64.deb preview5
cd preview5/opt/tandem
QT_QPA_PLATFORM=wayland ./run.sh --windowed
~~~

启用本机模型时，先按程序目录 AGENT.md 的「本机中文助手」准备 Qwen3-0.6B Q4_K_M、固定版本依赖、可信 Node 24、Python 3.11 以上及 mcp 1.29.0。需要本机用户命名空间、Bubblewrap、util-linux、D-Bus、可用的登录会话和内核 SO_PEERPIDFD 支持。

~~~sh
./tools/local-assistant --studio --check
./tools/local-assistant --studio --no-weather
~~~

--studio 明确选择本机模型，不与 TANDEM_WISH_URL 或 --offline 混用。桌面不会为许愿启动网络监听或自动获取授权。助手和画室每次分别启动只读隔离模型。许愿热更只传指令、组件标识、顺序、布局和计时器标记。旧清单正文、输入内容和勾选状态留在 Qt，模型只收到指令及新建或编辑任务。请勿在指令中填写凭据。使用者仍需信任本机账户、程序、运行时和依赖。

## 变化与复验

| 项目 | 这版的结果 | 仍有的边界 |
| --- | --- | --- |
| [对象授权](LOCAL-STALE.md) | 本机指令提交时记录窗口代次、选区代次和本地文件版本。模型返回、配对、允许接入及提供方请求时复查 | 文件路径与版本保留在自有桌面。外部宿主另走原授权流程 |
| [隔离](../apps/desktop/MCP-SANDBOX.md) | 本机助手分别隔离 Qwen3、就绪检查、窗口提供方和 MCP 桥接。后面三个角色中只有桥接收到令牌。六种提供方配置完成注册与清理 | Qt、Python 代理和 SDK、ACI 管理器仍须可信。没有整机沙盒或恶意同账号防护 |
| [许愿画室](STUDIO-FAULTS.md) | 在真实模型发出预览后强停推理。两主题共四次中断、四次重试。行宽恢复到 528，勾选和 01:59 暂停状态保持 | 测试用临时脚本暂停最终提交以固定故障时点。使用原版脚本重试。没有模拟整机断电 |
| [窗管实验](../platform/wayland-lab/MOTION-NIRI.md) | 上层窗口从 880 × 572 放大到 984 × 628。明暗八个状态的背景模糊、右侧两角和阴影都达到预设阈值。恢复后全帧平均亮度差为 0 | 嵌套 niri v26.04、软件渲染、浮动示例。尚未验证平铺拖拽、实机 GPU 和第三方统一装饰。尚未核实此前提及的 OTTO、Plance |
| [语义检索](../workers/semantic/LONG-DOCS.md) | 原有截取范围内，动态 BGE 最多分五段。四篇独立散文首位命中 8/12 → 9/12，前三 9/12 → 10/12，负例误匹配 2/6 不变 | 有一个开头问题退化。重复模板样本首位 17/54 → 53/54，误匹配 1/18 → 3/18，六份索引时间约 0.90 秒 → 2.56 秒。没有取得可信配套图文权重 |
| [包回退](../platform/session/UPGRADE-CHECK.md) | 私有 dpkg 复验预览四升级到五、降回四并清除。1,115 个包文件完全还原，8 份其他样本未变 | 私有根内未运行系统触发器。未验证宿主依赖安装、SDDM 登录、真实设备和重启 |

### 同时运行多组测试时的限制

云端有四个 CPU 核心的配额。并行运行多套无头桌面、录屏、Qwen3 和故障测试时，出现一次指令在返回计划前报告 stopped，另一次测试等待模型计划超时。两次都没有执行动作。当前本机分类限时 25 秒，桌面计划阶段限时 35 秒。日志没有给出前一次停止的确切底层原因。单独执行的结果和录屏只用于验证功能，高负载可用性仍待验证。录制与图形运行均为软件渲染，不能用视频封装帧率推算显卡性能。

## 源码复验

解压源码，在根目录按 README.md 构建，或设置 TANDEM_DESKTOP_DIR 为上文解包后的 opt/tandem 绝对路径。下列测试另需 Sway、grim、Qt 开发包、模拟 D-Bus 会话所需工具及已配置的模型环境。录制另需 FFmpeg。验收脚本创建独立的无头会话与临时个人目录。

~~~sh
cd apps/desktop
export TANDEM_MCP_SANDBOX=1
/usr/bin/python3 -IB tests/mcp-sandbox.py
for mode in live sdk album lock-shortcut wishes studio local local-stale; do
  tests/window-actions.sh "$mode" || exit 1
done
for theme in light dark; do
  TANDEM_TEST_THEME=$theme tests/window-actions.sh studio-faults || exit 1
done
TANDEM_TEST_IDLE=1 tests/semantic.sh
~~~

交付目录的 checks.json 汇总运行结果，niri/metrics.json 保留逐状态采样。SHA256SUMS.txt 用于校验本地副本完整性。预览包尚未发布签名。十二项的剩余条件见[路线图](ROADMAP.md)。
