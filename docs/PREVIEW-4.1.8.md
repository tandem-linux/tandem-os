# tandem OS 4.1 预览八

## 先看双窗，再看玻璃

在交付目录打开 tandem-review.html，可以切换明暗、按章节观看、下载原视频，并对比同一标题栏的模糊开关。两个 MP4 是真实 Qt 桌面在私有 Sway 中的无声录屏。玻璃截图由 niri 26.04 合成。两组试验都使用软件渲染，桌面和 Qt 运行时取自预览八 deb。只录制了隔离出来的测试画面。

1. 顶部「窗口」菜单可将同一应用的不同预览窗切到前台。先后收起两个窗口，浅色按 1、2 恢复，暗色按 2、1 恢复。恢复后位置、尺寸和照片重叠区域与原始状态相符。旧授权保持失效。见 [双窗操作及故障回测](../platform/wayland-lab/PAIR.md)。
2. [三进程叠窗](../platform/wayland-lab/NATIVE-GLASS.md) 中，跨窗口模糊让标题栏山脊纹理在明暗主题下分别降至原来的 2.49% 和 2.58%。两张照片的对照区域没有变化。暗色标题遇白底时，初测对比度 4.06∶1，提高玻璃底色不透明度后为 4.67∶1。桌面背景下两套标题分别达到 11.97∶1 和 13.11∶1。阴影和四角采样也已通过。
3. 窗口收起后，即使适配器被冻结，单独的只读预览也能自行退出。另一窗仍可恢复。普通应用不会因此丢弃编辑中的内容。Rust 适配器和实验目录中的预览客户端随源码提供。安装包保留默认关闭的桌面接入端，没有替换日常合成器。
4. [MCP 宿主退出](AGENT-LIFETIME.md) 增加了父进程死亡通知、读写断开检测和有上限的排空等待。故障回测使用替身子进程。另在真实 Rust ACI 和 MCP 桥接下验证只读与非法令牌拒绝。锁屏快捷键、相册和分屏用隔离桌面与模拟登录服务回测。
5. [RSS 与 Atom 刷新](RSS-CHECK.md) 在同一订阅源请求失败时保留现有文章，取消或更换订阅源时中止旧请求。回环服务器下测试了实际网络传输。尚未验收公网订阅源与浏览器跳转。

## Debian 13 amd64 试用

以下示例从交付目录开始。需要已有 Wayland 会话及系统依赖。用普通测试账户运行。临时设置及离线参数不隔离账户本身可读的文件。

~~~sh
sha256sum -c SHA256SUMS.txt
dpkg-deb -x tandem-os_4.1.0~preview8-1_amd64.deb preview8
QT_QPA_PLATFORM=wayland preview8/opt/tandem/run.sh --windowed --fresh --offline
~~~

要复验独立窗口，在具备 [开发及测试依赖](../platform/wayland-lab/FRAME.md) 的环境中另行执行。首次需取得锁定的 Cargo 依赖，缓存完整时可略去 fetch 命令。

~~~sh
unzip tandem-os-4.1-preview8-source.zip
export TANDEM_FRAME_DESKTOP="$PWD/preview8/opt/tandem"
export TANDEM_QT_RUNTIME="$TANDEM_FRAME_DESKTOP/runtime"
export TANDEM_OUTPUT_DIR="$(mktemp -d)/frame"
export TANDEM_FRAME_RECORD=1
cd tandem-os
cargo fetch --locked --manifest-path platform/wayland-lab/sway-frame/Cargo.toml
bash platform/wayland-lab/check-frame.sh --pair
export NIRI_GLASS_DIR="$TANDEM_OUTPUT_DIR/overlap"
bash platform/wayland-lab/check-native-glass.sh --overlap
python3 -IB platform/wayland-lab/review-frame.py "$TANDEM_OUTPUT_DIR"
~~~

## 验收范围

详见 [十二项进度](ROADMAP.md)、[可复现打包](RELEASE-CHECKS.md) 与 [私有 dpkg 回退](../platform/session/UPGRADE-CHECK.md)。录像的 H.264 输出为每秒 24 帧，实际采样数单独列在 checks.json 中。该页已用离线脚本核对媒体、下载内容及章节跳转，尚未用实体手机操作。

日常多窗和合成器联动、指定外部 Agent 宿主、实体 GPU、SDDM 登录、安全解锁和设备测试仍待验。语义搜图、完整 Shortcuts 图形应用、远端 CI 和签名发布也未完成。模型和 SDK 需要按 [本机助手配置](AGENT.md) 单独准备。交付范围为桌面程序、源码和验收材料，不包含整机镜像。
