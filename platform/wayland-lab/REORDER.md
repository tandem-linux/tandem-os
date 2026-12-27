# 用普通左键让两扇平铺窗口换位

在私有 niri 26.04 会话中，按住「海岸」的标题栏，先向下拖到窗口脱离平铺，再把指针横移到「雪峰」右侧松手。拖回时向左侧移动。两次都无需 Super。只向右拖 135 像素也会发出一次 xdg_toplevel.move，但两窗排列不变。这条横向对照可能改变焦点，程序会读取实际结果，再按需点击原窗恢复焦点。

两个 Qt 进程使用[同一套窗框](../../apps/desktop/qml/NativeFrame.qml)。单输出 1280 × 800，缩放 1，间距 24，每窗 604 × 752，圆角 22，标题栏 54。外层无头 Sway 1.10.1 提供私有显示、指针和截图，内层 niri 的 Winit 后端使用软件渲染。未启用 Xwayland 或 xwayland-satellite。没有使用 niri 的移动或聚焦动作。[此前双屏](OUTPUTS.md)在 Sway 下需要 Super，这次只验证 niri 的单屏场景。

## 为什么玻璃在拖动时消失

Qt 通过 [ext-background-effect](TitleBlur.h) 请求标题栏区域。原版 niri 在平铺窗口脱离原列时将整窗透明度过渡到 0.75。上游 src/layout/tile.rs 的 Tile::render 把带透明动画的窗格先画到独立缓冲区。对于配置为 xray false 的窗口，这一步拿不到后面窗口的纹理。标题栏仍透明，却能看清后面的山脊。仅看到客户端的模糊请求无法证明最终画面发生变化。

[实验补丁](niri-drag-blur.patch)让明确配置 xray false 的窗格在透明动画中直接绘制到场景。透明度乘到客户端表面上，背景模糊和阴影留在场景内。开窗动画仍走原来的路径。补丁只用于隔离编译的 niri，未放进预览十八的桌面安装包。本实验的 xray false 规则只匹配 org.tandem.LabOwn。补丁判断的是规则本身，在别的配置里也会影响显式关闭 xray 的其他窗格。多子表面和弹窗叠色、全屏过渡、截屏遮挡及显卡成本尚未充分验证，不宜直接替换登录会话。

### 四组对照

每组都跑浅色与深色，停在按住鼠标尚未松手的位置采集无损画面。除合成器版本和是否请求标题栏模糊外，客户端、布局、背景和手势相同。[比较脚本](compare-reorder.py)把画面转灰度，取标题文字右侧的 84 × 36 区域，计算水平方向相邻像素亮度差绝对值的均值。表中比率等于开启后的均值除以各自关闭时的均值。右边的检测区域避开指针、图标和插入提示。

| niri 26.04 | 主题 | 关闭请求 | 开启请求 | 比率 | 上方与下方对照区的平均变化 |
| --- | --- | ---: | ---: | ---: | ---: |
| 原版 | 浅色 | 5.1295 | 5.1295 | 100% | 0 / 0 |
| 原版 | 深色 | 4.7547 | 4.7547 | 100% | 0 / 0 |
| 补丁 | 浅色 | 5.1295 | 0.3952 | 7.71% | 0 / 0 |
| 补丁 | 深色 | 4.7547 | 0.3648 | 7.67% | 0 / 0 |

回归门槛在试验前固定，要求原始均值超过 1、比率低于 50%、上下对照区平均变化均低于 1。原版两项失败，补丁版两项通过。上下对照区以外的全部像素未做相等性断言。该比率反映局部纹理变化，不能换算为模糊半径或用户偏好。

另用 [静止叠窗实验](NATIVE-GLASS.md)验证两个独立 Qt 进程。此项由合成器规则开启模糊，原版和补丁的 metrics.json 逐字节一致。浅色比率 2.49%，深色 2.58%。静止和拖动取样区域不同。

## 身份与授权

[实验脚本](niri-reorder.py)调用 Rust 的 [open_private_tiled](niri-focus/src/lease.rs) 和[测试入口](niri-focus/tests/real.rs)。它只观察私有会话，未增加面向日常 Agent 的窗口操作。niri IPC 可见整个会话，因此不能把原始连接交给模型。

