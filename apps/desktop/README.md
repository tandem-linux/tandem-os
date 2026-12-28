# tandem OS 4 · 原生桌面

桌面由 C++17、Qt Quick 6 与 QML 实现，面向 Debian 13 amd64。可在现有桌面内运行，也可安装 deb，从显示管理器选择独立 Sway 会话。多桌面、窗口调度与许愿改造作用于 tandem 自有应用。

- [独立会话、登录主题、锁屏与卸载](SESSION.md) · 开机主题与回滚见源码中的 platform/boot/README.md
- [卡片、智能叠放与数据接入](WIDGETS.md) · [桌面、窗口、Dock 和启动器](SPACES.md)
- [系统控制、设备与权限](SYSTEM.md) · [许愿网关与模型接入](WISH-GATEWAY.md) · [第三版文件验收](ACCEPTANCE-3.md)

**搜索与索引 R2**　使用后台服务时请先退出旧桌面，切换到同版 tandem-indexd。只体验便携版时用 `TANDEM_INDEX_MODE=embedded ./run.sh --offline --fresh`。测试目录只放副本。来自索引的临时相册会注明来源，撤销该目录的授权会关闭相册和相关连接。

## 文件和搜索

**图文组合检索 R4**　选择「查找相似」后，搜索框可继续输入文件名、拼音或截图内容。参考图和关键词可分别移除。与后台服务配合时，桌面和 tandem-indexd 应一起升级到预览二十一。单独体验可用 `TANDEM_INDEX_MODE=embedded ./run.sh --offline`。

Dock「文件」打开当前用户的真实目录。首次使用可选一个只含测试文件的文件夹，从左下角「设置搜索索引」确认范围。文件名搜索无需建库。开启索引后，Ctrl + K 可以跨目录检索正文、拼音和截图文字。输入「今天的照片」会按修改时间筛选。到许愿窗口输入「把今天的照片生成桌面相册」可把结果固定到桌面。

**文件操作会修改磁盘。** `--fresh` 使用临时桌面配置和内存索引，`--offline` 关闭部分在线服务。两者都不会把复制、移动、改权限或回收操作限制在沙盒。旧数据仍在「手记资料库」中。

- [文件操作和键盘交互](FILEOPS.md) · [索引范围与提取限制](INDEX.md) · [可选的小模型](SEMANTIC.md)
- 若使用便携包，可用 `sudo apt install libsqlite3-0 libglib2.0-bin util-linux libicu76 poppler-utils tesseract-ocr tesseract-ocr-chi-sim tesseract-ocr-eng gvfs-backends gvfs-fuse udisks2` 补齐主机上的文件、OCR 和挂载工具。WebP 读取取决于系统 Qt 图像插件。

## 最近使用、星标和标签

「最近使用」记录在文管打开的本机文件夹和快速查看过的文件，按本地时间分组，最多 100 项。最近修改仍按索引中的修改时间排序。右键可设置星标、设计和旅行标签。进入最近使用，点击时钟图标可暂停和清理记录。路径和对象标识保存在本机设置，清理记录不会删除原文件。仅记录个人目录内同一受支持挂载点的项目，跳过链接和部分私密路径。

## 便携包

解压 Linux x86_64 应用包后，按 `QT6-DEPENDS` 安装系统 Qt 6 依赖，保留同目录的 QML、着色器和图片资源。确认包的来源后，从 Debian 13 图形会话中执行以下命令。

```sh
cd tandem-os-4.1-preview22-linux-x86_64
sha256sum --strict -c SHA256SUMS
./run.sh
```

启动器使用当前 Wayland 会话。只有 DISPLAY 时会停止，离屏测试可指定 offscreen 或 minimal。默认全屏，按 **F11** 切换窗口模式，按 **Ctrl + Q** 或使用左上角的 **tandem OS → 退出 tandem OS** 离开。建议使用 1440 × 810 或更大的逻辑桌面。移动设备可观看配套 MP4。

| 目的 | 命令 |
| --- | --- |
| 浅色演示，使用临时桌面配置 | `./run.sh --fresh --light --offline` |
| 欢迎页和登录后过渡，当前会话未锁定 | `./run.sh --fresh --light --welcome --offline` |
| 深色演示 | `./run.sh --fresh --dark --offline` |
| 在宿主桌面内开一个普通窗口 | `./run.sh --windowed` |
| 减少窗口运动 | `./run.sh --reduced-motion` |
| 没有可用的 OpenGL 环境 | `QT_QUICK_BACKEND=software ./run.sh` |

