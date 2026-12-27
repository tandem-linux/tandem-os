# tandem OS 4.1 预览六 · 验收说明

本版适用于 Debian 13 amd64 的 Wayland 图形会话。交付的是可运行的桌面环境、主仓源码和实测记录。没有更改系统登录方式，也没有发布可引导镜像。所有 Agent 操作只面向自有应用。

## 手机上看什么

下载并打开 tandem-review.html 即可离线切换明暗主题、跳到指定时刻和放大截图。浏览器限制本地网页播放时，可直接打开下列 MP4。两段均为私有 Wayland 桌面实录，H.264、1440 × 810、24 帧每秒、无声。未在实体手机上验收。

| 主题 | 原片 | 画室仍在生成，助手提示忙碌 | 停止画室后手动重试，进入配对 |
| --- | --- | ---: | ---: |
| 浅色 | slot-light.mp4 | 12.71 秒 | 32.81 秒 |
| 深色 | slot-dark.mp4 | 13.58 秒 | 32.52 秒 |

演示使用真实 Qwen3-0.6B、Qt 桌面和软件渲染的 Sway。为了让请求稳定重叠，测试副本在首个界面更新前额外等待最多 24 秒。录像时长不能用于估计日常响应速度。第二次请求需用户重新提交，在配对页取消，没有批准操作。常规分屏、选图生成临时相册和撤销另做了回归。

## 这次验证了什么

- 助手和画室在同一私有运行目录下共享一个推理名额。忙碌时拒绝请求，未启动第二个宿主、建立授权目录或排队。16 个竞争进程只有一个成功，强制终止后锁可回收。另测 9 类不安全路径、取消、崩溃、启动失败、连续 24 次重试和超时错误脱敏。不同运行目录、外部网关和多机负载不在这一保障范围。
- 两个私有虚拟屏幕间拖动独立 Qt 浮窗，B 版标题栏的物理高度依次为 54、108、54 像素。焦点变化后旧授权失效，切回也不会恢复。全屏、返回、关闭和拖动后的首次点击已验证。见 displays-light.jpg、displays-dark.jpg 和 displays.json。Sway 收到了最小化、最大化请求，350 毫秒后窗口仍可见且尺寸未变。嵌套 niri 只识别到一个输出。统一第三方装饰与实机多屏仍待验。
- Rust ACI 的 SDK、MCP、UDS、D-Bus 激活、拒绝、撤权、请求取消和 Qt 只读选区联调通过。niri 是已实测的 Rust 窗管候选，尚未确认用户记忆中的项目，也未替换日常窗管。
- 在脱网沙盒中运行独立 Shortcuts 核心的 20 项测试，6 项存储与审计、12 项执行控制、2 项窗口实例均通过。74 个保留依赖及 132 条依赖关系与原锁文件一致。已检出锁定 GPUI 子模块。发现 5 条启用 X11 的依赖路径，两个实验补丁只做了静态验证，没有改动上游源码。完整 GUI 仍缺依赖，未构建、未启用 X11。
- BGE 量化模型在《论语》20 篇、60 道现代改写题上首位命中 20 道，30 道负例中 5 道误命中。保留原首段的试验提高到 22 道，却令重复模板题从 53/54 降至 41/54，因此保留现有分段。结果只代表这组压力测试。真实照片的跨模态语义检索待验。

## 运行与复验

先在完整交付目录核对 SHA256SUMS.txt。使用普通账号在已有 Wayland 会话中运行。首次演练建议使用样本文件和独立账号，临时配置不会限制磁盘访问。

~~~sh
sha256sum -c SHA256SUMS.txt
dpkg-deb -x tandem-os_4.1.0~preview6-1_amd64.deb preview6
cd preview6/opt/tandem
QT_QPA_PLATFORM=wayland ./run.sh --windowed --fresh --offline
~~~

默认使用内置规则。模型、Node、MCP SDK、独立 ACI 和 Shortcuts 仓库不随主仓源码包分发。要运行本地模型，先按源码 docs/AGENT.md 配置依赖，再从上述程序目录运行以下命令。

~~~sh
./tools/local-assistant --studio --check
./tools/local-assistant --studio --no-weather
~~~

在主仓根目录运行 apps/desktop/tests/inference-lease.sh 可不依赖模型复测竞争。完整回测见 docs/LOCAL-CONTENTION.md。配置好测试变量后，在 apps/desktop 下运行以下命令，输出使用新的文件名。

~~~sh
TANDEM_TEST_THEME=light CONTENTION_MOVIE="$PWD/light.mp4" tests/window-actions.sh local-contention
TANDEM_TEST_THEME=dark CONTENTION_MOVIE="$PWD/dark.mp4" tests/window-actions.sh local-contention
~~~

在主仓根目录以 python3 -IB apps/desktop/tests/make-contention-review.py 运行生成器，参数传入包含原片、截图与 chapters.json 的交付目录。新录像须重新测定时间点。

## 包与发布边界

在相同工具链、固定 SOURCE_DATE_EPOCH=1798302076 下改变临时路径、依赖时间和 umask，两份 Debian 包逐字节相同，便携归档同样一致。交付目录仅提供 Debian 包，便携包只保留校验值。在隔离的 dpkg 数据库做预览五升级、回退和清除，回退后 1,115 份包文件与原权限、内容一致，8 份包外样本全程不变。测试跳过依赖强制校验与触发器，未安装到宿主。包内进度表保留打包时快照，后续 GPUI 和核心库进度见主仓文档。

checks.json 汇总本轮检查。源码内的 docs/ROADMAP.md 跟踪全部 12 项。双屏细节见 platform/wayland-lab/OUTPUTS.md，检索对照见 workers/semantic/HELDOUT.md。独立仓复验见 docs/SHORTCUTS-CORE.md 与 docs/SHORTCUTS-WAYLAND.md。打包与私有回退见 docs/RELEASE-CHECKS.md 和 platform/session/UPGRADE-CHECK.md。

私有会话使用模拟登录服务。实体 GPU、SDDM 登录与解锁、休眠、设备配对、真实网络服务、完整 GUI、素材许可和正式发布未验收。没有上传 GitHub，也没有对发布包签名。
