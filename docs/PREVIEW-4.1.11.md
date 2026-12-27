# tandem OS 4.1 预览十一 · 用自己的话找截图

文件窗口现在可以从截图里的文字找线索。比如只记得「申请退还差旅费」，搜「如何申请退还差旅费的截图」会找到写着出差报销流程的那一张。点结果看识别出的原文与命中原因，再按空格查看原图。交付目录的 light.mp4 和 dark.mp4 分别记录两种外观。视频从索引完成后开始。

## 启用范围

中文识别用 Tesseract。语义搜索在本机调用 ONNX Runtime 和 BGE-small-zh-v1.5 INT8。安装包不带模型权重，也不会自己联网下载。准备 tesseract-ocr、tesseract-ocr-chi-sim、tesseract-ocr-eng 和 libonnxruntime1.21。下例假定已解开便携包，将 bundle 换成实际路径。已有完整模型目录可跳过导入步骤。导入只使用事先取得且符合固定摘要的归档。也可明确选择用 --download 替代 --archive 和其路径下载公开归档。

~~~sh
bundle=/opt/tandem
models="$HOME/.local/share/tandem-models"
python3 -IB "$bundle/tools/bge_zh.py" --archive /path/to/model.tgz "$models"
TANDEM_INDEX_MODE=embedded TANDEM_SEMANTIC_DIR="$models" "$bundle/run.sh" --windowed --offline
~~~

在文件窗口选择一个允许索引的文件夹，开启「图片文字」并保存。路径与开关由本机用户决定。模型目录应在范围之外。使用 systemd 用户服务时请按[模型配置](../apps/desktop/SEMANTIC.md)设置索引进程的环境。不要同时启动两个写入同一缓存的实例。

暂停会停用模型，缓存中已有的原词仍能找到。关闭图片文字并保存，等待刷新完成，缓存内可检索的 OCR 正文和向量会清空。取消索引目录后删除本地索引库。这些检查针对应用查询和 SQLite 逻辑内容，不承诺对存储介质安全擦除。

## 对照实验

用 Qt 生成 12 张中文文字卡片，统一用数字命名。用预览十的服务建库，再启动预览十一升级同一份缓存。两边均配置相同的文字模型和 OCR 语言包。对照语料、旧版结果和每条查询的排名随代码和 checks.json 交付。

| 查询 | 预览十 | 预览十一 |
| --- | --- | --- |
| 原词，正确图片排在首位 | 7/12 | 11/12 |
| 换个说法，正确图片排在首位 | 0/12 | 11/12 |
| 6 个无关问题 | 全部为空 | 全部为空 |

- 升级后热查询用时中位数 5.517 ms。旧版建库等待约 6.69 秒，新版迁移等待约 11.03 秒。计时从各自服务连接后开始，包含的工作不同，共享 CPU 负载也有波动。额外文字向量载荷为 6,336 字节，未计 SQLite 页、原文及搜索表。
- 漏掉的第 9 张包含「预约教练」，OCR 漏字。「学双板需要什么护具」也没找到该图。「交通发票」仍有次要误匹配。阈值在这批样本上调过，不能用这组数字推算真实相册的准确率。
- 「截图」限定在图片类型中搜索。系统没有判断一张图片是否真的来自截屏。没有载入图文模型，[新版图片对照](../workers/semantic/PICTURES.md)的无文字题仍为 0/8。颜色、构图和以图搜图各自单独测试。
- 新增的 [OCR 解析](../services/indexd/ScreenText.h) 先读稀疏文字的置信度，低置信度且预算允许时再试整块排版。原文命中优先。文字向量单独保存，保持原来的视觉向量与图片指纹。裁剪语义候选时忽略已失效、超出范围的文件，保留同分副本。

## 检索结果和缓存保护

1. [候选筛选测试](../workers/semantic/screen-limits.py)不使用模型。260 份文稿都写「发票」，另有一张发票截图在全文检索中排名第 261。对「发票的截图」先套用类别，再保留候选。另一组先暂停索引，再删掉 260 个较新的匹配文件。两组在内部修复前均为零结果，最终各找到唯一有效文件。结果返回前再次检查文件状态。
2. [清除失败测试](../services/indexd/clear_test.py)需要普通用户身份。缓存目录不可写时，清除返回失败，旧数据在磁盘上仍然存在。预览十一拒绝查询或重开旧库，恢复权限并重启后完成清除。测试还验证替换为符号链接的目录不会被误删。若配置目录本身无法写入，程序会拒绝开始清除。降级前请先完成待处理的清除，预览十不认识这个标记。
3. [跨版本测试](../workers/semantic/screen-search.py)使用同一份临时数据库跑预览十 → 十一 → 十 → 十一。回到预览十时核对 12 条图片记录和原词排名，随后在预览十关闭图片文字。升回十一时继续保持关闭，未恢复原文、全文索引行或文字向量。

## 从仓库根目录复验

准备 C++ 编译器、Qt 开发包、简体中文 Noto Sans CJK SC 字体、Python 3.11 以上和上述本机模型。用解包后的程序测试，模型目录只配置文字模型。若没有旧包，省略 --round-trip、--before 和旧程序路径即可只测当前版本。

~~~sh
work=$(mktemp -d)
prior=/path/to/preview10
export TANDEM_QT_RUNTIME="$bundle/runtime"
export TANDEM_SEMANTIC_DIR="$models" TANDEM_SEMANTIC_WORKER="$bundle/tools/semantic-worker"
bash workers/semantic/screen-fixture.sh "$work/screens"
python3 -IB workers/semantic/screen-search.py --screens "$work/screens" \
  --round-trip --before "$prior/tandem-indexd" --indexd "$bundle/tandem-indexd" \
  --models "$models" --worker "$TANDEM_SEMANTIC_WORKER" > "$work/results.json"
python3 -IB workers/semantic/screen-limits.py --indexd "$bundle/tandem-indexd" --image "$work/screens/01.png"
python3 -B services/indexd/clear_test.py --binary "$bundle/tandem-indexd"
bash apps/desktop/tests/ocr-search.sh --bundle "$bundle" --ocr-search "$work/screens" \
  --output "$work/media" --record-search
~~~

录屏另需 Sway、D-Bus、systemd-socket-activate、grim 和 FFmpeg 等。脚本建立独立无头 Wayland 会话和临时 HOME，禁用 XWayland。登录服务为模拟，Qt 测试程序驱动实际输入、选择、预览与退出。视频不代表显卡性能。

## 相关验证

- [MCP 关闭实验](MCP-END.md)记录了 42 个进程的对照结果。受控撤权或管理器退出时可以收到一条无载荷的工具变化通知。预览十的偶发记录没有保留原始字节，无法据此定性。
- [升级与回退](../platform/session/UPGRADE-CHECK.md)检查包文件与包外样本。[打包检查](RELEASE-CHECKS.md)列出两个归档摘要。模型和设备凭据均未入包。
- [总计划](ROADMAP.md)保留尚未验收的实体设备、原生窗管、外部项目接入、跨仓构建及发布事项。
