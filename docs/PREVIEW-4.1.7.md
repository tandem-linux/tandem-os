# tandem OS 4.1 预览七 · 验收说明

这次验证一件具体的事。独立应用放大后，点黄灯收起，再从桌面程序坞点回来，原来的窗口、照片和尺寸都应保留。窗口恢复后，Agent 不应重新获得已经失效的权限。

## 先看实际画面

打开 tandem-review.html 可离线切换主题和跳转章节。若手机限制本地网页播放，可直接打开 light.mp4 或 dark.mp4。原片为私有 Wayland 会话的无声录屏，1440 × 810，H.264，24 帧每秒。软件渲染时有重复帧，不能用于评价显卡性能。手机网页已做媒体字节与控件逻辑检查，尚未在实体手机上验收。

| 操作 | 浅色主题 | 深色主题 |
| --- | --- | --- |
| 普通浮窗 | light-normal.jpg | dark-normal.jpg |
| 绿灯放大 | light-zoom.jpg | dark-zoom.jpg |
| 黄灯收起，Dock 显示预览 | light-dock.jpg | dark-dock.jpg |
| 切换照片并再次恢复 | light-restored.jpg | dark-restored.jpg |

顶栏和 Dock 来自预览七安装包中的真实桌面。照片窗口是独立的 Qt 测试应用，使用公共 B 版标题栏、22 像素圆角、描边和阴影。两张照片使用现有桌面素材。最小化动画仅收缩应用自己的透明表面，实际隐藏与恢复由合成器执行。Sway 这一段没有跨窗口背景高斯模糊。

## 结果与边界

- 放大前后保留相同的窗口号与进程。浅色窗口从 908 × 580 放大到 1416 × 646，深色放大到 1416 × 640，两个主题都能回到初始位置和大小。除了窗口树，还核对了照片区域、Dock 入口和应用退出。
- 在失焦前重新授权，期间不查询，恢复后旧授权仍然无效。错误的 PID 和 pidfd 配对均拒绝。适配器退出、桌面退出和适配器无响应三项故障均未留下隐藏的预览。自动关闭只用于一次性只读预览。
- 私有 Rust 适配器只接收当前自有预览和 Dock 的三个固定动作。未把原始 Sway IPC 或写操作交给 Agent。默认桌面不运行适配器。未安装新窗管，未改变用户登录设置。
- 对照组中 Sway 原生最大化和最小化均没有改变浮窗状态。niri 26.04 的浮动和平铺窗口都可以原生放大和还原，最小化后仍然可见。niri 是候选，用户之前提到的具体项目仍未确定。
- 文件恢复实验用固定临时样本完成 9 组内核检查和 320 次独立进程调用。其中 16 次外部强制中断覆盖执行中、恢复中再次中断与双名冲突。遇到身份、权限或授权变化会停止。不能安全判断归属的冲突需要人工核查。没有开启日常文件的 MCP 写权限。
- 天气组件的损坏缓存、换城期间迟到的旧响应和超时问题已修复。5 类异常缓存和 13 类错误响应通过回测。真实天气服务受直连 DNS 与代理 CONNECT 403 限制，未完成线上验收。

## 在 Debian 13 amd64 上试用

先在已有 Wayland 会话中用普通账号运行。完整交付目录可以执行下列命令。临时设置和离线选项不会隔离本地文件，建议使用专门的测试账号和样本文件。

~~~sh
sha256sum -c SHA256SUMS.txt
dpkg-deb -x tandem-os_4.1.0~preview7-1_amd64.deb preview7
QT_QPA_PLATFORM=wayland preview7/opt/tandem/run.sh --windowed --fresh --offline
~~~

要复现影片里的独立窗口，请先安装开发和测试依赖，见主仓 platform/wayland-lab/FRAME.md。安装包只包含桌面端和公共窗框。Rust 适配器、只读预览与回测启动器一起随源码交付。解包后从同一目录执行以下命令。

~~~sh
unzip tandem-os-4.1-preview7-source.zip
export TANDEM_FRAME_DESKTOP="$PWD/preview7/opt/tandem"
export TANDEM_QT_RUNTIME="$TANDEM_FRAME_DESKTOP/runtime"
export TANDEM_OUTPUT_DIR="$(mktemp -d)/frame"
export TANDEM_FRAME_RECORD=1
cd tandem-os
cargo fetch --locked --manifest-path platform/wayland-lab/sway-frame/Cargo.toml
bash platform/wayland-lab/check-frame.sh
~~~

已有完整 Cargo 缓存时省略 fetch。回测自行创建一次性无头显示环境，不会接管日常桌面。重新录制应重新标注三个章节秒数，写入回测目录的 chapters.json，再在主仓使用 python3 -IB platform/wayland-lab/review-frame.py "$TANDEM_OUTPUT_DIR" 生成观看页。

## 发布验证

两次构建的 Debian 包相同，便携包也相同。此处提供 Debian 包和主仓源码。私有 dpkg 测试完成预览六到预览七的升级、回退和清除。回退后原先 1,115 个文件及模式完全匹配，8 份包外样本全程不变。跳过真实依赖安装与系统触发器。

frame.json 是本次实录对应的窗口观测。checks.json 汇总其他测试和限制。完整 12 项计划见源码 docs/ROADMAP.md。实机 GPU、物理设备、登录解锁、休眠恢复、多窗口长期运行、照片跨模态检索、完整 Shortcuts 图形客户端和正式发布仍待验收。没有生成启动镜像、上传 GitHub 或签署安装包。
