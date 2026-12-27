# 同一 niri 桌面中的双窗、动态模糊与焦点撤权

这一版用预览八 deb 中的 Qt 桌面、运行时、窗框、菜单和 Dock，另行编译两个预览客户端实例及 Rust 适配器。两个预览窗口均运行在 niri 26.04。外层无头 Sway 仅用于提供私有显示、虚拟指针和捕获合成画面。所有子进程在断网、独立的用户、挂载及 PID 命名空间中运行。没有安装系统服务、接入日常登录、控制第三方应用或启用 Xwayland。

## 复验

使用 Debian 13 普通账号。依赖见 [玻璃验收](NATIVE-GLASS.md)、[单窗流程](FRAME.md) 与 [niri 说明](NIRI.md)。动态模糊额外需要与 Qt 5.15.15 匹配的 qtbase5-private-dev、libwayland-dev、libwayland-bin 以及包含 staging/ext-background-effect/ext-background-effect-v1.xml 的 wayland-protocols。运行时需要支持该协议的合成器。另需允许用户命名空间、可执行的临时目录、Python 3.11 以上、Pillow、FFmpeg、grim、swaylock 和支持 edition 2024 的 Rust。先准备两个 Cargo.lock 所指定的依赖缓存。以下命令从主仓源码根目录执行。

~~~sh
work="$(mktemp -d)"
dpkg-deb -x ../tandem-os_4.1.0~preview8-1_amd64.deb "$work"
export TANDEM_FRAME_DESKTOP="$work/opt/tandem"
export TANDEM_QT_RUNTIME="$TANDEM_FRAME_DESKTOP/runtime"
export CARGO_TARGET_DIR="$work/target"
cargo test --offline --locked --manifest-path platform/wayland-lab/sway-frame/Cargo.toml
cargo test --offline --locked --manifest-path platform/wayland-lab/niri-focus/Cargo.toml
cd platform/wayland-lab
TANDEM_TITLE_BLUR=1 TANDEM_FRAME_RECORD=1 NIRI_GLASS_DIR="$work/show" bash check-native-glass.sh --unified
NIRI_GLASS_DIR="$work/lock" bash check-native-glass.sh --unified-lock
python3 -IB review-frame.py "$work/show"
~~~

每次选择全新的输出目录。非标准安装位置可分别通过下列变量指定。路径仅接受可信开发工具及库。

| 变量 | 含义 |
| --- | --- |
| NIRI_LAB_BINARY、NIRI_LAB_LIBS | niri 可执行文件及所需私有动态库目录 |
| SWAY_LAB_PREFIX | 含 bin/sway、bin/swaylock、bin/grim 的 usr 目录 |
| TANDEM_BLUR_QPA | 含 qpa/qplatformnativeinterface.h 的 QtGui 版本目录 |
| TANDEM_BLUR_INCLUDE、TANDEM_BLUR_SCANNER | 含 wayland-client.h 的目录及 wayland-scanner 路径 |
| TANDEM_BLUR_XML | 上游 ext-background-effect-v1.xml 的绝对路径 |

省略 TANDEM_FRAME_RECORD 可跳过录制。省略 TANDEM_TITLE_BLUR 时使用 niri 整窗模糊规则。整窗版本在 Qt 内容缩小时仍会模糊原来的整块区域。离线观看页由真实媒体生成，打包前先验证动作序列、窗口位置、撤权结果和逐项图像测量。锁屏用例另外运行，不输入任何密码，保持锁屏直至销毁会话。

## 窗口与材质

[TitleBlur.h](TitleBlur.h) 使用 Qt 5 私有平台接口取得当前客户端自己的 wl_surface，在专用 Wayland 队列协商 ext-background-effect-v1。每次 Qt 动画更新后，把本地标题矩形映射到表面坐标，裁出顶部两侧圆角，区域变化时随帧提交。完全透明时提交空区域。Qt 持有显示连接和表面，合成器负责实际的模糊、窗口圆角裁剪和边缘阴影。启用协议的测量中，合成器没有强制开启全窗模糊，以免掩盖请求失败。控制组不发请求。

