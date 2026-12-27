# 中文描述找图的两套测试

从仓库根目录运行 [benchmark.py](benchmark.py)。默认仍输出 `tandem-zh-v1`，显式传 `--picture-set legacy` 与之等价。传 `--picture-set current` 后输出 `tandem-zh-v2`。每次只运行所选的一套。v2 只改图片描述和评测报告，检索逻辑、模型和筛选阈值沿用被测的索引服务。

## 样本核对

逐张核对了 [桌面资源](../../apps/desktop/assets) 中的两幅壁纸、六个浅色图标及各自的深色版本。v1 保留早期题目以便对照旧报告。当前设置图标画的是两根滑杆，启动器图标画的是圆形底上的两条斜带。两者与 v1 的题目不符。

| 索引文件 | 资源 | v1 查询 | v2 查询 |
| --- | --- | --- | --- |
| i0.jpg | wallpaper-light.jpg | 海岸边的悬崖 | 海岸边的悬崖 |
| i1.jpg | wallpaper-dark.jpg | 夜晚的雪山 | 覆盖积雪的山峰 |
| i2.png | icons/home.png | 房子图标 | 房子图标 |
| i3.png | icons/notes.png | 笔记本图标 | 带有手写笔迹的便签图标 |
| i4.png | icons/trash.png | 垃圾桶图标 | 垃圾桶图标 |
| i5.png | icons/settings.png | 齿轮图标 | 两根竖向滑杆图标 |
| i6.png | icons/files.png | 文件夹图标 | 文件夹图标 |
| i7.png | icons/launcher.png | 彩色方格图标 | 圆形底上的两条斜带图标 |

索引目录只包含六份中文短文和上述八个匿名文件。描述留在测试端，未作为图片文字写入索引。每道题仅有一个目标。另有六次用深色图标找对应浅色图标的查询，不把深色图标写入索引。每轮共 26 次查询。索引通过私有 Unix 套接字完成，使用新建的临时配置和 SQLite 数据库，关闭 OCR。

“文件夹图标”特意保留了类型歧义。旧解析器遇到“文件夹”就只查目录，提前排除了目标 PNG。检查这一题时，应把查询解析、候选筛选和排序分开验证。无图文模型的未命中无法单独证明解析是否正确。

## 离线复验

需要已构建的 tandem-indexd。算子检查和模型对照另需 semantic-worker 与 ONNX Runtime。便携 Qt 可通过 `TANDEM_QT_RUNTIME` 指定。测试目录须允许创建本地 Unix 套接字和索引，通常可选 `TMPDIR=/tmp`。使用新输出文件保留先前的报告。

~~~sh
python3 -B workers/semantic/benchmark.py --rounds 1 > v1.json
python3 -B workers/semantic/benchmark.py --picture-set current --smoke --rounds 1 > v2-smoke.json
python3 -B workers/semantic/benchmark.py --picture-set current --models "$MODELS" --rounds 5 > v2-local.json
~~~

最后一条使用已准备好的可信本地模型目录。仅有文本模型也可执行，详见[模型文件与本地转换](../../apps/desktop/SEMANTIC.md)。`--indexd` 与 `--worker` 可改用其他待测构建。基线和启用模型的两次运行使用相同文件与题目，独立建立索引。首轮记录名次，所有轮次统计耗时。

### 阅读 v2 报告

- `picture_manifest` 记录各题、匿名目标、资源名、目标和深色探针的 SHA-256。按字段名排序、用紧凑 UTF-8 JSON 序列化清单，得到 `picture_set_sha256`。本版为 `44e8f980128a2148894504c80b3f9489c9d39b2e5cbaff951b33bfe56cba5d60`。标签或图片发生变化时，脚本停止。更新资源后先重新审阅图片和描述，并为变更后的题集保留新的版本标识。
- `baseline.picture_results` 和启用模型时的 `semantic.picture_results` 分别记录每道题的查询、目标、名次、目标命中原因及总返回数。未命中时 `rank` 为 `null`。总返回数只能说明检索给出了几个结果。
- `picture_groups.wallpaper` 与 `picture_groups.icon` 分开统计题数、首位及前三命中个数。原有 `rankings.text_to_image` 继续提供总体命中率与平均倒数排名。
- `--smoke` 使用临时算子图。报告里只有基线计入排名，`smoke` 仅检查向量通路与资源消耗。使用真实图文模型时，先核对 `model_sha256` 中的 image/text.onnx、image/vision.onnx、image/vocab.txt 是否来自同一可信版本，再检查 `semantic.vectors.photo` 为 8、`vector_dimensions.photo` 与投影维度一致，以及逐题命中原因。仅有正确的向量数量无法证明模型理解图片。

## 本轮对照与范围

查询解析调整前，使用现有开发版索引服务和已校验的 [BGE 文本模型](BGE-ZH.md) 完成 v2 五轮对照。索引程序 SHA-256 为 `ac65868205e80343c83d5b038bdd17174168c6f781afe6adc932813eef18cb15`。普通检索与启用 BGE 后的首位命中分别如下。

| 类别 | 普通检索 | 仅 BGE 文本模型 |
| --- | ---: | ---: |
| 正文原词 | 6/6 | 6/6 |
| 中文改写 | 0/6 | 6/6 |
| 中文描述找壁纸 | 0/2 | 0/2 |
| 中文描述找图标 | 0/6 | 0/6 |
| 深色图标找浅色版本 | 6/6 | 6/6 |

本次只有六份文稿生成了 512 维模型向量。实际图文模型仍待验。图标和壁纸用于固定回归，不能据此估算个人相册的检索准确率。后续应在另一个获授权的离线照片集中保留无匹配查询、相似构图的不同主体和同主体的不同场景，按拍摄事件隔离调参与验收数据，分别报告召回率和无匹配查询的误返回率。