软件渲染使用半透明材质替代依赖 OpenGL 的模糊、折射和像素着色。若系统中文显示方框，可安装 Debian 的 fonts-noto-cjk。若 Qt 平台插件无法加载，用 `QT_DEBUG_PLUGINS=1 ./run.sh` 检查缺少的宿主图形库。程序需要可用的显示服务、字体、OpenGL 和常规系统共享库。发行包包含 Qt、ICU、QML 和平台插件，原生桌面本身不需要浏览器、Python 或 Node.js。

## 跟着实录操作

1. 打开右上角控制中心，调整明暗外观。点天气选择城市，点日历创建提醒，在“编辑小组件”中加上速记。拖动卡片可以重新排列。
2. 从 Dock 左端打开启动器，进入文件。顶部菜单跟随当前应用。可切换列表与图标，拖标题栏至屏幕左、右或上边缘，拖动窗口边缘缩放，左上角从左到右为关闭、最小化和最大化。双击标题栏可最大化或恢复。
3. 按 Ctrl + K 搜索手记，使用“文件”菜单新建一条记录，再用正文中的关键词搜索。按 Alt + S 进入台前调度，点左侧的加号或按 Shift 点缩略图并组。通过“窗口”菜单移出组。Alt + D 显示或恢复桌面。
4. 在许愿画室输入 **做一个「落日之旅」清单，包括车票、相机、薄外套**。勾选“车票”，点“改造窗口”，输入 **改成两列，再加一个 6 秒倒计时**。确认仍有一项已完成，点击开始并将窗口最小化。时间到后点击弹跳的画室图标，应回到同一个窗口。
5. 文件和手记可从应用菜单打开“自定义窗口”，为当前应用添加可交互的扩展。生成窗口通过组件和数据的逐步更新原位重绘，保留兼容的数据字段。可更新的范围为 tandem 自有应用和生成窗口。

## 数据和网络

- 常用资料默认存放于 `~/.config/tandem/desktop.ini`，遵循 XDG_CONFIG_HOME。默认会话对同一资料库采取单写入者保护。应用完全关闭后可复制该文件备份。临时演示请用 `--fresh`。
- 真实目录和系统废纸篓通过 Linux 文件接口与 GIO 访问。手记资料库的删除、还原、导入与导出继续独立工作。浏览器保存的数据与原生应用分开。
- 默认画室使用本地规则，按顺序提交声明式组件和字段更新，支持清单、便签、计时器、计数器与布局修改。可选 A2UI HTTP 网关接收逐行 NDJSON 流，支持在服务器端接入兼容模型。见 [WISH-GATEWAY.md](WISH-GATEWAY.md)。没有随包提供模型或密钥。
- 开启天气卡片时，以所选城市坐标访问 Open-Meteo，失败显示有效缓存或暂无预报。`--offline` 禁止天气、RSS、家庭设备和远程许愿请求。`--no-weather` 只关闭天气请求。随包 Qt 无法直接使用系统 TLS 时，联网功能可通过系统 curl 使用证书校验。Debian 可安装 curl、ca-certificates。
- 运行在现有图形桌面内时，宿主负责第三方应用和会话安全。控制中心直接调用本机获准使用的系统服务。`--fresh` 和 `--offline` 均不会隔离硬件开关、锁屏或电源操作。
- 欢迎页仅用于展示当前用户桌面入口。需要离开时，使用菜单中的「锁屏」或独立会话中的 Super + L，确认锁屏已生效。登录认证交由显示管理器处理，解锁认证由宿主或 swaylock 处理。

## 运行活动与许愿卡片

