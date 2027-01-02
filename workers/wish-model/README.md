# Qwen3 本机清单与 A2UI 适配器

这是可选的中文清单生成适配器（Node.js + `node-llama-cpp` + Python 校验脚本），面向 A2UI 流式网关（`services/wish-gateway`）。默认采用 Qwen3-0.6B Q4_K_M，默认使用 CPU、3 线程、2048 词元上下文，独立运行时可选 CUDA。模型根据中文请求决定清单标题、事项、列数，编辑时可调整列数与倒计时。任意应用生成、通用问答、执行脚本或系统动作均不在此模型接口内。

创建时请写明「清单」「待办」「购物单」「采购单」或「任务列表」。用引号标出标题，用顿号列出事项。例如「帮我整理“露营装备”清单：帐篷、睡袋、防潮垫」。修改时可以说「切成双栏」或「请保持现在的列数，只加 2 分钟倒计时」。只调整倒计时会保留当前列数。请一次使用一种时间单位，限 1 至 10,800 秒，支持阿拉伯数字与常用的一至九十九中文整数。

转换器会拒绝已识别的否定语句、不支持的布局、相互矛盾的修改和时长不符的模型回复。

[LICENSE-tandem](LICENSE-tandem) 适用于本项目的清单生成器代码。模型权重的 LICENSE、NOTICE 和来源记录与代码许可分开保存，详见[权重说明](WEIGHTS.md)。

## 准备模型与依赖

在 Debian 13 amd64 的可信本机目录操作，需要 Python 3.11+、Node.js 24 与 npm。先审阅[模型来源](WEIGHTS.md)和依赖锁文件，不要用 `sudo` 启动模型。

~~~bash
source_dir="$PWD/workers/wish-model"
runtime="$HOME/.local/share/tandem-qwen3"
mkdir -p "$(dirname "$runtime")"
archives="$(mktemp -d)"
for name in tripilot-model-qwen tripilot-model-qwen-part-{1..5}; do
    npm pack --ignore-scripts --pack-destination "$archives" "$name@0.1.0-alpha.1" || break
done
python3 -IB "$source_dir/prepare.py" --archives "$archives" --output "$runtime" &&
    cp "$source_dir"/{package.json,package-lock.json,LICENSE-tandem} "$runtime/" &&
    npm ci --prefix "$runtime" --ignore-scripts --omit=optional --no-audit --no-fund
~~~

需要启用可选 CUDA 推理时，将 `--omit=optional` 替换为 `--include=optional`（保留 `--ignore-scripts`）。

## 数据和安全边界

- Node 适配器启动前重新校验 GGUF 摘要，关闭自动编译，监听随机回环端口。仅接受带有本次临时凭据的 POST，拒绝带 `Origin` 的请求。只允许一个任务，超过 38 秒或断开时中止生成。推理阶段无远端模型请求。
- 桌面客户端与 Go 网关之间使用权限 `0600` 的私有 Unix 套接字。模型凭据仅留在服务端进程，不写入仓库或客户端配置。
- 模型返回受限 JSON，由可信转换器（`frames.mjs` / `planner.mjs` / `compute.mjs`）校验并生成声明式组件帧，禁止输出任意代码、动作或调用 MCP。无效输出、中断或取消会让网关与客户端放弃未提交更新。

## 源码复验

~~~bash
node --test workers/wish-model/frames.test.mjs workers/wish-model/compute.test.mjs
~~~
