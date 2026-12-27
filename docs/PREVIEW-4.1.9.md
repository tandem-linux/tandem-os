# tandem OS 4.1 预览九

## 先看菜单

打开交付目录中的 tandem-review.html，切到浅色或深色。第一段中，雪峰窗口的标题栏挡在旧菜单的第二行位置。第一次打开菜单后点空白处，两个预览窗口都留在原位。第二次鼠标移到「预览 2」上，蓝色选中行出现在标题栏上方，松开后只有雪峰窗口收到激活回执。接着从 Dock 切换、收起、放大、恢复并逐个关闭窗口。也可直接播放 light.mp4 或 dark.mp4。

桌面和两个预览窗口分别在三个独立的 Qt 进程运行。外层无头 Sway 只提供隔离的虚拟显示、测试输入和捕获。内层窗管是 niri 26.04，输出 1440 × 900，使用软件渲染。录像没有展示真实显卡帧率、系统登录或第三方窗口控制。

## 哪些地方改变了

- [DesktopMenu.qml](../apps/desktop/qml/DesktopMenu.qml) 继续保存菜单动作、禁用状态与键盘选择。私有双预览会话可把顶栏菜单交给 [MenuLayer.cpp](../apps/desktop/MenuLayer.cpp) 绘制。只传标签、提示和状态。Wayland 侧只返回行号，不接收脚本或应用句柄。
- 菜单是独立的 layer-shell TOP 表面。键盘交互为 None，不独占屏幕空间。边框半径 17，阴影外沿 7，表面首次 configure 之前不附加缓冲。输入区域与 ext-background-effect-v1 模糊请求用同一条圆角轮廓。高亮使用浅深主题通用的蓝色，分隔线和禁用项不响应点击。
- [Rust 适配器](../platform/wayland-lab/sway-frame/src/bin/tandem-niri-frame.rs) 只向已绑定的桌面返回焦点匹配与否。菜单显示期间每次肯定答复后等待 150 ms 再查询，650 ms 内收不到回复就关闭。检查窗口 ID、进程、应用、工作区、平铺和焦点，查询前后检查两个 pidfd。查询不授予执行权限，窗口动作另外重新核对当前状态。
- 选中一项必须完成同一行的按下和松开。应用切换或锁屏时 Qt 可能仍报告活动。加入合成器核验前，按住菜单再锁屏时仍能从 Layers 查到菜单。现有回测要求表面撤下，松开无窗口动作。另一次独立测试直接从前台预览锁屏，验证旧焦点授权失效。测试保持锁屏直至销毁，不验证密码解锁。
- [Agent 回测](AGENT-REAL-EXIT.md) 和 [沙盒说明](../apps/desktop/MCP-SANDBOX.md) 记录了凭据密封、强杀残留与配对后撤下原套接字路径。标志和描述符链接可能残留。已经建立的连接、其他挂载、同账户进程访问、内存转储和交换区仍需单独防护。

## 运行边界

仅当编译启用菜单层、私有双窗启动器提供两条同源通道、启用实验开关、单输出 1× 且桌面铺满屏幕时才使用此路径。普通桌面、超长菜单和多屏环境仍使用原有窗口内菜单。测试期间不修改宿主的窗管、锁屏配置或登录项。日常桌面使用包内 Qt 和 QML，独立预览程序、niri 和 Rust 实验适配器另从源码准备。

在 Debian 13 amd64 上可先解压 deb。运行普通桌面需要已有的 Wayland 会话。下列命令不安装服务。

~~~sh
work="$(mktemp -d)"
dpkg-deb -x ../tandem-os_4.1.0~preview9-1_amd64.deb "$work"
export TANDEM_FRAME_DESKTOP="$work/opt/tandem"
export TANDEM_QT_RUNTIME="$TANDEM_FRAME_DESKTOP/runtime"
QT_QPA_PLATFORM=wayland "$TANDEM_FRAME_DESKTOP/run.sh" --windowed --fresh --offline
~~~

## 从主仓复验

下列命令沿用前面解包时定义的 work、TANDEM_FRAME_DESKTOP 和 TANDEM_QT_RUNTIME。要使用自己编译的桌面，在编译后把 TANDEM_FRAME_DESKTOP 设为主仓中的 apps/desktop 绝对路径。基础依赖和版本见[同场验收](../platform/wayland-lab/UNIFIED.md)。构建桌面时另需 wlr-protocols 的 wlr-layer-shell-unstable-v1.xml、wayland-protocols 的 xdg-shell.xml 与 ext-background-effect-v1.xml。非标准路径使用 TANDEM_LAYER_XML、TANDEM_XDG_XML、TANDEM_BLUR_XML。若直接用预览九解包桌面，免去第一条编译步骤。测试还需要 niri 26.04、Qt 私有开发头、用户命名空间、独立的可执行临时目录和两个 Cargo.lock 匹配的离线缓存。

~~~sh
TANDEM_BUILD_MENU=1 bash apps/desktop/build.sh
export CARGO_TARGET_DIR="$work/target"
cargo test --offline --locked --manifest-path platform/wayland-lab/sway-frame/Cargo.toml
cargo test --offline --locked --manifest-path platform/wayland-lab/niri-focus/Cargo.toml
cd platform/wayland-lab
export TANDEM_MENU_LAYER=1
TANDEM_TITLE_BLUR=1 NIRI_GLASS_DIR="$work/check" bash check-native-glass.sh --unified
TANDEM_TITLE_BLUR=1 TANDEM_FRAME_RECORD=1 NIRI_GLASS_DIR="$work/film" bash check-native-glass.sh --unified
NIRI_GLASS_DIR="$work/held" bash check-native-glass.sh --unified-lock
TANDEM_MENU_LAYER=0 NIRI_GLASS_DIR="$work/lock" bash check-native-glass.sh --unified-lock
python3 -IB review-frame.py "$work/film"
~~~

不录制的一轮额外验证跨行松开。统计取自合成器显示输出编码前的像素。雪峰位于 (162,74)，海岸位于 (452,292)。菜单起点为 (208,42)，尺寸 234 × 166。选择点 (276,98) 同时位于菜单第二行和雪峰标题栏内。区域 (251,90) 至 (412,113) 在悬停前后检查高亮像素，关闭后复测。metrics.json 记录了各次窗口操作、原位还原、模糊对照和最终关闭状态。打包与回退另见[发布检查](RELEASE-CHECKS.md)和[私有 dpkg 检查](../platform/session/UPGRADE-CHECK.md)。

## 视觉测量结果

| 项目 | 浅色 | 深色 |
| --- | ---: | ---: |
| 菜单高亮像素，悬停前 → 悬停 → 关闭 | 0 → 3552 → 0 | 0 → 3552 → 0 |
| 标题栏山脊纹理，模糊后相对模糊前 | 2.49% | 2.58% |
| 双窗恢复后的照片区平均亮度差 | 0 | 0 |
| 双窗恢复后的标题区平均亮度差 | 0 | 0 |
| MP4 时长 | 22.92 秒 | 23.04 秒 |
| 私有显示实际采样数 | 355 | 337 |

H.264 文件输出为每秒 24 帧，包含重复帧。桌面采样受共享机器负载影响。两段均通过 FFmpeg 整段解码。离线页面的主题同步、章节跳转、图片和下载内容通过 DOM 模拟检查，未做实体手机浏览器测试。
