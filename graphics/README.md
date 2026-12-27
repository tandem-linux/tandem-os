# Windows 本地显示通道

使用 [GPU 启动入口](../DEVELOPMENT.md) 创建带 VirGL 的虚拟机。客体 Qt 和 Sway 通过 virtio-vga-gl 将图形工作交给宿主。Windows 显示路径仍有从 GPU 回读、JPEG 编解码、WSL 管道传输、缩放和 Tk 绘制的开销。图形加速不会改变本机语言模型的推理后端。

- `display.cpp` 作为客体桌面用户按需运行。首次连接发送完整画面，此后等候 Wayland 报告变化，按变化区域的外接矩形更新。协议取自 [wlr-protocols](https://gitlab.freedesktop.org/wlroots/wlr-protocols/-/blob/master/unstable/wlr-screencopy-unstable-v1.xml)，源码中的版权和许可声明随 XML 保留。构建时由 `wayland-scanner` 生成客户端代码。
- 适用于本项目的 amd64 虚拟机。每帧前 20 字节为小端无符号 32 位整数，依次表示 JPEG 字节数、画布宽度和高度、左上角横纵坐标。数据通过私有 virtio 串口及 WSL Unix 套接字送入 Windows 查看器。查看器逐帧合并变化，只有绘制阶段可以跳过过时的完整画面。
- 鼠标和键盘经 QMP 返回，每个连续移动序列保留最后一对坐标。按键和按钮形成边界，防止将点击移动到另一个位置。宿主指针在窗口内显示，截屏不叠加第二个指针。关闭查看器停止本次画面采集，虚拟机继续运行。
- 在 Windows 的 `tandem-distro` 目录执行 `python -B graphics/test_transport.py` 可离线测试区块合并、边界检查和点击顺序。若需测往返时间，先确保专用 GPU 写入层空闲、桌面已解锁、无查看器连接，运行 `python -B graphics/check-display.py --cycles 5`。脚本依次发送 Ctrl+Shift+J 和 Esc。每次统计从发送到 Windows 收到并解码第一张中央区域明显变化画面的时间，输出两组中位数。结果不含 Tk 绘制和物理显示器扫描时间，也不代表持续帧率。

## 局部刷新与复验

GPU 查看器在接收线程解码 JPEG，再持锁合成补丁，绘制线程每次只取自上次读取以来的变化范围。尺寸变化时必须先收到完整帧。原尺寸显示时，小于整屏三分之一的更新直接复制到现有 Tk 图像。缩放时整幅重采样，避免局部插值产生接缝。关闭连接前有未绘制的画面时，会先显示最后一次合成结果。

在 Windows 下执行 `python -B graphics/test_paint.py` 可离线核对原尺寸、边缘更新和缩放后的像素。加上 `--benchmark ../.lab/gpu-review.png` 可用上述往返测试生成的 1440 × 900 图片比较重建图像与复用图像各 30 次的中位数。该测试不连接客体，Tk 窗口保持隐藏，只测更新图像的成本。若要在独立待办版上执行往返测试，使用 `python -B graphics/check-display.py --inbox --cycles 5`。此命令向虚拟机发送按键，运行前请确认当前会话仅用于测试。
