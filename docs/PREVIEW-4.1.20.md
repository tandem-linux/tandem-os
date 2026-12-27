# tandem OS 4.1 预览二十

本版跟进[路线图](ROADMAP.md)第 03、04、06、11 和 12 项。重点是用户已进入休眠、关机或重新登录流程时，应当收回哪些访问权限。桌面包使用 C++ / Qt Quick，日常测试连接 Rust ACI 和 MCP。只在自有窗口和隔离的测试用户资料内操作。

## 对照结果

打开文件窗口，选取两张测试壁纸。在桌面确认 Agent 提出的临时相册。保持窗口焦点、Active=true、Remote=false 和 LockedHint=false，只在隔离总线发出 PrepareForSleep(true)。不主动关闭客户端输入，从测试进程发送信号前开始计时。

| 场景 | 预览十九 | 预览二十 |
| --- | --- | --- |
| 浅色录屏 | 3 秒后旧客户端仍在，相册仍可见 | 77 ms 后旧客户端退出，相册撤下 |
| 深色录屏 | 3 秒后旧客户端仍在，相册仍可见 | 82 ms 后旧客户端退出，相册撤下 |
| 唤醒与关机准备交错 | 因首项未通过而停止 | 关机准备期间拒绝连接，两项结束后须重新配对 |
| 再次配对 | 同上 | 旧相册不可见，旧撤销回执被拒绝 |

新包单独跑深色完整回测时测得 42 ms。单次测量包含本地消息投递、进程清理和测试观察耗时，不能用来预测实体机时延。客户端退出和相册消失分开检查。软件渲染帧率与退出计时无关。私有登录服务模拟休眠与关机顺序，未调用真实电源、唤醒、登录或密码操作。

### 访问与回滚

- SystemServices 监听系统总线上 login1 的 PrepareForSleep 和 PrepareForShutdown。任一边沿撤销原授权，正向信号分别保持阻断。只收到睡眠结束信号不能解除关机阻断。日常 Agent、本机助手及布局恢复共用准入检查。
- 初始化、服务易主和后续刷新都读取 Manager 属性。PreparingForSleep 与 PreparingForShutdown 必须明确为布尔 false。用户确认时另查 Session 和 Manager，跨越状态变更的回复作废。即使错过信号，下一次审批和周期刷新也会重新检查。两次读取与实际睡眠之间没有原子性保证。
- 本机发起电源操作时，在发出系统请求之前就撤权。明确拒绝后必须先重新核实状态。成功回复先于准备信号、无回复及含义不明的错误都不会提前放行。若随后没有配套的开始与结束信号，访问可能持续关闭，直到新的登录服务完成复核。详见[接入约束](AGENT.md)。
- 撤权清除临时卡片、旧审批和旧撤销凭据。已经确认的文件与手记分屏原样保留，后续只允许用户在本机重新决定。测试专门暂扣一次恢复请求的登录回复，跨过睡眠和关机准备，再发出旧回复。还模拟只变属性、不发信号的情况。核对布局和恢复记录不被写入，第二次启动不重复提示。
- [只读实机诊断](../platform/diagnostics/README.md)与桌面统一电源判断。两项不全或类型错误时不能认定稳定。18 项合成测试通过。实际 GPU、登录、锁屏、解锁和睡眠仍待实机验收。

### 本机 Qwen3 的完整动作

在解包后的预览二十上补测真实本机 Qwen3。先输入不支持的请求，确认未发起配对。占用权重文件时不启动新连接也不自动重试，手动重提后查询只能发现 get_context。最后输入“用选中的照片建个相册，再把文件和手记并排显示”。宿主为这次任务只取得 get_context 和 request_album。桌面确认后，文件靠左、手记靠右、临时相册出现。本机撤销后，两扇窗都回到自由布局，相册撤下。此项单独运行，网页对照里的电源测试使用 MCP 测试客户端直接提议相册。

在准备好[本机模型依赖](AGENT.md)和下文的新包环境后执行

~~~sh
TANDEM_TEST_DIALOG=1 TANDEM_TEST_MODEL_BUSY=1 TANDEM_TEST_THEME=light bash apps/desktop/tests/window-actions.sh local
~~~

### 独立窗口

