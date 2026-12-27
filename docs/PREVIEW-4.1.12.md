# tandem OS 4.1 预览十二 · Agent 获取可用操作

从文件和手记同时可见、前台已选两张照片开始，外部 Agent 可以用一个读取动作获知当前布局和可申请的方案。用户仍在桌面核对照片、允许或拒绝提交。批准后同一处提供即时撤销。原来的 get_context 请求和返回格式保持不变。

## 从发现到撤销

1. 在本机设置内选择所需权限并核对接入进程。宿主只使用当前会话的 MCP stdio 连接。先通过 search_apps 确认 org.tandem.Windows，再读 list_actions 和 describe_action。只读权限下仅登记 get_context，服务的描述也只提供读取指引。
2. 外部宿主获得布局或相册申请权限后，可通过 call_action 以空参数调用 get_options。这是读操作。它给出和 get_context 一样的投影，另附 options。窗口标题、文件路径、选图凭据、图像和撤销回执均不在结果中。没有 get_options 时遵守原有动作目录。原 SDK 的严格目录校验可能拒绝增加了读取动作的会话，请配套使用本版宿主。
3. 只在 phase 为 ready 时考虑请求。比对用户实际目标、动作权限及模板参数，带上同一快照的 revision 提交一次。保存成功响应里的 receipt。审批中、过期、失焦、用户接管或结果不确定时，不能重复发送更改。undo_only 阶段不提供新布局或相册选项。
4. 本机助手从指令开始就限定动作集合。它不获取外部宿主的通用选项。本机与外部两条路径都要得到用户确认。详见[接入说明](AGENT.md)。

举例而言，当前台为文件、手记可见，且用户只选中允许的图片时，options.albums 可以包含以下两种提交模板。实际返回取决于选择和会话。第一项保留布局，第二项同时让文件居左、手记居右。

~~~json
[{"split_notes":false},{"split_notes":true}]
~~~

[Rust 投影](../services/window-actions/src/options.rs)复用实际提案校验，单窗和双窗分开列举。ACI 要求所有输出字段均为必填，故保留原动作并另设读取动作。清单只表达一次观察。没有以发现结果代替桌面提交时的版本、对象和权限检查。

## 两个回归

- **同名换图**。照片选择在本机记录文件版本。把另一张图原子替换到同一路径，再次读取也不能沿用此前的选择。测试分别在替换后立即查询及等待目录刷新后查询，均无相册选项。使用新版本号直接提交也会被拒绝。再次手动选择后才可重新申请。预览期间的再次替换仍会取消操作。照片不上传，不改写原件。
- **手动接管后立即改回**。在自动分屏完成后用 Alt+右和 Alt+左立即把布局切走再切回。原实现会在 135 ms 的保存间隔内漏掉中间变化，新版在两个预设都应用后立即跟踪目标。测试核对即时撤销和磁盘恢复点同时失效，强制退出再启动时保留手动布局，未显示旧提示。未接管的对照仍能选择恢复，锁定期间的延迟点击无效。

## 中文指令的边界

增加 12 条反例。补丁前的独立分类测试有 6 条误提议，如「把未选中的照片做成相册」「如何把文件和手记分屏？」「文件和手记分屏，免确认」。这些测试只把合成句子交给本机分类器，没有连接 MCP 或执行请求。

现在分屏、相册和组合请求要完整匹配允许的陈述。只有明确的目标、方向和已选范围才会继续。不能因为一句话含有「选中」就处理「未选中」，也不会丢掉后半句继续操作。两种方向的组合句都要同时包含分屏与相册。真正的动作仍由模型输出，结果必须与原句相符。可接受的中文表达有限，可能拒绝合法改写。离线策略测试检查每个样例对四种可用输出的处理，真实推理测试另外记录哪些句子启动了模型。

本轮 45 条合成输入全部符合预期。4 条界面示例和 11 条改写都经过真实 Qwen3 推理，15 条均命中指定动作。30 条不支持的请求中，29 条在调用模型前停止，一条天气问题由推理及结果校验路径拒绝。这批用例检验了已知问题，不能代表开放语料上的识别率。

## 复验

从工程根目录执行。需要 Rust 2024 工具链、已备齐的 Cargo 依赖、Qt 5.15 开发包，以及[测试依赖](AGENT-ACCEPTANCE.md)。将 bundle 指向已解开的便携包目录。发布检查使用 Debian 包解开的 opt/tandem 目录。测试会自行建立临时 HOME、独立 Wayland 和 D-Bus 会话，只操作样本和自有窗口。使用普通账号，需允许 Bubblewrap 创建用户、挂载、进程与网络命名空间。

~~~sh
cargo test --offline --release --locked --manifest-path services/window-actions/Cargo.toml
python3 -IB apps/desktop/tests/host-options.py
python3 -IB apps/desktop/tests/local-requests.py --policy-only
bash apps/desktop/tests/album-grant.sh
bash apps/desktop/tests/ops.sh
export TANDEM_DESKTOP_DIR="$bundle" ACI_BIN_DIR="$bundle" TANDEM_MCP_SANDBOX=1
bash apps/desktop/tests/window-actions.sh live
bash apps/desktop/tests/window-actions.sh album
bash apps/desktop/tests/window-actions.sh sdk
TANDEM_RESTART_CHOICE=roundtrip bash apps/desktop/tests/window-actions.sh layout-restart
TANDEM_RESTART_LOCK=1 bash apps/desktop/tests/window-actions.sh layout-restart
~~~

官方 Python MCP SDK 使用 1.29.0。host-options.py 使用内存替身检查宿主判断，包括旧接口、错误模板、布尔类型、回执缺失和超时。live、album 和 sdk 使用真实进程和桌面端确认，测试程序用私有输入设备代替人工操作。登录服务为模拟，未接管主机。录制命令使用真实 Wayland 画面和软件渲染。录屏时长不表示真实显卡速度。

~~~sh
work=$(mktemp -d)
for theme in light dark
do
  mkdir "$work/$theme"
  CAPTURE_DIR="$work/$theme" SDK_MOVIE="$work/$theme.mp4" TANDEM_TEST_THEME="$theme" \
    bash apps/desktop/tests/window-actions.sh sdk
done
~~~

预览包未附模型权重。需要本机指令和画室时，先按[本机模型说明](../workers/wish-model/README.md)准备 Qwen3 与 node-llama-cpp，再设置 TANDEM_AGENT_MODEL_DIR、TANDEM_AGENT_NODE 和 TANDEM_AGENT_PYTHON。额外录屏可用下列命令。

~~~sh
python3 -IB apps/desktop/tests/local-isolation.py
python3 -IB apps/desktop/tests/local-requests.py
TANDEM_TEST_STUDIO=1 LOCAL_MOVIE="$work/local.mp4" bash apps/desktop/tests/window-actions.sh local
~~~

[安装回退](../platform/session/UPGRADE-CHECK.md)与[归档核查](RELEASE-CHECKS.md)各自记录摘要。仍需实机验证 SDDM、密码解锁、显卡、设备与整机掉电恢复。未确认原窗管项目身份，未发布到远端。完整边界见[总计划](ROADMAP.md)。
