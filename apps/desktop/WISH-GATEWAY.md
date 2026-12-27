# 原生许愿网关

默认采用桌面内置规则。安装 4.0 的 Debian 包后，可在普通用户会话按需启用 Go 网关。需要 curl，网关的本地规则模式还需 Node.js 18 或以上。使用模型时请在用户服务的 wish.env 里配置可信提供方，详见 SERVICES.md。

~~~sh
systemctl --user daemon-reload
systemctl --user enable --now tandem-wish-gateway.socket
TANDEM_WISH_URL=unix /opt/tandem/run.sh --windowed
~~~

便携包开发者可在可信的单用户测试机上显式开启回环监听。此方式不校验调用者 UID，仅用于开发。先在应用目录运行第一条命令，再在同一目录的另一个终端运行第二条。旧版 Python 服务仅保留为源码测试对照。

~~~sh
./tandem-wish-gateway --listen 127.0.0.1:3000
TANDEM_WISH_URL=http://127.0.0.1:3000/api/wishes ./run.sh
~~~

画室右上角会显示「许愿网关」。选定窗口后，客户端会把描述、这个窗口扩展的组件与数据发送给配置的地址。文件列表、手记正文和其他窗口不在请求内。访问本机可使用 HTTP，其他主机请使用 HTTPS。客户端不跟随重定向。启用 `--offline` 会强制使用本地规则。

HTTPS 优先使用 Qt 的 TLS。部分 Qt 5 发行包依赖旧版 OpenSSL；在 Debian 13 上无法加载该库时，客户端会使用系统 `/usr/bin/curl` 或 `/bin/curl`。证书验证保持开启，网关地址以单个参数传递。

要在网关使用模型，在运行 Go 网关的用户环境配置 `TANDEM_MODEL_URL`（完整的兼容 chat/completions 地址）、`TANDEM_MODEL_NAME` 和需要时的 `TANDEM_MODEL_API_KEY`。密钥留在网关进程。

接口接收 JSON POST 并按行返回 `application/x-ndjson`。每个 A2UI 操作必须携带本次请求的 `surfaceId`。原生客户端支持 `surfaceUpdate`、`beginRendering` 和标量 `dataModelUpdate`。组件目录包含 Column、Text、CheckBox、TextField、Divider、Button，以及 TandemTimer、TandemCounter、TandemAddTask。Button 可调用保存记录和清空输入框两种本机动作。网关用单行 `{"done":true}` 完成更新。取消、数据不完整或组件无效时，客户端撤回尚未提交的布局。

验证时可先生成“做一个「落日之旅」清单，包括车票、相机、薄外套”，勾选车票，然后发送「改成两列，再加一个 6 秒倒计时」。同一窗口应切为双列并保留勾选，点击开始后可收到带有秒数的通知。

## 自动化复验

在 Debian 13 编译桌面和当前 Go 网关后，进入 `apps/desktop`。用单独的 Wayland 测试会话运行，建议 1440 × 810。需要 Python 3.11+、systemd-socket-activate、curl 和 Node.js 18+。脚本使用临时 HOME 和私有 Unix 套接字，不安装用户服务。

~~~sh
python3 -B tests/wish-replay.py --theme light
python3 -B tests/wish-replay.py --theme dark
python3 -B tests/stream.py --go
~~~

第一、二条命令各跑两组测试。第一组在 Go 网关中执行本地规则，第二组接入本机模拟 SSE 流。两组都操作真实 Qt 客户端，检查车票勾选、同一个窗口的控件 ID、右侧六秒计时器位置，复点车票以核对绑定。模拟流还在窗口已显示临时改动后，分别模拟中断、错误窗口和主动取消，要求恢复标题、双列、计时器和勾选。第三条命令覆盖生成卡片、固定、展开、编辑和重启恢复。

### 可选的真实模型

单独使用 `--model`。先在测试进程环境中设置本机模型的 `TANDEM_MODEL_URL`、`TANDEM_MODEL_NAME`，需要时由本机凭据管理器提供 `TANDEM_MODEL_API_KEY`。入口只接受 127.0.0.1 或 ::1 上的兼容 chat/completions 服务，模型服务自身是否转发请求由其运营方决定。请求只含固定旅行清单示例、临时表面标识和该表面数据。模型密钥只传给激活器和网关，Qt 测试进程不接收。禁止在测试输出中记录密钥。

~~~sh
python3 -B tests/wish-replay.py --model --theme light --repeat 3
~~~

缺少模型地址或名称时脚本返回 77 并报告 `unconfigured`，不会改用本地规则。可重复 1 至 10 次，逐样本输出 JSON，最后汇总失败次数和比例。失败返回 1。首个窗口可观察时间 `first_ui_ms`、清单可操作时间 `create_ms` 和改造完成时间 `edit_ms` 均包含 Qt 输入及检查轮询开销。它们反映当前环境的端到端体验，不可用来推断模型首个 token 延迟或显卡帧率。

### 预览二 · 可选本机 Qwen3

在 4.1 预览二的程序目录，按 tools/wish-model/README.md 准备独立模型目录并启动交互演示。源码入口见 [本机模型](../../workers/wish-model/README.md)。此选项用于中文清单、列数和计时器。模型与依赖不内置，默认不开启。自动复验使用真实 Go 网关和 Qt 客户端，未授权系统操作。
