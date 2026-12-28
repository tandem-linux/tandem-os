# Agent 窗口工作区验收

验证范围是本地 MCP 宿主通过 ACI 控制 tandem 的自有窗口。桌面与审批卡使用原生 C++ / Qt Quick / QML。Rust 负责 ACI 调度、MCP、窗口协议、输入校验和撤销请求。Python 用于启动临时会话、演练客户端和测试。启用方式见 [接入说明](AGENT.md)。

## 已验证的行为

| 场景 | 观察结果 |
| --- | --- |
| 新连接 | 默认只读。只发现 org.tandem.Windows。可查看动作定义和最小上下文，拒绝越权布局申请 |
| 内容边界 | 返回应用标识、布局、活动窗口、版本、撤销可用性和操作说明。额外的 approve 等输入字段被拒绝 |
| 预览 | 本地点击前窗口几何不变。拒绝、撤销请求、MCP 取消、无人应答分别验证 |
| 执行与复核 | 文件和手记按左右布局排列，两窗不重叠。单窗最大化保持另一个窗口不变。读取真实窗口状态复核 |
| 恢复 | 本机撤销或通过 MCP 另行申请并经本机确认。核对窗口原始几何和布局。等待 61 秒及手动关闭提示后撤销失效。伪造、过期及已使用的回执被拒绝 |
| 用户优先 | 焦点切走再切回，旧请求作废。手动最大化后再次请求旧撤销，保留手动结果 |
| 会话与策略 | 进入锁定、锁状态未知、会话不活动、远程或 TTY 模式时撤下审批卡并拒绝访问。策略降权后拒绝正在预览和后续的写操作 |
| 清理 | 关闭 stdio 或正常终止启动器，测试检查临时策略目录被清理 |
| 旧功能回归 | 设备、播放器、锁屏与桌面选区原型通过原有隔离测试。另核对 56 份 ACI 上游源码与 153 项锁定外部依赖 |
| 故障回归 | 早期打包测试发现首次读取可能等待约 13 秒。调整为工作区可用后再注册，验收要求首次 get_context 直接返回有效数据 |

两轮解压包测试，从启动进程到发现工具、取得第一份上下文，默认只读分别用时 **2.06 秒和 2.11 秒**，允许申请布局分别用时 **1.75 秒和 1.68 秒**。计入启动桌面和本地进程通信，不含模型推理、人工确认。样本只反映本次环境，不代表稳定性分位数或硬件加速性能。

## 日常桌面按次开启

使用普通模式启动主程序，独立临时主目录，无 `--inspect`、`--fresh` 和命令行授权。测试在无头 Sway 的单个 1440 × 810 输出上通过 Wayland 虚拟指针点击真实设置页和预览卡。登录状态由隔离的模拟 login1 提供。以下检查均通过。

- 开启前 `tools/tandem-agent --current` 连接失败。开启只读后，本机核对并批准的宿主能查设置窗口，不能申请布局。第二个连接和客户端自行追加写权限被拒绝。
- 预览最大化请求时分别点击「停止访问」、修改临时策略文件属性、断开宿主。每次连接退出，私有目录清理，下一次重新授权后窗口仍为自由布局。
- 本机点「应用布局」后，通过 MCP 复读状态并申请撤销。再次本机确认，设置窗口恢复原布局。锁定会话后连接关闭，解锁不会重开。
- 开启后在 60 秒内没有宿主连接，监听停止并清除临时授权。普通入口的令牌不会交给转发端。以上结果不代表同一账户内按应用隔离或真实硬件登录验收通过。

## 进程配对与宿主验收

同账户申请接入后，未批准前不返回 MCP 响应。抢先发送初始化和伪造允许消息、点拒绝、申请进程退出、锁屏均未获得上下文。原进程在接入后退出，即使另一进程仍持有套接字也会回收连接。测试使用 Debian 13 amd64 的 SO_PEERPIDFD。

官方 MCP Python SDK 1.29.0 与 Rust 桥协商 2025-11-25 协议。通过只读发现、相册与分屏组合确认及精确恢复、分屏拒绝、手动接管后放弃撤销。文件选区未变化时，撤销响应的版本与下一次读取一致。settings 申请入口的 25 秒配对超时和 60 秒候选等待超时由长测覆盖。

## 复验