- 仅接受预先指定的两个 Qt 进程和两个独立窗口 ID。绑定共同工作区、应用标识、两个 pidfd 和 IPC 的对端身份。传入错误的第二窗 ID 必须拒绝。
- 按创建顺序记录两个进程的列号，验证 1、2 → 2、1 → 1、2。每次换位都检查两个窗口 ID、工作区和进程保持不变，各只收到一次来自第一扇窗的原生移动请求。两次换位后旧读取许可均已失效，必须分别重新建立。
- 换回后首次点击就能打开菜单。关闭后采样区与打开前的平均亮度差为 0。随后重新取得许可，再点击另一扇窗，核对焦点变化和旧许可失效。
- 录制结束后再单独重建许可，退出第二个进程。验证旧许可失效，剩下的仍为原进程、原窗口 ID、原工作区且保持焦点。退出同时产生合成器事件，这一项不单独归因于 pidfd。

四组均通过上述步骤。离线 Rust 检查另有 17 项库测试和 1 项入口测试。普通 cargo test 跳过需要真实 Wayland 会话的入口，图形步骤显式调用它。

## 复跑

依赖见 [niri 构建说明](NIRI.md)、[Qt 环境和协议头](UNIFIED.md)及[控件实验](NIRI-CONTROLS.md)。使用 Debian 13 普通账号，准备可执行的 /dev/shm、独立用户命名空间、Pillow、grim、FFmpeg、Qt 5 私有开发头、Wayland 扫描器、协议 XML 和对应 Cargo.lock 所需的离线依赖。运行静态检查前准备解包的桌面并设置 TANDEM_FRAME_DESKTOP 和 TANDEM_QT_RUNTIME。不要修改原始合成器。下例从 tandem-os 根目录执行，NIRI_SOURCE 指向干净的上游 v26.04 源码，NIRI_LAB_BINARY 指向匹配的原版可执行文件。

~~~sh
set -eu
work=$(mktemp -d)
lab="$PWD/platform/wayland-lab"
stock="$NIRI_LAB_BINARY"
cp -R "$NIRI_SOURCE" "$work/niri"
(
  cd "$work/niri"
  echo '43c1f8d8d7b0f0be3253ff9b9cf5240f7be4a69c125724415b8132efa549281e  src/layout/tile.rs' | sha256sum -c -
  patch --batch --fuzz=0 -p1 < "$lab/niri-drag-blur.patch"
  CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_TARGET_DIR="$work/build" \
    cargo build --frozen --offline --no-default-features --package niri --bin niri --jobs 3
)
cd "$lab"
cargo test --offline --locked --manifest-path niri-focus/Cargo.toml
for build in stock fixed
do
  export NIRI_LAB_BINARY="$stock"
  if [ "$build" = fixed ]; then export NIRI_LAB_BINARY="$work/build/debug/niri"; fi
  NIRI_GLASS_DIR="$work/static-$build" bash check-native-glass.sh --overlap
  TANDEM_OUTPUT_DIR="$work/$build-plain" bash check-niri-controls.sh --reorder-control
  TANDEM_OUTPUT_DIR="$work/$build" bash check-niri-controls.sh --record-reorder
done
python3 -IB compare-reorder.py "$work/fixed-plain" "$work/fixed"
python3 -IB compare-reorder.py "$work/stock-plain" "$work/stock"
~~~

最后一条在原版上预期返回 1 并打印两项失败。无需视频时可将 --record-reorder 换成 --reorder。补丁按上游 [niri v26.04](https://github.com/niri-wm/niri/tree/v26.04) 的许可证提供。此处只交付补丁，未分发修改后的 niri 二进制。

## 录像核对

两段补丁实录完整解码通过。浅色 18.667 秒、448 帧，采集 340 个样本。深色 19.042 秒、457 帧，采集 332 个样本。内容为静音 H.264、1280 × 800、24 fps，含重复帧。每段分别在开始、水平对照、向下拉出、换位结束、拉回途中、恢复原位六个时点加 0.10 秒提取录像帧，与同时捕获的合成器图像比较。12 处 SSIM 最低 0.989827。结果只用于核对画面和动作，不能推断显卡帧率。
