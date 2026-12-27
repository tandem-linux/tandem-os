# 虚拟机验收记录

本次在 Windows 的 Ubuntu WSL2 环境使用 QEMU 10.2.1 和 KVM，客体为 Debian 13.8 amd64、Linux 6.12.117。虚拟机从 QCOW2 自带的 EXTLINUX、内核及 initramfs 启动。默认没有网卡，未把宿主个人目录映射进虚拟机。测试使用 Qt 生成的示例图和独立写入层。

## 2026-12-27 手记与清单候选版

成品位于 `H:\tandem-linux\vm-dev\debian13-20261227-180509-Boqizu`。桌面包版本为 `4.1.0~preview21+vm20261227100529`，包含任务中心、Python 工作流 SDK 和离线助手。镜像内另装有本机 Qwen3、Fcitx5 拼音和图形辅助程序。

| 文件 | SHA-256 |
| --- | --- |
| `tandem.qcow2` | `05fbfbabe2472f0b66c5123a23b54cba8e1c02b8ffe39a1e7175fe3cfee5d817` |
| `tandem-desktop-vm.deb` | `a3bcda11d22dfddc694fb2f176d8142fac19e17d8263d1122e031eb9886ada06` |

磁盘通过 `qemu-img check`，WSL 和 Windows 分别验证了上述文件。构建时比较完整 `qml` 目录，成品清单中该目录的 71 项摘要均与工作区源码一致。复验命令为 `TANDEM_TEST_INPUT=1 bash gpu.sh task-test`，见 [开发说明](DEVELOPMENT.md)。

本轮测试写入层位于 `run-20261227-180704-cJfDKJ`。其中 `qt-renderer.log` 记录了桌面进程自身报告的 `virgl (D3D12 (NVIDIA GeForce GTX 1660 SUPER))`，与独立 Qt 探针一致。

同一镜像的干净写入层 `run-20261227-180935-2Qf7kW` 用于 Windows 交互。在 1440 × 900 的桌面上执行 `python -B graphics/check-display.py --cycles 5`。五次打开任务中心分别为 271、68、70、64、69 毫秒，关闭分别为 48、53、53、59、57 毫秒，中位数为 69、53 毫秒。测试计时到 Windows 解码出中央画面的首次明显变化为止，未包括最后的窗口绘制。首次打开有可感知的停顿。随后通过 `.\gpu.ps1 view` 打开开发版窗口并核验实际显示。参见[图形通道与计时方法](graphics/README.md)。

- `task-test.log` 记录了 Python 与 Rust 服务互调，以及测试工作流中的授权写入、超时、进程退出后恢复、重放拦截和逆序撤销。工作流测试使用临时数据。
- `06-review.png` 展示两张凭证的文字摘录和待创建的清单。交通凭证首行仍多识别了一个等号。`07-list.png` 和 `08-note.png` 分别记录许愿画室的两项清单和手记。二者共用同一任务标识。
- `09-recovered.png` 和 `10-undone.png` 记录完整关机、重新引导后的恢复和撤销。脚本确认启动标识改变、清单已归档、手记已移入废纸篓且三张原图摘要不变。本轮未在两个产物上做人工编辑。
- 冷启动后，Qwen3 本机隔离推理和 A2UI 生成均通过。随后 `pinyin-test.log`、`pinyin-candidates.png` 和 `pinyin-committed.png` 记录 GPU 会话中输入 `wenjian` 后选择「文件」、精确核对上屏文字并切回英文的过程。

## 2026-12-27 GPU 与拼音开发验证

使用同一份验证盘 `H:\tandem-linux\vm-dev\debian13-20261227-175200-NcKTew\tandem.qcow2` 创建两个独立写入层。该盘沿用前一版桌面，包含本机拼音和图形工具，省略 Qwen3 权重。SHA-256 为 `121c8cbd002d3dac874dec28f6cc83a3a7694a660afa38ceb9de2b39721ba334`。构建与复验方式见 [开发说明](DEVELOPMENT.md)。

| 检查 | 结果 | 记录位置 |
| --- | --- | --- |
| GPU 桌面 | SDL offscreen + KVM。桌面 Qt 场景图和单独的 Qt 5 探针均报告 `virgl (D3D12 (NVIDIA GeForce GTX 1660 SUPER))`，OpenGL 4.2。普通用户能写显示端口，Guest Agent 端口仍只允许 root | `run-20261227-175317-hAN8jl/session-start.txt`、`gl-probe.log`、`desktop-VQAhILFr.png` |
| Windows 双向传输 | `graphics/check-display.py` 成功接收首帧、打开任务中心和返回桌面。两次从发送按键到接收第一帧变化的本机样本为 36 ms、78 ms。这两次采样不代表平均延迟，也没有计入屏幕呈现时间 | 工作区 `.lab/gpu-review.png` |
| CPU 回归与中文输入 | 未附加显示通道时，Qt 探针报告 llvmpipe。搜索框内 Ctrl+空格切至拼音，输入 `wenjian`，空格提交，在客体内精确校验「文件」，再切回英文 | `run-20261227-175416-05FGdt/pinyin-test.log`、`pinyin-candidates.png`、`pinyin-committed.png` |

## 2026-12-27 离线模型版

成品位于 `H:\tandem-linux\vm\debian13-20261227-173459-G4mFi9`，桌面包版本为 `4.1.0~preview21+vm20261227093520`。磁盘 `tandem.qcow2` 的 SHA-256 为 `8e4277cd73faa00756d037836a532721e897bd3afbda118be513be656f479675`，已通过 `qemu-img check` 和 Windows、WSL 两端摘要校验。

