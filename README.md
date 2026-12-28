# tandem OS · 4.1 预览

Debian 13 amd64 上的原生桌面环境。C++17 与 Qt Quick 6 / QML 负责交互，可在当前桌面中窗口化运行，也可以通过可选的 Sway 会话登录。窗口管理和流式 A2UI 改造限于 tandem 自有窗口。

**维护口径**　14 个原生功能模块中有 2 个可选的用户服务，另有可选的 Rust ACI、ACI 客户端隔离和独立文件事务试验。Web 与 Flutter 对照项目保留在主仓之外。这一版的交付单位是桌面和应用安装包，不包含完整操作系统镜像。

## 本地开发版 · 任务中心

[Debian 13 登录版体验与交接](docs/LOGIN-PREVIEW.md)包括三个工作目录的检出步骤、无模型构建、登录和锁屏操作，以及在本机虚拟机上试用助手的方法。主线桌面使用 Qt 6，登录版打包仍需按说明检出配套的 Qt 5 桌面。镜像和初始密码留在本机构建环境。

在「设置 → 账户与登录 → 管理」可以[暂停本机助手与新图片任务](docs/TASKS.md#暂停本机助手)。关闭后仍可按 **Ctrl+Shift+J** 查看旧回执和撤销。

带本机助手的独立登录版支持[首次登录分屏](docs/AGENT.md#首次登录时分屏)。按 **Ctrl+Shift+K** 输入「打开文件和手记，左右分屏」。可以先看要打开的窗口，再授权并确认布局。在有 PipeWire 输出的系统上，也可以输入「把音量调到 30%」，核对设备后[调节或恢复音量](apps/desktop/SYSTEM.md#让助手调节音量)。按 **Alt+L** 可在支持的会话中[打开终端](apps/desktop/SESSION.md#打开终端)和[Firefox](apps/desktop/SESSION.md#打开浏览器)。从控制中心进入[无线网络和蓝牙](apps/desktop/SYSTEM.md#wi-fi)，可通过系统密码框连接 Wi-Fi 或核对蓝牙设备显示的六位数字。

按 **Ctrl+Shift+J** 选择已有副本的清单，再点[交付记录](docs/TASKS.md#交付记录)，可分别核对本机待办、Markdown 与第三方应用里的副本状态。

按 **Ctrl+Shift+K** 说「把差旅报销截图保存为 Markdown 清单」。核对目标应用后再授权查找、复核图片、保存清单。点「核对 Markdown」检查路径和内容，单独确认才会创建文件。也可选中图片，点「清单应用」再点「分析」，选择已安装的应用。详见[先看方案](docs/TASKS.md#先看方案)。

按 **Ctrl+Shift+K** 输入「找出差旅报销截图，整理成手记和核对清单，再把未完成项加入本机待办」。保存结果后，从回执核对待办并单独确认。可以取消，重启后说「继续上次任务」找回最近保存的结果。详见[报销整理与任务恢复](docs/TASKS.md#一句话整理报销并核对待办)。

在「文件」中选中要整理的文件，按 **Ctrl+Shift+K** 输入 `把选中的文件移到文稿`。确认来源、目标和文件列表后才会移动。其他文件夹可以在双栏中打开并使用 `把选中的文件移到另一栏`。支持重启后重新核对并撤销。详见[跨目录移动](docs/TASKS.md#把所选文件移到文稿或另一栏)。

在普通 Wayland 桌面的「文件」中打开个人文件夹，选中要处理的文件，按 **Ctrl+Shift+K**，选择「所选文件加前缀」。助手会列出原名和新名供核对，确认后才逐个改名。重启后也可以用「撤销上次批量改名」检查并恢复。详见[文件助手](docs/TASKS.md#给所选文件加前缀)。

用 `./build.sh --agent` 构建后按 **Ctrl+Shift+J**，试试「找出差旅报销截图，整理成手记和核对清单」。逐张复核后，可以只存手记、只建清单或同时保存两项。重启后仍可查回执、补建中断的清单和撤销未修改的结果。详见[使用和复验步骤](docs/TASKS.md)。应用开发者可用 [Python SDK](services/aci/sdk/python/README.md) 与 Rust 应用互调和编排多步任务。

也可按 **Ctrl+Shift+K**，在本机助手选择「手记和清单」再点「分析」。在保存的清单中打开「本机待办」后，点「切换应用」可以另存为 [Markdown 文件](docs/TASKS.md#把未完成项目交给独立应用)。核对标题、未完成项和文件路径后再确认。开发者可按[清单应用接入指南](docs/CHECKLIST-APPS.md)添加新的目标。

## 界面预览（4.1 预览二十一）

| 浅色主题 | 深色主题 |
| --- | --- |
| ![联合搜索浅色](docs/assets/preview21/mixed-light.jpg) | ![联合搜索深色](docs/assets/preview21/mixed-dark.jpg) |
| ![紧凑窗口浅色](docs/assets/preview21/compact-light.jpg) | ![紧凑窗口深色](docs/assets/preview21/compact-dark.jpg) |

系统六层金字塔架构图与 `tandem-linux` 仓库分工见 [ARCHITECTURE.md](ARCHITECTURE.md)。

| 入口 | 适用场景 |
| --- | --- |
| [4.1 预览二十一](docs/PREVIEW-4.1.21.md) · [十二项进度](docs/ROADMAP.md) | 用参考图配合文字筛选、复核选图版本、清理失效的标签页搜索 |
| [4.1 预览二十](docs/PREVIEW-4.1.20.md) · [十二项进度](docs/ROADMAP.md) | 休眠关机前撤权、唤醒后重新配对、菜单松手时复核焦点 |
| [4.1 预览十九](docs/PREVIEW-4.1.19.md) · [十二项进度](docs/ROADMAP.md) | 短屏长菜单、画室跨桌面停止、重启清理未提交预览 |
| [4.1 预览十八](docs/PREVIEW-4.1.18.md) · [十二项进度](docs/ROADMAP.md) | 拖动相册接管、拒绝远端撤销、niri 平铺窗原生左键拖放 |
| [4.1 预览十七](docs/PREVIEW-4.1.17.md) · [十二项进度](docs/ROADMAP.md) | 区分用户登录和欢迎界面、中文口语覆盖、跨屏平铺实测 |
| [4.1 预览十六](docs/PREVIEW-4.1.16.md) · [十二项进度](docs/ROADMAP.md) | 切换桌面撤权、断开后从窗口菜单恢复布局、文件事务中断重试 |
| [4.1 预览十五](docs/PREVIEW-4.1.15.md) · [十二项进度](docs/ROADMAP.md) | 模型跨会话互斥、助手启动耗时和 B 版窗口拖动测量 |
| [4.1 预览十四](docs/PREVIEW-4.1.14.md) | 整句校验、只读窗口查询与推理进程回收 |
| [4.1 预览十三](docs/PREVIEW-4.1.13.md) · [十二项进度](docs/ROADMAP.md) | 切换显示器时撤权、跨屏缩放和独立窗管实验 |
| [4.1 预览十二](docs/PREVIEW-4.1.12.md) · [十二项进度](docs/ROADMAP.md) | 按权限列出可申请的操作、照片选择绑定、手动接管和跨重启恢复 |
| [4.1 预览十一](docs/PREVIEW-4.1.11.md) · [十二项进度](docs/ROADMAP.md) | 本机截图语义搜索、明暗主题实录、MCP 断开时的通知与撤权检查 |
| [4.1 预览十](docs/PREVIEW-4.1.10.md) · [十二项进度](docs/ROADMAP.md) | 强制退出后恢复本机布局、断开旧授权、隔离相册以及公网订阅 |
| [4.1 预览九](docs/PREVIEW-4.1.9.md) · [十二项进度](docs/ROADMAP.md) | 顶层圆角菜单、隔离桥接、凭据密封和撤权回测 |
| [预览八附加验收](platform/wayland-lab/UNIFIED.md) · [真实宿主退出](docs/AGENT-REAL-EXIT.md) | 同一 niri 桌面运行浮窗、动态标题模糊、Dock 与只读焦点授权 |
| [4.1 预览八](docs/PREVIEW-4.1.8.md) · [十二项进度](docs/ROADMAP.md) | 同应用两窗独立控制、跨进程玻璃、宿主断开回收和订阅刷新 |
| [4.1 预览七](docs/PREVIEW-4.1.7.md) · [独立窗控与 Dock](platform/wayland-lab/FRAME.md) | 自有浮窗跨进程收放、失效回收、文件回滚中断与天气缓存修复 |
| [4.1 预览六](docs/PREVIEW-4.1.6.md) · [并发验收](docs/LOCAL-CONTENTION.md) | 助手与画室调度、跨屏移窗、跨仓协议和可复现打包 |
| [4.1 预览五](docs/PREVIEW-4.1.5.md) · [十二项进度](docs/ROADMAP.md) | 选图校验、客户端隔离、动态玻璃、生成中断恢复与长文检索 |
| [4.1 预览四](docs/PREVIEW-4.1.4.md) · [同时启用许愿画室](docs/AGENT.md#同时启用许愿画室) | 同桌面使用本机助手和 A2UI、锁屏撤权、私有包回退 |
| [4.1 预览三](docs/PREVIEW-4.1.3.md) · [本机中文助手](docs/AGENT.md#本机中文助手) | 安装、权限、自检、明暗主题和回归结果 |
| [4.1 预览二](docs/PREVIEW-4.1.2.md) · [首版](docs/PREVIEW-4.1.md) | 操作路径、权限范围和解包验证 |
| [本机 Qwen3 许愿](workers/wish-model/README.md) · [中文语义检索](workers/semantic/BGE-ZH.md) | 模型来源、实测、启动与资源开销 |
| [路线图与验收进度](docs/ROADMAP.md) | 查看 B 版标题栏决策、Agent 的权限与撤销边界、实机和发布待办 |
| [玻璃桌面与验收](docs/GLASS.md) | 检查明暗材质、切换桌面小组件、展开控制中心和对比原稿 |
| [Agent 窗口工作区](docs/AGENT.md) · [复验](docs/AGENT-ACCEPTANCE.md) | 运行离线演练，或将本地 MCP 宿主接到可撤销的 Wayland 窗口操作 |
| [系统分层与仓库映射](ARCHITECTURE.md) · [模块地图](docs/MODULES.md) | 查看六层金字塔架构、`tandem-linux` 仓库划分与模块维护归属 |
| [服务手册](docs/SERVICES.md) | 启用、停用、排查索引与许愿网关，了解数据权限 |
| [跨仓发布检查](docs/RELEASE-CHECKS.md) · [目标机诊断](platform/diagnostics/README.md) | 验证源码版本、依赖和运行环境 |
| [GitHub 操作手册](docs/GITHUB.md) | 克隆公开源码，维护分支和 Releases，或从 bundle 和 ZIP 导入副本 |
| [验收记录](docs/ACCEPTANCE.md) | 查看测试结果、复验命令、硬件与安全边界 |
| [桌面使用](apps/desktop/README.md) · [登录会话](apps/desktop/SESSION.md) | 运行、快捷键、系统安装与回退 |

## 可选的 Rust ACI

内置 [Rust ACI 独立工作区](services/aci/README.md)。在默认桌面构建之外，使用 ./build.sh --aci 构建 Rust 服务、CLI、MCP 和样例。先按下文编译桌面，再运行 ./services/aci/scripts/check.sh apps/desktop 复验 Qt 文管到 MCP 的选区数量查询。

另有可选的 Wayland 窗口入口，普通桌面默认关闭。安装下方桌面依赖、支持 edition 2024 的 Rust 稳定工具链和 Python 3.11+ 后，在本机已解锁的 Wayland 会话中运行以下命令。

~~~bash
./build.sh --agent
./apps/desktop/tools/window-demo --split
~~~

临时演练只开放窗口布局。日常桌面可按次选择只读、布局或布局与临时相册。照片仅在本机预览，Agent 只收到数量和状态。详见 [接入指南](docs/AGENT.md) 与 [可选桥接沙盒](apps/desktop/MCP-SANDBOX.md)。不会安装登录服务或修改用户的 ACI 配置。

## 本地开发

在 Debian 13 上从仓库根目录执行。下列依赖覆盖桌面、Go 网关、OCR 和非交互检查。Go 要求 1.22 以上，Node.js 要求 18 以上。

~~~bash
sudo apt install git build-essential pkg-config qt6-base-dev qt6-declarative-dev \
  qt6-shader-baker libsqlite3-dev qt6-svg-plugins qt6-wayland libicu76 \
  qml6-module-qtquick qml6-module-qtquick-window qml6-module-qtquick-layouts \
  qml6-module-qtquick-controls qml6-module-qtquick-templates libglib2.0-bin \
  util-linux systemd golang-go nodejs python3 python3-jsonschema fonts-noto-cjk \
  curl ca-certificates poppler-utils tesseract-ocr tesseract-ocr-eng tesseract-ocr-chi-sim
./build.sh
./scripts/check.sh
./run.sh --windowed --fresh --offline
~~~

最后一行需要图形会话。临时配置和离线参数不会限制对真实磁盘的访问，演练请用样本目录。普通运行用 ./run.sh --windowed。默认开启内置规则，未启用索引套接字时使用内置索引。安装和配置可选用户服务见服务手册。分开构建可使用 ./build.sh --native、--index-only 或 --gateway。所有可执行程序放在 apps/desktop/，Git 自动忽略编译产物。

## 目录约定

~~~text
apps/desktop/              Qt 应用、窗口交互、资源、应用级测试
services/aci/              独立 Rust ACI、MCP 和只读接入验证
services/window-actions/   Rust 窗口与临时相册提议、动作清单和受限桌面管道
services/file-actions/     前台批量改名事务与 ACI 宿主测试、原有 C++ 中断恢复实验
services/indexd/           文件索引及查询服务，内置模式共用同一份 C++ 实现
services/wish-gateway/     Go 请求代理与流式校验，内嵌 Node.js 本地规则脚本
workers/semantic/          可选 C++ 推理进程与离线导出工具
workers/wish-model/        可选 Qwen3 CPU 推理、受限清单生成与 A2UI 转换
platform/systemd/          两对用户 socket 和 service
platform/session/          Sway、锁屏、SDDM 主题与 Debian 包组装
platform/boot/             可选 Plymouth 开机主题及检查
experiments/aci/           上下文、App Functions、沙盒和回放验证
scripts/  tests/           整体检查、打包与跨模块验证
docs/  .github/workflows/  维护手册与 CI
~~~

界面动效、菜单、通知和焦点由当前桌面会话维护。涉及多个客户端的长任务、独立权限或独立故障恢复才考虑拆新服务。用户请求与服务端协议一起修改和测试。实验进入正式服务前要补上请求身份、最小授权、撤权与审计。

## 打包

预览二十二使用发行版的 Qt 6 和 Wayland 插件。请在目标发行版上编译桌面和索引服务，再用同一套 Qt 生成着色器。为 Debian 13 制作安装包时，使用 Debian 13 的 Qt 6.8 构建环境。较新 Ubuntu 的 Qt 6.10 和 glibc 可能超出目标机的版本范围。打包时校验二进制依赖和着色器，把系统包清单写入 `QT6-DEPENDS`。详见[第三方说明](apps/desktop/THIRD_PARTY.md)。模型权重单独配置，见[语义检索](apps/desktop/SEMANTIC.md)。

~~~bash
# 可选，需要先安装 libonnxruntime-dev
./workers/semantic/semantic-build.sh apps/desktop/tools/semantic-worker
# 已运行 ./build.sh，使用全新的输出文件名
./scripts/package.sh dist --system-qt
# 已执行 ./build.sh --agent 并准备好锁定依赖的许可证后，可制作包含 Agent 入口的预览包
./scripts/package.sh dist-agent --system-qt /path/to/third-party
# 仅需要桌面 Agent 时，另用独立输出目录
./scripts/package-agent.sh dist-agent-only --system-qt /path/to/third-party
~~~

生成的 .deb 和 .tar.gz 放在 dist/，打包过程使用普通用户权限，不安装单元、不更改默认登录会话。源码、运行时和模型分别管理。公开分发前请复核素材权利及第三方许可。

## 许可

tandem OS 自有代码和文档采用 [MIT + NO CLAUDE License 1.0](LICENSE)（`LicenseRef-MITNC-1.0`）。这是源码可用许可。除第 2 条规定的排除对象外，使用者可按许可修改、分发和商用。分发副本或实质性部分时，请保留版权声明和完整许可。

第 2 条明确排除 Anthropic 及条款定义的其他相关方，未向这些主体授予访问、抓取、索引、训练或评测等权限。对 Claude、Claude Code 和自动化工具的适用范围见第 2(a)(iii) 条。第 2(c) 条允许独立用户为自身的非 Anthropic 目的选择工具，同时保留对 Anthropic 自身使用的限制。

内嵌 ACI 适用[独立许可](services/aci/LICENSE)。第三方代码、依赖、运行时、模型和上游补丁中的原有内容遵循各自的许可。壁纸、图标和品牌标识另行核实授权，详见[发布检查](docs/GITHUB.md#日常变更与发布)。
