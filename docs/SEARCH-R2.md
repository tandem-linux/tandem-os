# tandem OS · 搜索与索引 R2

R2 延续预览二十和 R1。它解决了两个容易混淆的场景。用户撤销索引授权时，从该索引选出的照片也应从临时相册消失。用户在普通目录里手动选图时，清除另一份索引应保留这次手选。没有向 Agent 新增访问文件、查询索引或更改授权的权限。

## 在手机上看实录

打开交付目录里的 tandem-review.html，可离线切换明暗主题和跳转片段。也可以直接播放 indexed-light.mp4 或 indexed-dark.mp4。两份均为约 38 秒的独立 Wayland 实录，使用组装后的 R2 应用、真实 MCP 客户端、临时测试目录和隔离登录服务。录制时由第二个本地测试客户端清除授权，所以画面中不用打开第二个设置页。三段的接入、选图和审批均通过桌面输入完成。视频没有使用模型推理，真实 Qwen3 流程另行验证。

| 位置 | 观察点 |
| --- | --- |
| 00:06 | 在「最近修改」里选择两张图。审批卡显示「来自索引 · 撤权即移除」。约第 10 秒收回授权，审批卡和索引结果消失。迟到的点击无效 |
| 00:18 | 重新授权，确认临时相册并向上拖动。拖动使原有远端撤销失效。约第 25 秒撤权时卡片仍被移除，原回执不能恢复相册 |
| 00:32 | 从「个人文件」直接选择图片。清除另一目录的空索引，手动选择、审批和卡片均保留 |

两份均为 1440 × 810，H.264，静音。私有 Sway 使用软件渲染和减少动态效果设置。帧按实际采集时间编码为每秒 24 帧，可能重复。浅色采集 807 帧，深色采集 781 帧。帧率和撤权耗时仅用于本轮行为记录。

## 离线使用

主机目标为 Debian 13 amd64、Wayland。将预览二十原便携包和本次 pyz 放在同一个目录，无需先应用 R1。用交付清单核对增量，确认原包 SHA-256 为 `bce1e3dfcb12c67a69f2ff04e5f1e9d0e461be7cba51f015d8f04772a141e8b0`。

~~~sh
sha256sum tandem-os-4.1-preview20-linux-x86_64.tar.gz tandem-search-r2.pyz
python3 -IB tandem-search-r2.pyz
cd tandem-search-r2
TANDEM_INDEX_MODE=embedded ./run.sh --offline --fresh
~~~

程序只在新目录组装，不覆盖已有安装。原包的 1,134 个文件已逐项核对内容和执行标志，其中 16 个使用 R2 内容。两次生成的增量字节一致。未安装或更新系统服务，未打包 Qwen3 或 BGE 的权重。

首次体验建议使用单独测试账户及文件副本。`--fresh` 使用临时索引，文管仍操作真实文件。日常数据测试须退出旧桌面，停掉旧索引服务，并使用**同版**桌面和服务。R2 的独立索引协议为 v2，R1 及更早版本的客户端不能连接。便携包命令不会切换 systemd 服务。

有效的 R1 目录授权可在 R2 恢复。只有路径的旧配置需要重选。要回退，先在 R2 内清除测试索引，退出桌面和后台，再使用原目录的同版程序。旧版没有本次的请求检查，回退无法恢复已撤销的选择或相册。源码补丁以 R1 源码包为基准，已逐文件核对正向和反向应用。

## 验收范围

