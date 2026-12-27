# 浅色和深色窗口的 niri 后景模糊实测

在私有的无头 Sway 中运行 niri 26.04 的 Winit 后端，两个独立的 Qt 5.15 进程分别绘制场景和前景窗口。niri 将下层窗口的图像模糊后透过前景侧栏显示。每个主题各重启两次嵌套合成器，唯一变化是窗口规则中的 `blur true` 或 `blur false`。

## 复验

依赖与版本见 [NIRI.md](NIRI.md)。额外要求 `grim` 与系统 Python 的 Pillow。如指定 `SWAY_LAB_PREFIX`，其中应同时含有 `bin/sway` 和 `bin/grim`。该模式不构建 Rust 焦点探针。

~~~sh
cd platform/wayland-lab
export NIRI_LAB_BINARY="$(command -v niri)"
export NIRI_GLASS_DIR="$(mktemp -d)"
./check-niri.sh --glass
ls "$NIRI_GLASS_DIR"
~~~

[启动器](check-niri.sh) 隔离挂载、网络、运行目录和 Wayland 套接字，仅将本次临时截图目录挂为可写的导出区。未传入当前会话或图形设备。内层 niri 和外层 Sway 均禁用 Xwayland。外层 `grim` 从私有 Sway 的 1280 × 800 输出读取完整 PPM 帧。通过断言后，启动器才将四张 JPEG 和实测 `results.json` 复制到输出目录，同名文件会覆盖。没有设置输出目录时写入脚本旁的 `niri-glass-output`。

## 如何区分透明与后景模糊

- [Glass.qml](Glass.qml) 内的场景进程绘制左右镜像的项目壁纸，前景进程绘制 880 × 572 透明底窗，复用 [WindowBar.qml](../../apps/desktop/qml/WindowBar.qml)。侧栏宽 230 像素，仅叠加半透明底色和正常的文字、图标。右侧独立显示未镜像的壁纸预览。前景没有采集屏幕，也没有为侧栏生成模糊贴图。
- [niri-lab.py](niri-lab.py) 仅对 `org.tandem.LabOwn` 设置 22 像素圆角、几何裁剪、阴影和 `background-effect`。显式设置 `xray false` 后，背景采样包括实际下层窗口。全局参数为 3 次下采样、偏移 3、噪声 0、饱和度 1。见 [niri 上游说明](https://github.com/niri-wm/niri/blob/v26.04/docs/wiki/Window-Effects.md)。
- 在 JPEG 编码前，对原始画面转灰度，计算侧栏空白区 `(226,467)–(400,586)` 水平方向相邻像素的平均绝对亮度差。边缘越柔和，这个值越低。窗外对照区 `(107,460)–(151,611)` 比较两帧同位置像素的平均绝对差。坐标右下界不包含在内。
- 自动通过条件为关闭模糊时侧栏值大于 1，开启后低于原值的一半，且窗外对照差小于 1。对照区用于排除整屏模糊和场景变化。保存的 JPEG 仅用于目视核对。

| 主题 | 关闭模糊 | 开启模糊 | 侧栏相邻像素差降幅 | 窗外对照差 |
| --- | ---: | ---: | ---: | ---: |
| 浅色 | 6.9385 | 0.1802 | 97.40% | 0.0000 |
| 深色 | 1.6652 | 0.0825 | 95.04% | 0.0000 |

截图为 `light-off.jpg`、`light-on.jpg`、`dark-off.jpg`、`dark-on.jpg`。这组数据验证软件渲染下静止浮动窗口的跨进程背景模糊。外观页是实验用界面，未接入系统设置。正式桌面、第三方窗口、硬件加速和实际动画帧率仍需分别验收。上游将非 xray 模式标记为实验特性，窗口开合动画和拖动平铺窗口时可能暂时丢失效果。本次关闭了动画。
