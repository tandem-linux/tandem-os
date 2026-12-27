# 中文长文检索的独立测试

**保留预览五的分段和排序，语义检索继续按需开启。** 新增的 20 篇古文上，调整分段后开头的首位命中从 13 篇降到 10 篇。虽然现代散文的开头恢复了一题，重复模板的中后段却合计少命中 11 题。两种材料的结果方向不同。

## 语料与判断标准

[新试题](classics.py) 覆盖《论语》20 篇。按原段落拼接，每篇独立存成一个不含标题的编号文件，正文不超过 2,048 个 UTF-16 单元。每篇开头、中段、末段各选一个出处，按原文字数三等分检查位置。用现代中文改写，提问不包含定位用的标注字段，检索目标是整篇文稿。问题不逐字出现在目标文中。另设 15 个与文史相关、语料中没有相应内容的问题，以及 15 个无关的现代生活或技术问题。

第一轮在查看排名前固定题目、目标、候选分段算法。脚本校验语料 SHA-256 和问题、目标、分组顺序的 SHA-256。题目由项目作者根据出处编写，未独立双人标注。语料公开，不能排除训练数据重合。古文跨时代改述是压力测试，结果不能代表日常文稿。后续的分数校正使用同一批题，属于探索性复测。

使用 [同一量化 BGE](BGE-ZH.md)、ONNX Runtime 1.21 CPU、真实 C++ 工作进程、真实 `tandem-indexd` 套接字和 SQLite。每组从空目录开始。无个人数据、外发请求或用户桌面连接。维持相似度严格大于 0.45 的筛选标准。首位和前三位按预先指定目标计算，未返回计作未命中。负例只要返回任何文稿即计一次误命中，另列总条目数，越低越好。

## 召回和负例

| 版本 | 开头首位 | 中段首位 | 末段首位 | 总首位 | 总前三位 | 文史负例有结果 | 现代负例有结果 | 负例返回总条目 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 原始单段 | 13/20 | 4/20 | 2/20 | 19/60 | 28/60 | 4/15 | 0/15 | 53 |
| 预览五 | 13/20 | 4/20 | 3/20 | 20/60 | 26/60 | 5/15 | 0/15 | 58 |
| 保留原首段 | 10/20 | 8/20 | 4/20 | 22/60 | 31/60 | 4/15 | 0/15 | 57 |
| 按段数校正 | 9/20 | 6/20 | 2/20 | 17/60 | 23/60 | 3/15 | 0/15 | 44 |

**原始单段**最多取前 510 个正文词元。**预览五**把长文平分成 2 到 5 段，相邻两段重复 64 个词元，按最高余弦分排序。**保留原首段**让首段与单段版相同，余下内容尽量少分段，每段不超过 510 个词元，重叠不少于 64 个词元，尾段至少 256 个词元。即使首段向量与原版完全相同，其他文稿的新片段仍可能把它挤出首位。

**按段数校正**只替换预览五的多段汇总方式。记各段余弦分为 s，取 `log(mean(exp(√d × s))) / √d`，d 直接取向量维度 512。权重在试验前固定，没有搜索参数。这种计算保持单段分数不变，当只有一段高分时会降低总分，可能同时拒绝真实命中。没有与上一种候选组合使用。

## 成本

| 版本 | 20 篇向量数 | 冷索引时间 | 90 次请求 p50 / p95 | 工作进程峰值内存 |
| --- | ---: | ---: | ---: | ---: |
| 原始单段 | 20 | 4,139 ms | 10.84 / 46.84 ms | 97,472 KiB |
| 预览五 | 65 | 6,200 ms | 7.51 / 12.35 ms | 92,084 KiB |
| 保留原首段 | 55 | 5,387 ms | 6.39 / 14.44 ms | 99,612 KiB |
| 按段数校正 | 65 | 5,495 ms | 8.12 / 14.06 ms | 100,284 KiB |

计时包含首次加载模型，每种配置各测一轮，操作系统页缓存和共享 CPU 负载会变化，不能据此判断查询延迟是否稳定改善。分段带来的索引工作量可以通过实际向量数直接核对。

## 已有现代中文题回归

原始说明见 [LONG-DOCS.md](LONG-DOCS.md)。四篇散文有 12 个正例和 6 个负例。模板文三轮轮换包含 18 个不同正例和 6 个不同负例，各重复三次。按测试请求计数，不将重复问题视为独立样本。