1. 从 Dock 打开「许愿画室」，切到小组件，输入「把 CPU、内存和 GPU 叠在一张卡片里」。卡片从 Linux 读取数据，服务缺失时明确提示。剪贴板与智能家庭仍需用户单独启用。
2. 新建小组件「喝水打卡」，点加号两次。右键卡片选「展开为窗口」，再点「改造窗口」，输入「再加一个 8 秒倒计时」。计数仍为 2，计时器可直接运行。点固定按钮后可回到桌面。生成界面只允许声明式控件与本机支持的动作。
3. 右上角铃铛打开通知中心。专注计时、许愿倒计时和生成状态进入实时活动。可以开启勿扰、逐项处理、全部已读或清除历史。最多保存 70 条自有历史。外部消息仅在本次会话内保留，临时消息不加入历史。
4. 独立会话启用 `--notifications`，只在标准通知服务名空闲时接收系统消息。可选工具 `tools/activity` 将用户明确执行的命令进度发给当前桌面，按百分数或 [完成数/总数] 读取进度，任务结束后显示实际退出结果。需要 python3-gi 和会话总线。

```sh
./tools/activity "检查便携包" -- sha256sum --strict -c SHA256SUMS
```

## 从源码构建

在 Debian 13 解开源码，进入 tandem-os/apps/desktop。以下命令只编译桌面与索引。编译 Go 网关请在仓库根目录执行 ./build.sh --gateway。图标素材已经编译成 PNG，原始 SVG 也在 assets 中。

```sh
sudo apt install build-essential pkg-config qt6-base-dev qt6-declarative-dev \
  qt6-shader-baker qml6-module-qtquick qml6-module-qtquick-window qml6-module-qtquick-layouts \
  qml6-module-qtqml qml6-module-qtqml-models qml6-module-qtqml-workerscript qt6-qpa-plugins \
  qml6-module-qtquick-controls qml6-module-qtquick-templates qt6-wayland \
  qt6-svg-plugins libsqlite3-dev libicu76 libglib2.0-bin util-linux fonts-noto-cjk curl ca-certificates
./build.sh
./run.sh --windowed
```

- main.cpp 管理进程、配置、输入、剪贴板、文件选择器和测试接口。WeatherNetwork.h 与 WishStream.h 负责请求。
- qml/Main.qml、AppFrame.qml、MenuBar.qml、Dock.qml 处理窗口生命周期、调度和动画。WindowBar.qml 和 WindowSurface.qml 统一管理标题栏与窗框材质，见[自有窗口的接入方式](../../docs/GLASS.md#自有窗口)。SceneTexture.qml 在缩小后的背景上分两次执行高斯卷积，Glass.qml 在圆角边缘计算取样偏移、高光与投影。
- qml/FileManager.qml、FileOps.h 与 ../../services/indexd/FileIndex.cpp 管理目录、磁盘操作与本地索引。qml/Library.qml 管理手记资料库。WishEngine.js、WishStore.qml、WishPane.qml 和 WishCell.qml 分离生成、数据、布局与具体控件。
- tools/qt-runtime.sh 核对程序的 Qt 6 依赖、着色器和便携包摘要。打包方法、许可和源码来源见 [THIRD_PARTY.md](THIRD_PARTY.md)。

## 复验

测试使用单独的临时配置目录。图形测试要求可接收焦点的 1440 × 810 会话，运行过程中保持窗口在前台。Python 3 用于测试驱动、活动工具与旧版对照测试。指定 `--inspect` 时启用标准输入输出测试协议，普通启动无需该参数。

```sh
./tests/ops.sh
./tests/index.sh
./tests/index.sh --stress
python3 tests/files.py light --stress --output ./captures
python3 tests/files.py dark --output ./captures
python3 tests/desktop.py light --output ./captures
python3 tests/desktop.py dark --output ./captures
python3 tests/spaces.py light --output ./captures
python3 tests/spaces.py dark --pointer --output ./captures
python3 tests/cards.py --output ./captures
python3 tests/cards.py --dark --output ./captures
dbus-run-session -- python3 tests/integration.py light --notifications --output ./captures
python3 -B tests/stream.py --go
./tests/system.sh
./tests/widgets.sh
python3 ../../platform/boot/check.py
# 安装 Weston 14 或以上版本后可独立验证 Wayland
./tools/wayland-check.sh --output ./wayland-check
```

回归测试覆盖切换主题、小组件、菜单、最小化和恢复、台前调度、手记、许愿热更新、通知跳回、禁止重复写入和重启后搜索。Wayland 测试在独立的无头 Weston 中检查 xdg-shell 与原生缓冲区提交。配套视频来自 X11 虚拟显示中真实运行的 Qt 应用，使用自动输入演示，录制时开启离线模式。