预览十九在验证进程暂停时，鼠标松手后 177 ms 的采样已看不到菜单，期间没有新的焦点确认。预览二十的独立菜单在用户实际选择时才申请新的确认。私有 niri 上的浅色鼠标与深色回车分别覆盖超时、迟到肯定回复和断线后立即输入。四次各取得一条请求、零条提交，菜单栏对照差值均为零。独立 Dock 仍能切到两扇对应窗口。短屏试验只允许焦点切换。正常尺寸的收放、锁屏和焦点复验见[菜单验收](../platform/wayland-lab/COMPACT-MENU.md)。

实验需要额外构建 Qt 客户端、Rust 适配器及有背景效果支持的 niri。日常安装不替换系统窗管。早前一次预览掉线的根因仍未证实，断线测试只验证本次覆盖的失效路径。另观察到嵌套的虚拟键盘刚接入后立即发送的回车可能未到达菜单。验收现在先检查真实高亮变化，回车只发一次。实体机热插拔待验。

## 复验方法

在 Debian 13 普通用户环境准备项目的 Qt 5 开发库、Rust 工具链、D-Bus、Bubblewrap、支持无头输出的 Sway、grim、Python 3、Pillow 和 FFmpeg。测试脚本自行创建临时登录总线、虚拟显示和新用户目录。从源码根目录运行，两个 deb 文件放在上一级目录。

~~~sh
set -eu
work="$(mktemp -d)"
dpkg-deb -x ../tandem-os_4.1.0~preview20-1_amd64.deb "$work/new"
export TANDEM_DESKTOP_DIR="$work/new/opt/tandem"
export ACI_BIN_DIR="$TANDEM_DESKTOP_DIR"
export TANDEM_MCP_SANDBOX=1
bash apps/desktop/tests/system.sh
TANDEM_TEST_POWER=all TANDEM_TEST_THEME=dark bash apps/desktop/tests/window-actions.sh album
TANDEM_RESTART_POWER=1 TANDEM_TEST_THEME=light bash apps/desktop/tests/window-actions.sh layout-restart
TANDEM_RESTART_POWER=1 TANDEM_TEST_THEME=dark TANDEM_CURRENT_REVIEW=1 bash apps/desktop/tests/window-actions.sh layout-restart
/usr/bin/python3 -IB platform/diagnostics/test.py -v
/usr/bin/python3 -IB platform/diagnostics/test-audit.py -v
~~~

### 重录新旧对照

使用全新输出目录，继续沿用上面的 work。旧版故障会让测试退出非零。只接受下列特定断言作为复现依据，其他错误均中止。

~~~sh
dpkg-deb -x ../tandem-os_4.1.0~preview19-1_amd64.deb "$work/old"
mkdir "$work/runs"
for variant in before power
do
    if [ "$variant" = before ]; then dir=old; else dir=new; fi
    export TANDEM_DESKTOP_DIR="$work/$dir/opt/tandem"
    export ACI_BIN_DIR="$TANDEM_DESKTOP_DIR"
    for tone in light dark
    do
        name="$work/runs/$variant-$tone"
        if TANDEM_TEST_POWER=album TANDEM_TEST_THEME="$tone" ALBUM_MOVIE="$name.mp4" bash apps/desktop/tests/window-actions.sh album >"$name.log" 2>&1
        then
            test "$variant" = power
        else
            test "$variant" = before
            grep -q '^AssertionError: sleep retained the old MCP client' "$name.log"
        fi
    done
done
/usr/bin/python3 -IB apps/desktop/tests/review-power.py "$work/runs" "$work/review"
~~~

生成工具完整解码原始 MP4，从注入信号后 1.25 秒的帧导出 JPEG，在右下角 164 × 80 区域比较生成前、相册显示时、信号后三个画面。编码和二次压缩会引入少量像素变化。离线页面使用完整视频和从中截取的画面，没有合成模拟 UI。明暗录像各有自己的时间轴，原文件不变速。

## 打包

[发布校验](RELEASE-CHECKS.md)及[隔离回退](../platform/session/UPGRADE-CHECK.md)记录摘要、两次打包和版本回退。尚未验证独立 Shortcuts 纯 Wayland 图形版、用户提到的外部宿主、远端 CI、正式发布或物理设备。
