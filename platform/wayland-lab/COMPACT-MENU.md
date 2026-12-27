# 两扇自有窗口上方的小屏系统菜单

预览十九的桌面包包含菜单视口与键盘处理。预览二十增加每次激活前的焦点检查，下面的故障回测默认验证预览二十。独立预览客户端、Rust 适配器和 niri 的额外玻璃效果只在私有实验中组装。实验不更改系统合成器，也不给 Agent 增加桌面控制权。

## 在 1024 × 540 上检查什么

打开左上角的 tandem OS 菜单。14 个条目、3 条分隔和上下间距共需 546 像素。预览十八无法建立相应的顶层菜单。新版把可见范围收进 x=12、y=37、宽 234、高 496、圆角半径 17 的区域。输入范围与模糊区域共用圆角路径，透明角落不会截获点击。滚动位置由边缘细条和渐变提示。顶层 surface 不获取键盘，按键仍由桌面处理。

1. 同时启动两扇独立 Qt 预览，分别显示雪峰和海岸。点击系统菜单，确认先前预览的焦点授权失效。
2. 按住可用项并滚到底部，滚回后原位松手。菜单应保持打开，预览不会收到任何命令。检查底部只露出一部分的设置行不能触发。
3. 用 ↑ 从未选中跳到末项，用 ↓ 回到首项，再按 End、Home。检查蓝色高亮和视口一起移动。Esc 后重新打开时回到顶部。点击菜单外的海岸预览后，层消失且 niri 焦点跟随。
4. 录像在此结束。随后把光标移到设置行，以 pidfd 暂停测试脚本直接启动的第一个适配器。浅色用鼠标松手，深色按回车。先等超时再恢复进程，随后重开菜单，关掉专用查询连接并立即松手或按回车。两次都要观察到一次请求、零次提交、菜单栏不变。再次点击系统菜单，先检查确实有新的模糊区请求，再检查没有残留菜单。
5. 分别点击 Dock 中的两个预览图标。每次仅目标获得一条状态确认，还须从 niri 独立查到该窗口获焦。两个适配器和两个预览都应存活。紧凑实验只放行桌面到指定预览的聚焦，拒绝缩放、移出和恢复。标准尺寸另测这些动作。

## 两条 IPC 的边界

启动器持有两个自有进程的 pidfd。启用实验菜单时它为适配器另连同一个 niri Unix socket，通过 TANDEM_MENU_FD 传入。Rust 校验类型、对端 PID 和 UID、路径和文件身份。启动时故意传入主连接、它的 dup 副本和窗框消息通道，要求全部拒绝。只在实验的继承描述符之间传递消息，不向模型提供 socket 或窗口列表。

专用通道只查询 FocusedWindow。传输故障、超时、残缺应答或未请求的回包会停用该通道直至重建适配器。此后查询返回否，不能改用主通道。既有单通道启动方式仍保留原来的失败退出行为。窗口动作走主通道，检查绑定身份和当前工作区，每次聚焦只发一条命令，随后按原期限重复读取状态，等到目标获得焦点。失去查询能力不代表授予操作权。

桌面在确认后约 150 ms 再查询一次，等待一轮回复的上限为 650 ms。每次松手或按回车都会另发一次查询。此前的肯定回复不能批准用户操作，否定回复仍会撤下菜单。如果定时查询还在等待，新请求沿用剩余时间。接收时再检查单调时钟截止时间、目标行、当前窗口和菜单是否有效。超时、菜单被替换或改选会使旧回复失效。合成器状态仍可能在应答后变化，窗口动作会在执行前再次从独立通道核对。实体设备热拔插和真实锁屏密码解锁未覆盖。锁屏实验只在隔离会话里进行。

## 复验

按[双窗依赖](UNIFIED.md)准备 Qt 5.15.15、可用的背景效果协议、编译工具、离线 Cargo 缓存和私有 Wayland 环境。niri 26.04 需使用本实验所需的背景效果支持，设置 NIRI_LAB_BINARY 指向该构建。使用 Debian 13 普通用户，从源码根目录运行。输出路径必须尚不存在。

~~~sh
set -eu
work="$(mktemp -d)"
dpkg-deb -x ../tandem-os_4.1.0~preview20-1_amd64.deb "$work"
export TANDEM_FRAME_DESKTOP="$work/opt/tandem"
export TANDEM_QT_RUNTIME="$TANDEM_FRAME_DESKTOP/runtime"
export CARGO_TARGET_DIR="$work/target"
cd platform/wayland-lab
cargo test --offline --locked --manifest-path sway-frame/Cargo.toml
TANDEM_FRAME_RECORD=1 NIRI_GLASS_DIR="$work/short" bash check-native-glass.sh --compact-menu
TANDEM_VERIFY_MENU_COMMIT=1 TANDEM_MENU_LAYER=1 TANDEM_TITLE_BLUR=1 NIRI_GLASS_DIR="$work/standard" bash check-native-glass.sh --unified
TANDEM_VERIFY_MENU_COMMIT=1 TANDEM_MENU_LAYER=1 TANDEM_TITLE_BLUR=0 NIRI_GLASS_DIR="$work/hold" bash check-native-glass.sh --unified-lock
~~~

TANDEM_VERIFY_MENU_COMMIT=1 要求普通尺寸下浅色用鼠标、深色用回车，分别经一次新请求和一次确认切到第二扇预览。私有锁屏用例按住后等待撤层再松手，必须为零请求、零提交。每个目录含 metrics.json。小屏目录还含按事件命名的明暗 JPEG 和两个 MP4。亮度差取菜单内部固定区域的绝对差灰度均值，底部对顶部要求大于 4，返回与重开对顶部均须小于 1。高亮独立检查。24 fps 是视频时间基，软件采样有重复帧。

早期录像出现过预览状态从 normal 变为 off。日志不能确定根因。新增的断线注入验证一种隔离措施，不能排除其他掉线原因。更大画布上的双窗、菜单与锁屏检查见[原有验收](UNIFIED.md)，双屏平铺见[重排](REORDER.md)。


### 键盘何时可用

普通尺寸实验在深色菜单打开后才创建虚拟键盘。如果创建后立刻发送回车，曾观察到菜单仍高亮，确认请求和动作数均为 0。只等外层合成器的 Wayland 同步回包也出现同样现象。提前接入或同步后等待 350 ms 的对照都能完成一次切窗。这些记录来自两层软件合成器，不能说明物理键盘是否会丢失第一次按键。

当前复验先把鼠标移出菜单，再用最多三次 Home 寻找第一行实际高亮。只有第一行高亮、随后一次 ↓ 转到第二行且仍保持原窗口身份和焦点，才发送一次回车。Home 只定位首行。不会自动重试回车，也不会在键盘不可用时改发鼠标点击。metrics.json 的 dark.control.menu_layer 提供 home_attempts、first_row_pixels、return_presses、requests 和 commits。此方法只用于自动测试，不改变用户输入或给桌面增加固定延迟。
