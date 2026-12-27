# tandem OS 4.1 · 预览二十一

本阶段交付 Debian 13 amd64 上可运行的 Wayland 桌面、安装包、源码和录屏。它包含预览二十之后的 R1 至 R4。用于开发和演示，安装需要现有 Debian 系统。未提供可引导 ISO。

## 先看效果

| 文件 | 内容 |
| --- | --- |
| tandem-stage.html | 离线回放页，五个主题各有浅色、深色实录。每个片段注明实际录制的版本 |
| search-light.mp4、search-dark.mp4 | 本次从预览二十一便携包实际启动的文件窗口，可直接在手机上播放 |
| mixed-*.jpg、compact-*.jpg | 联合搜索与 700 × 230 文件窗口截图 |
| 历史演示/tandem-tour-*.mp4 | 完整交付 ZIP 内另附早期四段合集，展示窗框与 Dock、本机 Qwen3 分屏与相册、用户接管、双屏拖放。窗管片段是私有实验 |
| evidence.json、SHA256SUMS.txt | 实测数据和文件完整性校验。源码的 docs/ROADMAP.md 列出 12 项路线与边界 |

手机系统若不执行下载的 HTML，请直接播放 MP4。两套新录像是 1440 × 810、H.264、无声。运行环境为私有 Sway、软件渲染、独立用户目录，自动化驱动真实 Qt 窗口。编码帧率 24 fps，不能用于推断 GPU 性能。控制中心和电源片段使用隔离的设备与电源服务。

## 运行

便携包与 Debian 包二选一。在 Debian 13 amd64 的 Wayland 用户会话里，从交付目录执行以下命令。首次试用建议选便携包，避免替换已有安装。

```sh
tar -xzf tandem-os-4.1-preview21-linux-x86_64.tar.gz
cd tandem-os-4.1-preview21-linux-x86_64
TANDEM_INDEX_MODE=embedded ./run.sh --offline --fresh
```

首次启动使用临时配置。需要持久保存时去掉 `--fresh`。**文件操作会写入真实磁盘，请用副本演示。** 已有独立索引服务的用户，应一起更新桌面和 tandem-indexd 并重启服务，避免旧进程继续处理请求。服务端与内置线程不可同时写入同一份索引。Debian 包提供可选 Sway 会话，不自动设为默认。

```sh
sudo apt install ./tandem-os_4.1.0~preview21-1_amd64.deb
```

需额外安装 Tesseract 和中英文语言包才能读图中文字。语义搜索需另备 BGE-small-zh-v1.5 INT8、ONNX Runtime 以及模型配置。本机指令和画室的 Qwen3 权重也需另备。见源码 apps/desktop/SEMANTIC.md、docs/AGENT.md 和 workers/wish-model/WEIGHTS.md。安装包不内置权重，不会为这次检索自动从网络下载模型。演示优先使用 JPEG 或 PNG。WebP 需兼容的 Qt 解码插件，本包未附。

## 本阶段完成范围

- **窗口与桌面**　C++ / Qt Quick / QML 共用 B 版窗框、明暗材质、三色窗口按钮、菜单和 Dock。控制面板支持扫描、临时连接和配对流程。独立 Wayland 窗口、niri 和 Sway 的验证范围详见源码 platform/wayland-lab。
- **自有应用与 Agent**　Rust ACI、MCP、本机模型和 Qt 已做过分屏、选图生成临时相册、撤销和接管验证。选区和请求跟随授权对象，断联、切换会话或撤权后拒绝迟到的操作。画室限清单、列数和计时器等已支持组件。当前交付未宣称能生成任意应用，也没有接管第三方窗口。
- **文件与检索**　右键选择参考图后还可以输入文件名、拼音、截图原文或相关描述。文本匹配决定进入候选集的图片，参考图参与排序。点击清除文字保留参考图，移除图片保留查询。在搜索框按两次 Esc 可分步退出。切换标签页会恢复当前查询，撤销授权时清除相关的旧搜索。
- **权限边界**　新版桌面在选图时取得对象版本，服务读取前后分别核对。输入图像限制为 32 MiB 普通文件，排除符号链接。手动选中的外部参考图不会加入索引，也不授予相册权限。兼容协议 v2，老客户端不传 imageVersion 时，服务无法核对原始选图版本。