[测试场景](niri-pair.py) 为 1440 × 900 的软件渲染输出。雪峰窗口位于 (470,74)，尺寸 908 × 580。海岸窗口位于 (136,292)，尺寸 826 × 452。上层标题栏压在下层雪峰上。测量区从 (636,300) 到 (802,338)，计算相邻像素的平均水平亮度差，并验证关闭时的纹理与原始山脊相关。测量来自编码前的 PPM。比较开关前后，两张照片和桌面指定对照区的亮度差均为零。

| 结果 | 浅色 | 暗色 |
| --- | ---: | ---: |
| 模糊关闭时与山脊的相关系数 | 0.9959 | 0.9953 |
| 关闭时水平亮度差 | 1.5355 | 1.3134 |
| 打开时水平亮度差 | 0.0598 | 0.0510 |
| 打开后剩余纹理 | 3.89% | 3.89% |
| 前后层切换时照片重叠区平均亮度变化 | 104.71 | 104.71 |
| 恢复后照片区及标题区变化 | 0 | 0 |
| 从 Dock 恢复的顺序 | 1、2 | 2、1 |

实录保留收起、放大、恢复和关闭过渡。metrics.json 中的 title_blur_regions 是客户端提交的逻辑矩形，按 x、y、宽、高排列。每窗检查 54 像素初始标题、缩小中间状态和零区域。动态矩形记录加静态画面对照不能替代逐帧 GPU 分析。窗口阴影仍由合成器依据原生表面边界绘制。

## 控制边界与故障

[共用通道](sway-frame/src/channel.rs) 只接受专用父进程预分配的匿名通道、已连接的合成器 IPC 和两个 pidfd。启动时分别故意传错合成器身份和交换 pidfd，要求两种绑定均失败。同一 app_id 有两个窗口，各自有独立 PID、表面 ID 和 [Rust 适配器](sway-frame/src/bin/tandem-niri-frame.rs)。在派发前复查焦点、进程和工作区。客户端不能指定任意窗口或拼命令。窗口状态回执仅描述几何和可见性，另查合成器窗口树和原始截图核对结果。

niri 的原生最小化请求在这套环境中没有隐藏窗口。测试用 MoveWindowToWorkspace 把指定浮窗送到同一输出的专用非活动工作区，焦点不随窗口过去。恢复按已绑定工作区和窗口 ID 操作。放大时保留菜单和 Dock，连放大态也能先收起再恢复，最终回到原位。没有销毁再重建窗口。工作区之间的隔离只用于界面管理，不能作为安全沙盒。

[只读观察器](niri-focus/src/lease.rs) 默认仍只接受一个窗口。另设的私有双窗入口要求恰好三个已登记表面，前台预览、后台同应用预览和桌面。检查每个 PID、窗口号、角色、工作区和焦点，调用方持有三个活体 pidfd。只给当前预览发放观察许可，失焦后即便窗口回到原位也无法复用。独立锁屏回测保持三个进程存活，观察器无需新查询即失效，三个窗口均无焦点。没有向 MCP 暴露写控制、合成器原始数据或全局输入。

## 仍需解决

- 当前菜单仍画在桌面内部。首次验证时，第二行被后景浮窗挡住，点击落到浮窗。交付场景选择避开菜单的初始位置。任意布局下都可用的菜单投层仍需实现。
- 默认位置、输出、两个自有客户端及两个命名工作区都由实验固定。未验证用户主动切换停放工作区、并发重排、多屏、休眠或 GPU。多条 IPC 调整不具备原子性。实验遇异常时可以关闭无编辑内容的临时预览。
- 测试对恢复后的按钮使用整圈颜色像素校验。Qt 重新聚焦时可能在中心显示深色符号，因此额外确认每个按钮区域至少有 36 个匹配像素，并实际点击关闭。
- 这次没有修改登录合成器，也没有将独立 Rust 窗控安装到预览八软件包。Qt 5 私有接口需要与运行版本配套。其他窗管的实际表现需要另验。
