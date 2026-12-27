# tandem OS 4.1 预览十八

本次交付分为桌面软件包和独立的 Wayland 窗管实验。浅色和深色各有两段录像。相册段运行解包后的 Qt 桌面，验证用户接管。雪山段运行两个独立 Qt 客户端，验证普通左键拖动、渲染和 Rust 授权检查。两个环境之间没有共享操作权限。

## 拖动相册优先于旧请求

使用预览十七复现三类故障，再使用同一批样本验证修复。测试对接真实 Qt 桌面和本机 Rust MCP 服务，在私有 D-Bus 上延迟模拟登录服务的答复。

| 操作 | 预览十七 | 预览十八 |
| --- | --- | --- |
| 在桌面点撤销，登录检查期间手动拖动相册 | 迟到的撤销盖过用户刚做的调整 | 保留分屏和相册，作废原撤销 |
| 允许远端撤销，登录检查期间手动拖动相册 | 同样被旧撤销覆盖 | 拒绝迟到的请求，保留用户操作 |
| 明确拒绝远端撤销，宿主再次提交旧回执 | 再次弹出确认框，仍需批准 | 旧版本和重新查询到的版本都不能搭配旧回执使用。两次均无弹窗 |

[相册卡片](../apps/desktop/qml/SessionAlbum.qml)在拖动实际开始时通知[授权管理器](../apps/desktop/WindowActions.cpp)。用户明确拒绝远端撤销时，外部回执失效，本机仍能在原有 60 秒期限内主动撤销。拖动会中止已在等待的确认，不延长期限。录像最后重新点击本机撤销，两个窗口回到组合操作前的位置。宿主断开时仍会移除临时相册。更详细的规则见[授权协议](AGENT.md)。

## 本机助手

曾被误拒的「拿当前选中的照片弄个临时相册，别加别的。」现在进入相册流程。只有完整的相册请求加上明确的选区限制才走这条规则。对删除、额外写入和矛盾指令继续拒绝。

| Qwen3-0.6B Q4_K_M 开发回归 | 正确分类 | 在推理前拒绝 | 合计符合预期 |
| --- | ---: | ---: | ---: |
| [固定请求](../apps/desktop/tests/local-requests.py) | 42 | 68 | 110 |
| [补充口语](../apps/desktop/tests/local-paraphrases.py) | 16 | 12 | 28 |
| [新增口语](../apps/desktop/tests/local-holdout.py) | 21 | 15 | 36 |

174 句与预览十七逐条对比，输入和预期标签均未变。79 句进入模型，95 句在推理前停止。42 次固定请求的冷启动耗时中位数 4.466 秒。规则开发参考过这些句子，结果不能外推到真实用户的口语分布。另测的 4 句选区限制有重叠，未加进分母。单独的纯规则回归覆盖 184 条请求、910 条冲突和未支持后缀组合。分类回归不调用 MCP。

在解包后的软件上还单独做了键盘输入联调，验证不支持的请求在配对前停止，模型忙时不自动重试，手动重提后仅新建一个宿主。状态查询只有只读权限。真实 Qwen3 规划分屏和相册，经本机确认后通过受限 MCP 把文件和手记左右并排，展示两张选中样本，再由用户撤销。相册录像使用可重复的 MCP 客户端制造竞争条件，这段录像没有调用语言模型。

## 复验

在 Debian 13 普通用户下按[接入说明](AGENT.md)准备依赖，配置解包目录中的 TANDEM_DESKTOP_DIR、ACI_BIN_DIR 以及 TANDEM_MCP_SANDBOX=1。推理需另备模型、Python SDK 和 Node。规则测试可单独运行。所有录制都使用独立测试显示。

~~~sh
bash scripts/check.sh
python3 -IB apps/desktop/tests/local-requests.py --policy-only
python3 -IB apps/desktop/tests/local-requests.py
python3 -IB apps/desktop/tests/local-paraphrases.py
python3 -IB apps/desktop/tests/local-holdout.py
"$TANDEM_DESKTOP_DIR/tools/local-assistant" --studio --check
TANDEM_TEST_DIALOG=1 TANDEM_TEST_MODEL_BUSY=1 bash apps/desktop/tests/window-actions.sh local
TANDEM_TEST_SESSION_CLASS=1 bash apps/desktop/tests/window-actions.sh live
TANDEM_TEST_ALBUM_TAKEOVER=1 bash apps/desktop/tests/window-actions.sh album
out=$(mktemp -d)
for theme in light dark
do
  TANDEM_TEST_THEME="$theme" TANDEM_TEST_ALBUM_TAKEOVER=1 TANDEM_TAKEOVER_CASE=decline \
    ALBUM_MOVIE="$out/agent-$theme.mp4" bash apps/desktop/tests/window-actions.sh album
done
~~~

录像使用 H.264、1440 × 810、24 fps，无音轨，完整解码通过。浅色 455 帧、深色 474 帧。两段都在提出申请、已应用、询问撤销、拒绝后、拖动后、恢复后六个时间点复核录像。核对审批按钮及相册新旧两个位置的像素，布局和回执结果另由[自动化测试](../apps/desktop/tests/live-agent.py)从真实服务读取。

## 验收边界

[独立窗管实验](../platform/wayland-lab/REORDER.md)说明怎样复测平铺换位和标题栏材质。普通 deb 不替换系统合成器。没有对第三方窗口开放操作，也没有启用 X11 会话。

主仓脚本输出 25 条通过记录，[跨仓脚本](RELEASE-CHECKS.md)输出 31 条通过记录。Shortcuts 图形依赖预检、构建和界面联调仍待验。两个发行包各重建两次，分别逐字节一致。[私有 dpkg 测试](../platform/session/UPGRADE-CHECK.md)完成预览十七到十八的升级与回退，5 个文件变化，回退后 1,117 个文件的权限与散列恢复，清除后 8 份个人样本保持原样。

实体 GPU、登录解锁、休眠、多屏和外设仍需实机。原先提过的 Rust 宿主尚未确认身份。当前 niri 实验不代表接入了该宿主。其余项目见[路线图](ROADMAP.md)。