## 本次实测

| 检查 | 上版 R3 | 预览二十一 |
| --- | --- | --- |
| 12 张合成截图，原词精确排首位 | 10/12 | 12/12 |
| 同一批原词，允许语义补回 | 11/12 | 12/12 |
| 同一批问题换说法 | 11/12 | 11/12 |
| 6 个无关问题搭配参考图，返回空列表 | 0/6 | 6/6 |
| 不用模型的 17 项图文共同回归 | 8/17 | 17/17 |
| 选图版本正确、被替换、明确重选 | 不支持 | 3/3 |

R3 首次建库约 9.19 秒，新版重建约 10.88 秒。单轮 24 次热查询中位数分别为 5.433 和 5.422 毫秒，样本量不足以判断速度趋势。用真实 BGE 和 Tesseract 对同样的合成截图测试。补回的是「延长曝光」和「预约教练」的短尾行。第九张仍把「头盔」读作「头爸」，搜「学双板需要什么护具」未命中。总 OCR 预算为每图 5.5 秒，预算不足会跳过后续尝试，窄栏或菜单仍可能误拼。该组成绩不能代表真实照片检索。

两个配置相同的索引版本往返后，旧版识别结果可恢复，关闭 OCR 后再次升级未留下文字、全文命中或文字向量。使用 260 条已失效候选和全文排名第 261 的截图复测，目标文件未被截断。离线回归通过，含 ACI 操作回放、索引、设备、授权变更、进程退出与开机主题暂存检查。

包管理回测在独立用户、挂载、网络和 PID 命名空间及空 dpkg 数据库进行。预览二十至二十一共 25 个文件变化，降级后 1,117 个包文件及权限全部恢复，清除后剩余 0 个包文件，8 份包外测试文件全程未变。该测试跳过真实依赖安装，未改动宿主系统。便携包与原始预览二十加累计更新包的 1,134 个文件逐个核对内容和执行位。

## 维护与复验

- 完整源码 ZIP 包含本工作区的发行源码快照。差异补丁基于设备 R3 源码，先用 `git apply --check` 检查，应用后可用 `git apply -R` 还原。独立 Shortcuts 仓库、外部依赖、Qt SDK 与模型权重不在源码包里。
- 已有原始预览二十便携归档时才需要 tandem-images-r4.pyz。运行 `python3 -IB tandem-images-r4.pyz tandem-os-4.1-preview20-linux-x86_64.tar.gz tandem-images-r4` 可生成新目录。若已下载完整预览二十一，无需再叠加。
- 从源码根目录按 README 准备构建工具，运行下列命令。模型路径指向可信本机目录，SCREENS 指向 screen-fixture.sh 渲染的标准 12 张卡片。可在隔离测试账户使用，避免影响主会话。

```sh
bash apps/desktop/build.sh
bash scripts/check.sh
python3 -B workers/semantic/test_reference.py
python3 -B workers/semantic/screen-search.py --screens "$SCREENS" --models "$TANDEM_SEMANTIC_DIR" --worker "$TANDEM_SEMANTIC_WORKER"
bash apps/desktop/tests/ocr-search.sh --ocr-search "$SCREENS" --mixed-search --output "$REVIEW_DIR" --record-search
```

## 留待下一阶段

实体 GPU 与显示器、SDDM 登录、解锁和实际休眠唤醒，真实 Wi-Fi、蓝牙和其他设备，未指定的 Rust 窗管项目与外部宿主对接，真实照片图文模型及更大语料，Shortcuts 完整 GUI、远端 CI、正式发布与素材许可复核。当前版本没有新增 X11 会话。上述项目均未计为实机通过。