在 Debian 13 amd64 安装 README 列出的桌面依赖、Rust 稳定工具链、sway、dbus-bin、dbus-daemon。普通用户在源码根目录执行。首次构建需要取得 Cargo.lock 锁定的依赖。测试默认使用新建的私有合成器，禁用 Xwayland。

~~~bash
./build.sh --agent
(
  cd services/window-actions
  cargo fmt --all --check
  cargo clippy --release --all-targets --locked -- -D warnings
  cargo test --release --locked
)
./apps/desktop/tests/window-actions.sh launcher
CAPTURE_DIR="$PWD/captures" ./apps/desktop/tests/window-actions.sh light
CAPTURE_DIR="$PWD/captures" ./apps/desktop/tests/window-actions.sh dark
TANDEM_TEST_IDLE=1 ./apps/desktop/tests/window-actions.sh live
TANDEM_MCP_SANDBOX=1 ./apps/desktop/tests/window-actions.sh sdk
~~~

sdk 测试需要 Python mcp 1.29.0 和 Bubblewrap。可设置 SDK_MOVIE 指向新 mp4，仅录制组合操作流程。live 测试需要 swaymsg 和支持虚拟指针协议的 Sway。省略 `TANDEM_TEST_IDLE=1` 可跳过两项超时等待。指定 `CAPTURE_DIR` 保存测试截图时还需 grim。测试仅操作隔离的 Sway，开发用指针工具不随 MCP 包发布。

要复验解压后的二进制，先在 tandem-agent-wayland 目录执行 `sha256sum --strict -c SHA256SUMS`，核对 QT6-DEPENDS 所列系统依赖。将 TANDEM_DESKTOP_DIR 和 ACI_BIN_DIR 都设置为该目录的绝对路径，取消 TANDEM_QT_RUNTIME 再跑最后三条命令。打包入口为 `./scripts/package-agent.sh 输出目录 --system-qt Rust许可目录`。更新依赖后应重新核对许可，详见[打包说明](../apps/desktop/THIRD_PARTY.md)。

## 环境与限制

- 此次在 Debian 13、Sway 无头 Wayland 1440 × 810、软件渲染、私有 D-Bus 和模拟 login1 下运行。真实 ACI、MCP、Qt 应用和窗口。明暗两套截图取自实际 Qt 渲染。测试用受控的 Qt 输入模拟点击。启动器测试未用调试接口，覆盖正常启动、只读查询、无人确认、退出与清理。
- 还需在目标设备用实际登录管理器、锁屏实现及所选 Agent 宿主复验。若 systemd 用户服务无法通过 GetSessionByPID 找到图形会话，能力将保持关闭。未连接外部模型，未在 GitHub 远端运行 CI。
- 当前窗口事务覆盖预设布局和显式授权的临时相册。没有跨重启的持久撤销日志、对抗同一账户恶意进程的强沙盒或全系统事务。真实用户的日常登录环境、文件写入、第三方应用以及 X11 不在本次 Agent 验收范围。

## 临时相册的组合操作

运行 `./apps/desktop/tests/album-grant.sh` 与 `TANDEM_MCP_SANDBOX=1 ./apps/desktop/tests/window-actions.sh album`。回归使用临时 HOME 下的两张样本图、模拟 login1、真实 Sway 输入、普通 Qt 入口和 MCP stdio，未授予检查器权限。可设置 CAPTURE_DIR 为已创建的目录、ALBUM_MOVIE 为全新 mp4 路径录制本轮操作。

已核对默认连接无相册字段、手动分享数量不暴露名称和路径、拒绝注入额外路径、改选和同名替换作废、本机确认后可撤销单独相册或同时撤销分屏与相册。另测透明 PNG 不显示隐藏像素、剔除元数据与软链接拒绝。live 模式还验证了不改变 LockedHint、只切走合成器焦点也会撤销授权。

## 下一批能力的接入标准

借鉴 Android AppFunctions 的类型化动作声明。每个动作都应标注前置条件、对象范围、可观察的完成标准和失败处理。先按只读、可撤销、只能补偿、不可恢复四类归档。缺少可信恢复路径时不授予无人值守写入权限。

建议下个场景选「只重命名我在文件管理器选中的临时文件」。先做对象授权和冲突预览，再用操作 ID 查询结果，断线后先查状态。撤销前核对对象身份与版本，避免覆盖用户改动。跨应用任务还需统一停止按钮、异常恢复记录和独立权限边界。