- `run-20261227-173910-l6fcvI/task-test.log` 记录了 KVM 可用、普通用户会话、Python 和 Rust SDK 双向调用与拒绝、超时、取消等检查。任务中心从三张图中选出两张报销凭证，草稿展示两段中文摘录，保存后手记显示两个原图链接和「核对原图 0/2」。重启后撤销成功，三张原图校验值未变。此轮未勾选核对清单。
- `06-review.png` 和 `08-note.png` 中第一张凭证的 OCR 摘录开头多出一个等号。用户可以在保存前对照原图修改。当前测试检查流程与文件完整性，不保证识别文字逐字准确。
- 冷启动后以普通用户执行 `/opt/tandem/tools/local-assistant --studio --check`，本机隔离推理和 A2UI 生成均通过。另一独立会话 `run-20261227-173830-Elma8J` 也通过该检查。该目录下 `desktop-1798364351154451652.png`、`desktop-1798364372428025435.png` 分别展示本机助手和许愿画室的 Qwen3 入口。未给模型授予桌面操作权限。

## 复验方法

在 `tandem-distro` 目录执行 `.\vm.ps1 task-test`。脚本先创建全新的写入层。测试要求未授权索引、1440 × 900 分辨率和默认的三张合成图卡。测试期间保持虚拟机窗口关闭。若需要检查交互过程，请查看写入层目录的截图。

1. 通过 logind 验证普通用户的本地 Wayland 会话，通过 Sway IPC 核实 Qt 桌面窗口可见。记录内核启动标识和原图校验值。
2. 通过 QEMU 模拟键盘鼠标打开任务中心，取消默认提示的个人目录，改为只授权 `/home/tandem/Pictures` 并启用图片文字。选择内置的差旅报销例句。支持独立清单的版本选择「手记和核对清单」。
3. 检查 `04-approval.png`、`05-results.png` 和 `06-review.png`。三张图中应有两张报销凭证进入草稿。人工核对摘录中的文字和原图，特别留意混排、多行和低置信度的 OCR。
4. 确认保存后检查仅有一个任务和一条可撤销手记回执。若创建了独立清单，还要核对它与手记共用任务标识，且有两个复选项。完整关机，使用同一写入层再次启动，检查内核启动标识变化及任务回执恢复。
5. 撤销后确认存在一条撤销记录、没有活动回执，配对的清单已归档，三张源图校验值与启动前一致。脚本写入 `task-test.log`、启动标识、图片摘要和 10 张截图，配对时额外保存 `07-list.png`，并在退出时关机。

## 额外实测

以下项目使用各自的写入层，以便保持每份基础镜像原样。检查文件位于本机 `H:\tandem-linux\vm` 下。

| 检查 | 观察结果 | 记录位置 |
| --- | --- | --- |
| 正常重启和跨应用定位 | 手记显示两张原图引用，点击第二项后文件窗口选中住宿凭证。关机再启动后撤销成功，图片未改变 | `debian13-20261227-171527-5esEOv/run-20261227-171615-fqTvQz` |
| 模拟断电 | 保存第二份手记后，用 QMP 退出测试虚机，未执行客体关机。重新引导后 boot ID 改变，三张文件哈希、两项任务、一次撤销和一个有效回执均保留 | 同目录 `power-before.txt` 和 `power-after.txt` |
| 应用包升级 | 旧版桌面载荷先按同版本注册为 Debian 包，再用 dpkg 从 `4.1.0~preview21+vm20261227091527` 升级到 `4.1.0~preview21+vm20261227092434`。升级后普通用户桌面启动，原图哈希与任务回执数量不变 | 同目录 `upgrade-v1.txt`、`upgrade-v2.txt`、`after-upgrade.txt` |
| GTK 窗口 | 以普通 WSL 用户运行 QEMU。独立 Wayland 会话观察到可见的 QEMU GTK 窗口，KVM 已启用，客体桌面适应了动态分辨率 | `debian13-20261227-172426-7ZV6xh/run-20261227-172538-4NnSEO` |
| 较长中文 OCR | 两张报销图都能进入手记，多行内容和括号内文字出现错字。后续短句样本只用于演示。该组记录保留用于回归 | `debian13-20261227-172426-7ZV6xh/run-20261227-172654-mVjJ3z` |

## Windows 可见窗口

在独立写入层 `run-20261227-174136-ZZL46n` 启动图形虚拟机时，WSLg 连接中断。将客体输出调整到 1440 × 900 后，用 [Windows 查看器](viewer.pyw) 连接同一台虚拟机。在 Windows 上确认标题为「Tandem OS · Debian 13 | QEMU」的前台窗口显示完整桌面、任务中心、助手与 Dock。68 份 QML 和 JavaScript 资源的 SHA-256 与桌面工作区一致。

## 适用范围

模拟断电覆盖提交完成后的非正常关机。进程写入中断、宿主突然掉电、磁盘控制器缓存丢失仍需单独验证。包升级仅更新虚拟机内的桌面载荷。SDDM、实体显卡、物理显示器、实体锁屏解锁、电源管理和无线设备没有由本轮测试验收。GTK 测试使用 WSL 内的独立 Wayland 显示环境，未在用户正在使用的 Windows 桌面弹出窗口。
