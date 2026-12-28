# 窗口拖动的渲染开销

在文件窗口上方来回拖动设置窗口时，原先两扇窗口都在整块表面上计算玻璃阴影、折射、反光和背景采样，正文随后遮住了大部分计算结果。静止双窗的两秒观察段里没有连续渲染。此次改动只处理拖动等需要重绘的场景。

[WindowSurface.qml](../apps/desktop/qml/WindowSurface.qml) 向 [Glass.qml](../apps/desktop/qml/Glass.qml) 标出完全不透明的正文内部。[玻璃着色器](../apps/desktop/qml/shaders/glass.frag) 在这部分像素上提前结束。顶部渐变、侧栏、圆角和边缘保留原有计算。缩小窗口、窗口淡出和透明背景不使用该快捷路径。没有改动动效时长、模糊分辨率或 Qt Quick 软件后端的样式。

## 怎么复验

从仓库根目录以普通用户运行。需要 Python 3、Bash、GNU coreutils、Sway、Mesa llvmpipe 和 [Qt 6 桌面构建依赖](../apps/desktop/README.md#从源码构建)。改动 GLSL 后须用匹配版本的 qsb 重建 `.frag.qsb`。构建脚本会按文件时间检查着色器，比较不同版本时建议使用各自独立的干净目录。

```sh
./build.sh --native
python3 -IB apps/desktop/tests/test-render-budget.py
bash apps/desktop/tests/check-desktop-frames.sh light --seconds 6
bash apps/desktop/tests/check-desktop-frames.sh dark --seconds 6
```

[启动脚本](../apps/desktop/tests/check-desktop-frames.sh) 为每轮建立独立的临时主目录和 1440 × 810 无头 Sway，关闭 Xwayland 和实际输入设备，不沿用当前登录的显示和总线地址。Qt 通过 Wayland 使用软件 OpenGL，llvmpipe 设为两个工作线程。无需登录管理器或 Agent。运行时长可选 6、15、30 秒。

比较前后版本时，使用同一份新版[测量脚本](../apps/desktop/tests/render-budget.py)。设 `BASE`、`NEW` 分别为两套已构建的 `apps/desktop` 绝对路径。对同一主题先测旧版再测新版，随后倒序复测，以检查宿主负载的影响。

```sh
for theme in light dark; do
  for app in "$BASE" "$NEW" "$NEW" "$BASE"; do
    TANDEM_DESKTOP_DIR="$app" bash apps/desktop/tests/check-desktop-frames.sh "$theme" --seconds 6
  done
done
```

脚本通过独立桌面的检查接口打开文件和设置，以最高每秒 60 次的频率左右拖动设置标题栏，验证实际位移和释放后归位。统计区间排除启动、打开窗口和预热。输出中的 `samples` 来自 Qt 渲染循环完成记录，`loop_ms` 含同步、渲染与交换等待，`cpu_ms_per_sample` 为桌面进程各线程消耗的 CPU 时间除以样本数。CPU 时间取自 Linux 的 `/proc`，不包含 Sway 和测试驱动。多线程 CPU 总时间可以超过实时时间。

## 本次对照

Ubuntu WSL，Sway 1.11，Qt 6.10.2 线程渲染循环，Mesa 26.0.3 llvmpipe。复用同一份原生桌面程序和资源，只更换上述两个 QML 文件及玻璃着色器。每轮实测往返跨度 176 逻辑像素。下表各列均按改动前 → 改动后排列。

| 主题与运行顺序 | 六秒渲染样本 | 每个样本 CPU 毫秒 | 渲染循环 P50 毫秒 | P95 毫秒 |
| --- | ---: | ---: | ---: | ---: |
| 浅色，先旧后新 | 159 → 187 | 75.35 → 62.89 | 36 → 29 | 47 → 44 |
| 深色，先旧后新 | 178 → 222 | 67.25 → 53.47 | 32 → 26 | 39 → 31 |
| 深色，先新后旧 | 178 → 218 | 67.47 → 54.68 | 32 → 26 | 38 → 33 |
| 浅色，先新后旧 | 148 → 234 | 81.22 → 50.85 | 39 → 24 | 50 → 29 |

四组等权平均，每个渲染样本的 CPU 时间从 72.82 降至 55.47 毫秒，约减少 24%。浅色两轮波动较大，首轮 P99 从 55 升至 71 毫秒，仍有偶发长帧。上述样本数不能直接换算成显示器实际帧率、鼠标响应延迟或整机节电幅度。

另在同分辨率的两套私有桌面里将设置窗口拖回原位并释放，等待 400 毫秒后通过 `--inspect` 的 `capture` 保存 PNG。比较解码后的完整图像，浅色有 13 个像素不同，深色有 25 个像素不同，单通道最大差异为 2/255。此对照只覆盖双窗静态落点。实体显卡、虚拟机图像传输和高分辨率显示仍需单独测量。
