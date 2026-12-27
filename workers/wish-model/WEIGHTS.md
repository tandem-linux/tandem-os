# 许愿界面的本地 Qwen3 权重

[prepare.py](prepare.py) 从本机已有的 6 个 npm 压缩包复原一份 Qwen3-0.6B Q4_K_M 权重。使用 Python 3.11 以上标准库。只读取输入目录，不联网、不调用 npm、不执行包内脚本，也不会自动启动推理或开通任何系统权限。权重与推理运行时分别准备，模型和归档均不入 Git。

## 核对来源

- 原模型为 [Qwen/Qwen3-0.6B](https://huggingface.co/Qwen/Qwen3-0.6B)。[上游许可证](https://huggingface.co/Qwen/Qwen3-0.6B/blob/main/LICENSE)为 Apache-2.0。
- 模型来源清单指向 [Unsloth 量化版的固定提交](https://huggingface.co/unsloth/Qwen3-0.6B-GGUF/blob/50968a4468ef4233ed78cd7c3de230dd1d61a56b/Qwen3-0.6B-Q4_K_M.gguf)。本次验证使用 TriPilot 分片，未另行下载上游整份权重。
- 归档来自 npm 公共源，以下链接指向各自的固定版本元数据。程序固定了 6 个归档的长度与 dist.integrity 中的 SHA-512 摘要。每个权重分片及整份 GGUF 的 SHA-256 取自主包内的 provenance.json，整份摘要同时固定在验证脚本中。校验可以发现文件与固定版本的差异，不代表对上游发布者的独立签名认证。

| 归档来源 | 允许的本机简名 | 归档字节 | 权重字节 |
| --- | --- | ---: | ---: |
| [清单 0.1.0-alpha.1](https://registry.npmjs.org/tripilot-model-qwen/0.1.0-alpha.1) | meta.tgz | 5715 | 0 |
| [分片 1](https://registry.npmjs.org/tripilot-model-qwen-part-1/0.1.0-alpha.1) | tripilot-model-qwen-part-1.tgz | 75559802 | 80000000 |
| [分片 2](https://registry.npmjs.org/tripilot-model-qwen-part-2/0.1.0-alpha.1) | tripilot-model-qwen-part-2.tgz | 77956934 | 80000000 |
| [分片 3](https://registry.npmjs.org/tripilot-model-qwen-part-3/0.1.0-alpha.1) | tripilot-model-qwen-part-3.tgz | 78486301 | 80000000 |
| [分片 4](https://registry.npmjs.org/tripilot-model-qwen-part-4/0.1.0-alpha.1) | tripilot-model-qwen-part-4.tgz | 78499835 | 80000000 |
| [分片 5](https://registry.npmjs.org/tripilot-model-qwen-part-5/0.1.0-alpha.1) | tripilot-model-qwen-part-5.tgz | 75495328 | 76705472 |

也接受 npm 归档原名，如 `tripilot-model-qwen-0.1.0-alpha.1.tgz` 和 `tripilot-model-qwen-part-1-0.1.0-alpha.1.tgz`，其余分片依次编号。同一归档只能存在一种命名。工具拒绝符号链接、重复候选、版本不符、类型或校验异常的归档。无需安装 tripilot-runtime。

## 离线复验和组装

在仓库根目录执行。示例假设输入目录和目标父目录已存在。目标是主仓及归档目录之外的全新私有目录，文件系统必须支持硬链接。建议留出至少 450 MiB 可用空间。程序先完整校验每个压缩包，再按清单顺序流式读取分片，一次只保留一份压缩包快照。

~~~bash
archives="$HOME/model-cache/qwen3-parts"
output="$HOME/models/tandem-qwen3"
python3 -IB workers/wish-model/prepare.py --archives "$archives" --check
python3 -IB workers/wish-model/prepare.py --archives "$archives" --output "$output"
sha256sum "$output/Qwen3-0.6B-Q4_K_M.gguf"
~~~

第一条 Python 命令只校验。第二条在目标父目录的临时位置组装，复验全部摘要后新建目录，先保留 LICENSE、NOTICE、provenance.json，再发布模型文件。已存在的目标不会覆盖。分发时请一起保留许可和来源信息。

| 文件 | 长度 | SHA-256 |
| --- | ---: | --- |
| Qwen3-0.6B-Q4_K_M.gguf | 396705472 | `ac2d97712095a558e31573f62f466a3f9d93990898b0ec79d7c974c1780d524a` |

## 本轮结果

只读校验与独立目录组装均通过，使用 cmp 对比此前经校验的本地权重，逐字节一致。已验证拒绝覆盖已有目标、拒绝在输入目录内输出、拒绝等长损坏的主包。损坏测试使用单独副本。

另用 Node.js 24.22.3 与官方 [node-llama-cpp](https://github.com/withcatai/node-llama-cpp) 及 @node-llama-cpp/linux-x64 3.22.5 在内存盘进行 CPU 试跑。安装时禁用生命周期脚本，使用预编译 CPU 后端，3 线程、2048 词元上下文和受限 JSON 语法。两次独立提示分别返回「落日之旅」双列和「春日市集」单列，各包含原提示的三项。此结果只验证模型载入和结构化推理，不能代表实际 A2UI 热更新质量或真实硬件性能。