| 版本 | 散文首位，开头 / 中段 / 末段 | 散文负例有结果 | 模板文首位，开头 / 中段 / 末段 | 模板文负例有结果 |
| --- | --- | ---: | --- | ---: |
| 预览五 | 2 / 4 / 3 | 2/6 | 18 / 17 / 18 | 3/18 |
| 保留原首段 | 3 / 4 / 3 | 2/6 | 17 / 11 / 13 | 2/18 |
| 按段数校正 | 2 / 4 / 3 | 1/6 | 12 / 11 / 10 | 0/18 |

按段数校正让模板的负例全部不再返回结果，同时首位命中也从 53/54 降到了 33/54。古文文史类误命中从 5 题降到 3 题，仍返回了 44 条无关记录。两次预览五古文对照的每道题目标名次和负例返回数完全一致。两种实验改动均未进入生产。

## 复验

使用 [chinese-poetry 的《论语》](https://github.com/chinese-poetry/chinese-poetry/tree/master/论语) 公开整理本，项目 [MIT 许可](https://github.com/chinese-poetry/chinese-poetry/blob/master/LICENSE)，Copyright (c) 2016 JackeyGao。仓库保留定位短语和自行编写的现代问题，完整原文在本地另备。上游分支可能更新，脚本拒绝不同字节的文件。

- 语料 `lunyu.json` SHA-256 为 `bc336a3839706377892719db44c48a09794a493190535a42bf1c7d4c4233e96c`。
- 本次查阅的许可文件 SHA-256 为 `c195319aeaa3ffcbe16aa5d26eec19eae5a42f84337dd2b3dc3c9d5ccbbd6507`。
- 题目与目标清单 SHA-256 为 `d12705116b30ff5a5ae687b789df2d91477b6213e957b4e7f47349d3928d6591`。

在仓库根目录操作，准备 [固定模型](BGE-ZH.md) 并把 `models` 设为其目录。按 [长文构建方法](LONG-DOCS.md) 先构建当前生产进程。以下第一步仅用于取公开文本，可换成手头的相同文件。运行评测本身无需网络。

```bash
root=$PWD
work=$(mktemp -d)
curl -fL 'https://raw.githubusercontent.com/chinese-poetry/chinese-poetry/master/%E8%AE%BA%E8%AF%AD/lunyu.json' -o "$work/lunyu.json"
sem=$root/workers/semantic
python3 -IB "$sem/classics.py" --corpus "$work/lunyu.json" --models "$models"
```

以下两份补丁仅供复验。只在仓库外的临时副本执行。服务和工作进程的原始构建均不加载这两个补丁。

```bash
set -eu
mkdir -p "$work"/{apps/desktop,services/indexd,worker}
cp "$root"/apps/desktop/{build.sh,FileKind.h} "$work/apps/desktop"
cp "$root"/services/indexd/*.{cpp,h} "$work/services/indexd"
cp "$root"/workers/semantic/{semantic-build.sh,semantic-worker.cpp} "$work/worker"
(cd "$work/worker" && git apply "$root/workers/semantic/heldout-candidate.patch" && bash semantic-build.sh "$work/candidate")
(cd "$work/services/indexd" && git apply "$root/workers/semantic/heldout-score.patch")
bash "$work/apps/desktop/build.sh" --service-only
preview=$root/apps/desktop/tandem-indexd
worker=$root/apps/desktop/tools/semantic-worker
for variant in candidate score
do
  if [ "$variant" = candidate ]; then
    flags=(--models "$models" --worker "$work/candidate" --indexd "$preview")
  else
    flags=(--models "$models" --worker "$worker" --indexd "$work/apps/desktop/tandem-indexd")
  fi
  python3 -IB "$sem/classics.py" --corpus "$work/lunyu.json" --preview "$preview" "$worker" "${flags[@]}" > "$work/$variant-classics.json"
  python3 -IB "$sem/long_docs.py" --prose "${flags[@]}" > "$work/$variant-prose.json"
  python3 -IB "$sem/long_docs.py" "${flags[@]}" > "$work/$variant-paired.json"
done
```

`classics.py` 默认把被测结果写在 `current`。首段对照原始记录使用 `--label candidate`。如保留原始单段服务与工作进程，可用 `--original /旧版/tandem-indexd /旧版/semantic-worker` 复放旧版。对现代语料增加 `--before-indexd "$preview" --before "$worker"` 可在同一次运行复验预览五。

- 保留原首段对照的[古文](heldout-classics.json)、[散文](heldout-prose.json)、[模板文](heldout-paired.json)。
- 按段数校正对照的[古文](score-classics.json)、[散文](score-prose.json)、[模板文](score-paired.json)。
- 实验补丁包括[分段](heldout-candidate.patch)和[汇总](heldout-score.patch)。
