# Qwen3 本机清单与 A2UI 热更新

这是可选的中文清单生成器。默认桌面继续使用内置规则。本机模式采用 Qwen3-0.6B Q4_K_M，默认用 CPU，3 线程，2048 词元上下文。独立预览可选 CUDA。模型根据中文请求决定清单标题、事项、列数，编辑时可调整列数与倒计时。界面只在当前自有窗口更新。任意应用生成、通用问答、执行脚本或系统动作均不在此模型接口内。

创建时请写明「清单」「待办」「购物单」「采购单」或「任务列表」。用引号标出标题，用顿号列出事项。例如「帮我整理“露营装备”清单：帐篷、睡袋、防潮垫」。修改时可以说「切成双栏」或「请保持现在的列数，只加 2 分钟倒计时」。只调整倒计时会保留当前列数。请一次使用一种时间单位，限 1 至 10,800 秒，支持阿拉伯数字与常用的一至九十九中文整数。

转换器会拒绝已识别的否定语句、不支持的布局、相互矛盾的修改和时长不符的模型回复。比如「不用加 30 秒倒计时」不会把双列改为单列。现有检查以有限的中文句式为准，组合表达和夹带其他操作的指令仍可能误判。被拒时界面可能只显示通用网关错误，请改成简短、正向的请求。平铺「手记」与「文件」属于独立的桌面助手能力。

[LICENSE-tandem](LICENSE-tandem) 适用于本项目的清单生成器代码。模型权重的 LICENSE、NOTICE 和来源记录与代码许可分开保存，详见[权重说明](WEIGHTS.md)。

## 准备一次

在 Debian 13 amd64 的可信本机目录操作。使用 Python 3.11 以上、Node.js 24、npm、curl、systemd-socket-activate 和可用的 tandem 桌面。已验证 Node.js 24.22.3 和 node-llama-cpp 3.22.5 的 Linux x64 CPU 预编译包。以下指令从源码根目录执行。如使用预览二安装包，将第一行改成 `source_dir=/opt/tandem/tools/wish-model`。先审阅 [模型来源](WEIGHTS.md) 和依赖锁文件。不要用 sudo 启动模型。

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

准备阶段从公开 npm 仓库取得分片和推理依赖，不会自动更改当前桌面或服务。归档在临时目录，确认组装完毕后可自行清理。输出必须是新目录，不会覆盖已有模型。若已有完整的 6 份归档，可直接指定 archives，跳过 npm pack。依赖目录也必须由可信用户控制，启动程序会执行其中的 JavaScript 和本地库。内存和存储需另计模型、推理库、解包及 npm 缓存。

## 启动

下面第一行走真实本机模型和 Go 网关验证一份 4 项采买清单，无需登录图形会话。第二行需在现有 Wayland 登录会话启动临时 Qt 桌面。深色可选 --theme dark。使用源码时需先编译原生桌面和 Go 网关。启动器在私有临时目录使用当前版本的适配器，只从 runtime 引用权重和 node_modules。已有模型目录中的旧版 server.mjs、planner.mjs 和 frames.mjs 不会覆盖新代码。

~~~bash
python3 -IB "$source_dir/replay.py" --runtime "$runtime" --theme light --check
python3 -IB "$source_dir/replay.py" --runtime "$runtime" --theme light --interactive
~~~

打开许愿画室，输入「做一个『落日之旅』清单，包括车票、相机、薄外套」。勾选车票，点击改造窗口，输入「改成两列，再加一个 6 秒倒计时」。可以再次切换勾选并启动计时器。用 Ctrl+Q 退出桌面，启动器正常结束时会关闭网关和模型，清除临时主目录。此模式没有启用日常 Agent、开机加载或持久保存。临时主目录无法隔离同一账户对实际磁盘的访问，请使用示例数据。

## 可选的显卡推理

在 Linux x86-64 主机的独立预览中，可让常驻模型进程使用 NVIDIA 显卡。虚拟机里用于桌面显示的 VirGL 不提供 CUDA。普通登录桌面的一次性助手继续在原有隔离环境中使用 CPU，不向其开放显卡设备。

| 启动参数 | 行为 |
| --- | --- |
| `--backend cpu` | 默认值。只使用 CPU |
| `--backend prefer-cuda` | 优先使用 CUDA。驱动或依赖缺失、显存不足、加载或预热失败时，在接受请求前尝试一次 CPU |
| `--backend cuda` | 必须确认 CUDA 且至少有一层已加载到 GPU。未满足时停止，适合核验 |

在有兼容 NVIDIA 驱动、CUDA Runtime 和 cuBLAS 的机器上，按「准备一次」使用新的模型目录，把 npm 命令的 `--omit=optional` 换为 `--include=optional`，保留 `--ignore-scripts`。本版锁定了 node-llama-cpp 3.22.5 及其 linux-x64、linux-x64-cuda 和 linux-x64-cuda-ext 依赖。已准备好的纯 CPU 目录也可用于测试回退。启动时不会下载依赖、编译 llama.cpp 或改变系统配置。

~~~bash
python3 -IB "$source_dir/replay.py" --runtime "$runtime" --theme light --check --backend prefer-cuda
python3 -IB "$source_dir/replay.py" --runtime "$runtime" --theme light --interactive --backend cuda
~~~

