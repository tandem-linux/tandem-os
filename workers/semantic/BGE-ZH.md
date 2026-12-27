# 本地中文文稿检索复验

用真实的 BGE-small-zh-v1.5 量化模型做一次前后对照。六个未直接复用原词的中文问题中，目标文档排首位的数量从 0 增加到 6。启用后每次搜索的中位耗时增加约 5.4 毫秒，模型进程的峰值常驻内存约 59.4 MiB。建议继续由用户选择是否启用。

本页记录首轮短文实验。后续 [长文分段检索](LONG-DOCS.md) 单独记录了独立散文、重复模板、误匹配和索引成本。

## 如何复现

在项目根目录执行。需要 Linux、Python 3.9 以上、procps 和已构建的 `apps/desktop/tandem-indexd`、`apps/desktop/tools/semantic-worker`。依赖与运行方式见 [桌面语义检索说明](../../apps/desktop/SEMANTIC.md)。如果 Qt 库使用便携布局，可设置 `TANDEM_QT_RUNTIME` 指向包含 `lib/` 和 `plugins/` 的目录。

第一步明确请求下载约 16.4 MB 的公开归档。若已有同一版本的归档，将 `--download` 换成 `--archive /路径/模型.tgz` 即可全程离线。使用空目录，解包后占约 24.2 MB。不会自动改动当前桌面或服务配置。

```sh
models="$(mktemp -d)"
python3 -B workers/semantic/bge_zh.py --download "$models"
python3 -B workers/semantic/benchmark.py --models "$models" --rounds 5 > bge-zh-5.json
```

复验结束后可删除本次专用的临时模型目录。要在桌面上持续使用，请按桌面语义检索说明另设私有、稳定的模型路径，并将它放在文件索引范围之外。

### 检查结果

打开 `bge-zh-5.json` 查看 `model_sha256`，与下表核对。检查 `semantic.vectors.doc` 为 6、`semantic.vector_dimensions.doc` 为 512。可用以下命令重放本次样本的成功条件。若检索排序改变，先查看 `rankings` 下的逐项名次及 `target_reasons`。

```sh
python3 -B - bge-zh-5.json <<'PY'
import json, sys
from workers.semantic.bge_zh import ONNX_SHA256, VOCAB_SHA256
with open(sys.argv[1], encoding="utf-8") as source:
    report = json.load(source)
assert report["dataset"] == "tandem-zh-v1"
assert report["status"] == "user_supplied_encoders"
assert report["model_sha256"] == {"text/model.onnx": ONNX_SHA256, "text/vocab.txt": VOCAB_SHA256}
base, trained = report["baseline"], report["semantic"]
assert report["rounds"] == 5 and base["latency"]["requests"] == trained["latency"]["requests"] == 130
assert not base["vectors"] and trained["vectors"] == {"doc": 6}
assert trained["vector_dimensions"] == {"doc": 512}
assert base["rankings"]["paraphrase"]["ranks"] == [None] * 6
assert trained["rankings"]["paraphrase"]["ranks"] == [1] * 6
assert trained["target_reasons"]["文稿语义"] == 6
for result in (base, trained):
    assert result["rankings"]["literal"]["ranks"] == [1] * 6
    assert result["rankings"]["image_to_image"]["ranks"] == [1] * 6
    assert result["rankings"]["text_to_image"]["ranks"] == [None] * 8
print("BGE 中文文稿检索复验通过")
PY
```

## 本次记录

Debian 13 x86-64，ONNX Runtime CPU 1.21.0，C++ 单线程推理。通过本机 Unix 套接字连接临时启动的真实 `tandem-indexd`。两组各用独立的用户目录和 SQLite 索引。仅使用项目的 6 份中文短文、2 张壁纸、6 个浅色图标。以 6 个深色图标作为图搜图探针。关闭 OCR。没有读取用户文档。

| 指标 | 默认检索 | 启用文本 BGE |
| --- | ---: | ---: |
| 正文原词首位命中 | 6/6 | 6/6 |
| 中文改写首位命中 | 0/6 | 6/6 |
| 中文描述找图首位命中 | 0/8 | 0/8 |
| 深色图标找浅色版本首位命中 | 6/6 | 6/6 |
| 索引 14 个文件，毫秒 | 89.206 | 446.131 |
| 全部查询 p50 / p95，毫秒 | 0.397 / 1.297 | 5.805 / 8.805 |
| 仅中文改写 p50 / p95，毫秒 | 0.315 / 0.588 | 6.549 / 10.986 |
| 索引进程峰值常驻内存，KiB | 23,712 | 24,192 |
| 编码器进程峰值常驻内存，KiB | 未启动 | 60,836 |

26 个独立查询各有一个目标，按首轮排名评估准确性。重复 5 轮用于计时，每组共 130 次请求。索引耗时包括模型首次加载，计算文件哈希时可能已预热操作系统缓存。每发送 100 次查询等待 1.01 秒，以遵循索引服务的连接限流，等待时间不计入请求往返耗时。两组约 1 秒空闲采样都未观察到 CPU 时钟增量或写盘，这个时间窗口无法说明长期功耗。

例如，查询「夜间摄影技巧」可找到包含「拍摄星空要远离城市灯光，使用三脚架并延长曝光」的文档。所有改写命中的原因均为「文稿语义」。未启用图文模型，图标匹配来自颜色与构图。样本少且主题区分明显，尚未评估长文、相似主题干扰、无关问题误召回、真实照片或大目录。运行 `--smoke` 只会构造算子测试图，报告中的 `semantic` 保持为空。

## 模型来源与许可

固定数据包为 [@lemoncat7/dsh-companions-bge-small-zh 1.0.0](https://registry.npmjs.org/@lemoncat7/dsh-companions-bge-small-zh/-/dsh-companions-bge-small-zh-1.0.0.tgz)。包内清单标明源为 [Xenova/bge-small-zh-v1.5](https://huggingface.co/Xenova/bge-small-zh-v1.5/tree/75c43b069aac4d136ba6bc1122f995fedcfd2781) 的 `onnx/model_quantized.onnx` 和 `tokenizer.json`。本次直接验证 npm 归档及其内容，未独立从 Hugging Face 下载上游副本比对。下列哈希用于复验相同的字节内容。

| 对象 | 校验值 |
| --- | --- |
| 归档 npm integrity | `sha512-eP8YLZQKd9cWGXOq9EKVXyWJdQ+V1wHw+lhYXcr3vs5rFDLH3vGkzISGzdP5IMaZEtpMFhJvxKYxuwHJxwxegg==` |
| model.onnx SHA-256 | `15b717c382bcb518ba457b93ea6850ede7f4f1cd8937454aa06972366cd19bcc` |
| tokenizer.json SHA-256 | `48cea5d44424912a6fd1ea647bf4fe50b55ab8b1e5879c3275f80e339e8fae26` |
| 导出 vocab.txt SHA-256 | `45bbac6b341c319adc98a532532882e91a9cefc0329aa57bac9ae761c27b291c` |

脚本在解包前核对归档长度及 SHA-512，再仅读取指定的普通文件。按 WordPiece 词元编号将 21,128 项词表写入 UTF-8 文本。保留 BAAI 模型的 MIT 许可、Google 词表的 Apache-2.0 许可、来源说明和清单。拒绝覆盖现有 `text/`，不运行 npm 或 JavaScript。工作进程与索引服务使用同一账号，只加载可信模型。仓库和结果报告均不分发模型权重。
