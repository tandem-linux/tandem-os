# tandem OS 4.1 预览四

这次可以在一次桌面会话里让本机助手分屏和生成临时相册，撤销后再用许愿画室创建、改造清单。开发主线为 Debian 13 amd64、Wayland、C++ / Qt Quick 5.15 与 Rust ACI。交付物包含桌面安装包、源码、验收记录和两套实录。模型权重和 Python、Node 运行环境需单独准备。没有把第三方应用控制权交给 Agent。

## 在手机上看

从交付目录打开 tandem-review.html 即可离线观看。顶部可以切换明暗主题，点时间章节跳转。若系统文件预览器不执行网页脚本，直接播放 duo-light.mp4 或 duo-dark.mp4 即可。浅色版长 61.50 秒，深色版长 66.96 秒。两个视频都取自 Debian 包解出的程序，保留从点击、冷启动推理到结果出现的等待时间。

1. 打开手记和文件，选两张样本图。点顶栏助手，提交「把文件和手记左右分屏，用选中的照片做一个临时相册」。
2. Qwen3 选择组合任务，本机允许接入后 SDK 只发现 get_context 和 request_album。核对布局和照片，再确认执行。切到下一张，撤销。两窗恢复原布局，临时相册移除，连接关闭。
3. 在同一个桌面打开许愿画室，选「旅行清单」。标题先出现，再显示三个勾选项。勾选「车票」并改成两列，右栏出现六秒倒计时。原勾选保留，点击开始。这个过程没有再开启 MCP 连接。

视频来自独立 Sway 输出，1440 × 810、H.264、每秒 24 帧封装，无声。使用 Mesa 软件绘制、测试 login1 和 Wayland 虚拟指针，桌面未开放检查器。测试进程复制公开事件并检查临时桌面配置。事件不含原始图片、路径、回执、提示词或令牌。录制线程取真实输出，慢帧可能重复。checks.json 记录采样量、封装时长和完整解码验证。这些结果不代表实体 GPU 性能。

## 普通用户运行

先在可信的本机 Wayland 会话、空目录内解包。下面两种桌面启动方式任选其一。切换前先退出原会话。

~~~sh
sha256sum -c SHA256SUMS.txt
dpkg-deb -x tandem-os_4.1.0~preview4-1_amd64.deb preview4
cd preview4/opt/tandem
QT_QPA_PLATFORM=wayland ./run.sh --windowed
~~~

启用本机模型时，先按程序目录 AGENT.md 的「本机中文助手」准备 Qwen3-0.6B Q4_K_M、固定版本依赖、可信 Node 24、Python 3.11 以上及 mcp 1.29.0。需要本机用户命名空间、Bubblewrap、util-linux、D-Bus、可用的登录会话和内核 SO_PEERPIDFD 支持。

~~~sh
./tools/local-assistant --studio --check
./tools/local-assistant --studio --no-weather
~~~

--studio 明确选择本机模型，不与 TANDEM_WISH_URL 或 --offline 混用。桌面不会为许愿启动网络监听或自动获取授权。助手和画室每次分别启动只读隔离模型。许愿热更只传指令、组件标识、顺序、布局和计时器标记。旧清单正文、输入内容和勾选状态留在 Qt，模型只收到指令及新建或编辑任务。请勿在指令中填写凭据。使用者仍需信任本机账户、程序、运行时和依赖。

## 这版的验收证据

| 范围 | 结果与边界 |
| --- | --- |
| 原生助手 | 4 条桌面示例、11 条改写和 18 条拒绝回测全部符合预期。17 次实际启动模型，中位数 5.391 秒，含加载。其余在启动前已拒绝。不能据此推算通用准确率 |
| 本机许愿 | 真模型通过创建、取消重试、原窗编辑、保留勾选、拒绝三列。当前支持清单、单列或双列、倒计时。按需加载可能较慢。45 秒超时、异常退出、无结束帧都会撤回临时更新 |
| 流中断与回滚 | 独立的 Go 网关路径使用真实模型验证 6 次新建、7 次编辑、11 次拒绝，另有两轮中断与手动重启。Qt 回环模拟上游验证截断、错窗、主动停止、关窗后迟到成功和取消固定。固定动作等到完整提交，临时计时器不可启动 |
| 锁屏撤权 | 点击锁屏先撤销，即使无后端也会中断未批准配对、待确认布局和只读访问。授权撤销不会自动逆转已确认布局。需在接管或停止前撤销。布局与相册只保留最近一笔回执，最长 60 秒 |
| niri 26.04 | 隔离实验中持续授权在切窗往返、失联、到期、进程退出和嵌套锁屏时失效。两个独立 Qt 进程完成后景模糊开关对照，侧栏相邻像素平均亮度差浅色下降 97.40%，深色下降 95.04%，窗外对照差为 0。只证明这处静态模糊有效 |
| 包管理 | 私有 dpkg 数据库中预览三 1,113 个文件，升级后 1,115 个，降级后恢复 1,113 个，清除后 0 个。8 份其他文件保持不变。隔离时跳过依赖求解与触发器，未改系统登录管理器 |

niri 是按用户线索调查的 Rust 窗管候选，仍未核实 OTTO 或 Plance 的项目身份。niri 的事件流无法按应用过滤，仅在隔离会话使用。明暗侧栏截图取自专门的设置页测试窗，复用公共标题栏，窗管提供裁剪、阴影和模糊。日常桌面仍走现有 Qt 与 Sway 路径。没有把 niri 绑定为默认窗管。

最终包一次独立软件渲染回放中，取消并重试后的首个可见窗口耗时 4.553 秒，完整创建 5.930 秒，二次编辑 4.192 秒。录制过程中还同时运行了其他检查，视频等待时间与这个单次样本不同。该结果仅用于确认端到端路径。

## 源码复验

解压源码，在根目录按 README.md 构建，或设置 TANDEM_DESKTOP_DIR 为上文解包后的 opt/tandem 绝对路径。下列测试另需 Sway、grim、Qt 开发包、模拟 D-Bus 会话所需工具及已配置的模型环境。录制另需 FFmpeg。验收脚本创建独立的无头会话与临时个人目录。

~~~sh
cd apps/desktop
tests/window-actions.sh lock-shortcut
tests/window-actions.sh live
tests/window-actions.sh sdk
tests/window-actions.sh album
tests/window-actions.sh wishes
TANDEM_TEST_THEME=dark tests/window-actions.sh wishes
tests/window-actions.sh studio
TANDEM_TEST_STUDIO=1 TANDEM_TEST_THEME=light LOCAL_MOVIE="$PWD/demo-light.mp4" tests/window-actions.sh local
python3 -IB tests/local-isolation.py
python3 -IB tests/local-requests.py
~~~

详见源码的 platform/wayland-lab/NIRI.md、GLASS-NIRI.md、platform/session/UPGRADE-CHECK.md、workers/wish-model/README.md 和 docs/ROADMAP.md。

仍待实机核对实体 GPU、多屏与设备、正常登录及真实密码解锁、睡眠与断电、外接盘与网络文件系统。文件写入仍限制在受控实验，日常 MCP 未开放任意文件写入。尚无通用图文语义检索、完整 Shortcuts GPUI 构建和 GitHub 正式发布。本版是桌面环境预览包，未生成可引导的系统镜像。