若三个 CUDA 13 运行库不在系统加载器的搜索路径，可追加 `--cuda-lib-dir /绝对路径/nvidia/cu13/lib`。只指向可信来源的本机目录。启动器仅给该模型进程及其子进程设置库路径。不要把运行库、模型或缓存加入 Git。

启动器会先用固定的合成请求预热 CUDA。首次运行时驱动可能要编译内核并在当前用户的缓存中写入数据。看到 `backend`、`gpuLayers` 和 `fallback` 后再判断实际运行方式。`ready_ms` 包括加载权重和首次预热，`gateway_ms` 是经过本机网关并核对四个清单项的用时。收到用户请求后不会因为生成失败或超时而改用其他设备重发。进程被强制终止或底层驱动崩溃时请改用 CPU 再启动。

## 数据和安全边界

- Node 适配器启动前重新校验 GGUF 摘要，关闭自动编译，监听随机回环端口。仅接受带有本次临时凭据的 POST，拒绝带 Origin 的请求。只允许一个任务，超过 38 秒或断开时中止生成。推理阶段无远端模型请求。它没有系统级网络或文件沙盒。
- 桌面与 Go 网关之间使用权限 0600 的临时 Unix 套接字。模型凭据只用于服务进程。网关收到当前窗口的提示、组件和状态。Node 适配器只向模型传入提示和固定的清单创建或编辑说明。模型不会收到用户数据绑定、路径、窗口标识或其他窗口数据。不可在提示中输入敏感资料。
- 模型返回受限 JSON。可信转换器生成控件 ID 和数据绑定。收到完整标题后先下发 surfaceUpdate 与 beginRendering，余下事项通过校验后逐行下发。编辑只替换根布局和计时器，保留勾选与原有 ID。模型无权指定 QML、动作、窗口标识或调用 MCP。无效输出、中断或取消会让网关和桌面放弃未提交的更新。模型失败不会暗中改用固定规则。

## 源码复验

~~~bash
node --test workers/wish-model/frames.test.mjs workers/wish-model/compute.test.mjs
python3 -IB workers/wish-model/generalize.py --runtime "$runtime"
python3 -IB workers/wish-model/replay.py --runtime "$runtime" --theme light --repeat 3
python3 -IB workers/wish-model/replay.py --runtime "$runtime" --theme dark --repeat 3
scripts/review-wayland.sh light /tmp/tandem-review "$runtime"
scripts/review-wayland.sh dark /tmp/tandem-review "$runtime"
~~~

计时回放使用隔离 Wayland 测试桌面及源码测试驱动。录屏脚本自行建立无头 Sway，会额外停留并启动倒计时。桌面包仅包含交互和自检入口。六次计时均观察到首个窗口仍在生成且尚无勾选项，随后三项完整可操作。复验数据及限制见源码 docs/PREVIEW-4.1.2.md。

## 中文指令、拒绝和中断实测

`generalize.py` 使用当前源码、已构建的 Go 网关、Qt 的 offscreen 平台与软件渲染，无需显示服务器。用 `--desktop` 指定其他桌面构建目录，便携环境可用 `TANDEM_QT_RUNTIME` 指定 Qt 库。脚本创建临时主目录和独立模型进程，仅向自己启动的模型子进程发送 SIGKILL。在独立测试环境中运行，避免传入日常会话环境。测试脚本本身没有提供操作系统级沙盒。

在 Debian 13、Node.js 24.22.3、Qwen3-0.6B Q4_K_M 上完成两次回放。使用 bwrap 隔离网络、用户目录与桌面套接字，模型目录只读，Go 网关通过私有 Unix 套接字服务。先直接记录 17 条原始模型回复，再走适配器和真实网关。原始回复里「不要创建任何清单」仍然生成了同名清单，「改成三列」被模型解释成两列，「保持现在的列数，只加 2 分钟倒计时」被解释为单列和 120 秒。适配器在推理前限制请求范围，在推理后核对明确给出的列数、时长和按顿号列出的事项。对未授权修改的列数，始终沿用已有布局。

| 检查 | 实测结果 |
| --- | --- |
| 网关新建 | 6/6。核对标题、事项顺序、数据绑定和列数 |
| 网关编辑 | 7/7。核对分钟换算、中文秒数、计时器复用、列数和控件 ID |
| 否定及不支持操作 | 11/11 在推理前拒绝。单元测试确认不调用模型，网关返回错误且无界面帧 |
| 生成中终止模型 | 两轮均在标题已显示、勾选项尚未到达时终止。Qt 撤回临时窗口，手动重启模型后重试产生新的窗口 ID |
| 编辑中终止模型 | 两轮均在模型消耗 CPU 且 Qt 显示生成中时终止。原窗口、勾选及组件 ID 保持不变。手动重启模型并重试后，右列显示 02:00，同一勾选项可再次切换 |

[实测记录](generalization-results.json) 分列初次和扩展回放。表中网关计数来自扩展回放，已包含初次的 4 个新建和 4 个编辑样本。扩展时另加 4 条中文提示，另保留 1 条既有双列倒计时样例。拒绝效果来自适配器的检查。模型没有独立拒绝机制。编辑只在完整预测之后产生布局帧，此处终止覆盖等待推理时的失败，已有临时编辑帧之后的断流由桌面模拟流测试覆盖。两次重启由测试脚本执行，日常模式没有新增自动重试。小样本回归无法代表所有中文表达或生产设备性能。