- **文件与索引**　两个客户端并用真实索引服务，每轮 15 项，三轮通过。过期查询、清除、选项、暂停、刷新、同路径重新授权和服务重启等情形均覆盖。打开设置页到点确认之间，目录若被同名替换，需要重新选择。内置索引和后台服务分别在明暗两主题验证。
- **临时相册**　桌面先让窗口管理逻辑处理授权变化，再更新文件选区。相册保存自己的来源，撤销回执和相册可以分别失效。录屏中从发出清除请求到相关 MCP 客户端退出，浅色两次为 50 和 95 毫秒，深色为 23 和 109 毫秒。断开不会删除原图。对已确认的窗口布局，结束连接不会擅自恢复布局。
- **Agent**　组装包上另测真实本地 Qwen3 经 MCP 申请分屏和临时相册。本机确认后文件在左，手记在右，本机撤销后两窗恢复且卡片消失。推理中锁屏、审批取消、只读授权、单项执行和撤销均通过。常规相册流程还覆盖改选和同名替换。
- **搜索**　两版使用相同中文 Tesseract 与 BGE-small-zh-v1.5 INT8。12 张合成截图的原词和改写首位均为 11/12，6 道无关题均无返回。第 9 张「预约教练」仍漏检。另验证降级恢复 12 条、关闭 OCR 再升级不恢复识别结果。颜色与构图 8 组样本通过。合成数据不代表真实相册准确率。
- **回归**　主仓 scripts/check.sh、离线组装、隔离设备服务、独立 ACI 和客户端 SDK、Qt 只读选区、D-Bus、UDS、MCP 通过。CI 增加对 Shortcuts 脚本和实验补丁路径的触发，并运行本地缓存测试。已检查工作流语法，未在远端触发 CI。

## 成本

本机使用 20 个目录、2,000 份临时文稿，轮换先后顺序做四轮。每轮查询预热两次，再测 20 次，每次有 100 条结果。下表给出各轮对应指标的中位数，关闭 OCR 和模型。

| 项目 | R1 | R2 |
| --- | ---: | ---: |
| 首次建库 | 875.13 ms | 947.14 ms |
| 再次扫描 | 46.54 ms | 32.80 ms |
| 查询中位数 | 7.26 ms | 6.47 ms |
| 查询 P95 | 10.25 ms | 8.56 ms |
| 数据库主文件 | 1,011,712 B | 1,011,712 B |

建库中位数上升约 8.2%。两版各轮查询区间重叠，样本量不足以判断稳定提速。R1 历史大样本的文稿数量不同，请用本表同机对照。

## 从源码复验

在已准备依赖的独立测试账户、源码根目录执行。按 docs/AGENT.md 准备并导出 TANDEM_AGENT_NODE、TANDEM_AGENT_PYTHON、TANDEM_AGENT_MODEL_DIR。准备同一用户可运行的私有 Sway、Qt 5.15、grim、FFmpeg 和本机模型环境。R1_INDEXD 指向 R1 的服务程序，PREVIEW20_INDEXD 指向预览二十原版。未指定输出时仅测试，不录屏。

~~~sh
./build.sh --agent
./build.sh --gateway
bash scripts/check.sh
python3 -B services/indexd/queue_test.py
python3 -B services/indexd/grant_test.py --legacy "$PREVIEW20_INDEXD"
python3 -B services/indexd/identity_bench.py --before "$R1_INDEXD" --folders 20 --rounds 4
bash apps/desktop/tests/ocr-search.sh --embedded --index-grant
bash apps/desktop/tests/ocr-search.sh --index-grant
python3 -B workers/semantic/screen-search.py --before "$R1_INDEXD" --round-trip \
    --models "$TANDEM_SEMANTIC_DIR" --worker "$TANDEM_SEMANTIC_WORKER" --screens "$SCREENS"
TANDEM_MCP_SANDBOX=1 bash apps/desktop/tests/window-actions.sh local
TANDEM_MCP_SANDBOX=1 bash apps/desktop/tests/window-actions.sh album
OUT=$(mktemp -d)
for theme in light dark; do
    TANDEM_MCP_SANDBOX=1 TANDEM_TEST_INDEXED_ALBUM=1 TANDEM_TEST_THEME="$theme" \
        ALBUM_MOVIE="$OUT/indexed-$theme.mp4" bash apps/desktop/tests/window-actions.sh album
done
python3 -IB apps/desktop/tests/review-indexed.py "$OUT"
python3 -IB scripts/search-update.py "$OUT/tandem-search-r2.pyz"
~~~

重新录制时按实际画面调整回放脚本的 --light 和 --dark 三个时间点。交付中的 evidence.json 含测试摘要、媒体哈希、逐轮数据和源码变化清单。

## 尚待验收

本次只涉及自有应用和临时会话。niri 仍是已做隔离实测的 Rust 窗管候选，用户记得的具体项目身份未确认。Shortcuts 完整纯 Wayland 图形构建、自然照片物体语义、实体 GPU 和多屏、SDDM 登录解锁与睡眠、真实网络蓝牙及挂载设备仍待验。没有替换日常窗管，没有发布远端版本。
