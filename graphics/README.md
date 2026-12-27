# Windows 本地显示通道

使用 [GPU 启动入口](../DEVELOPMENT.md) 创建带 VirGL 的虚拟机。客体 Qt 和 Sway 通过 virtio-vga-gl 将图形工作交给宿主。Windows 显示路径仍有从 GPU 回读、JPEG 编解码、WSL 管道传输、缩放和 Tk 绘制的开销。图形加速不会改变本机语言模型的推理后端。

- `display.cpp` 作为客体桌面用户按需运行。首次连接发送完整画面，此后等候 Wayland 报告变化。协议取自 [wlr-protocols](https://gitlab.freedesktop.org/wlroots/wlr-protocols/-/blob/master/unstable/wlr-screencopy-unstable-v1.xml)，源码中的版权和许可声明随 XML 保留。构建时由 `wayland-scanner` 生成客户端代码。
- 适用于本项目的 amd64 虚拟机。每帧前 20 字节为小端无符号 32 位整数，依次表示 JPEG 字节数、画布宽度和高度、左上角横纵坐标。数据通过私有 virtio 串口及 WSL Unix 套接字送入 Windows 查看器。查看器逐帧合并变化，只有绘制阶段可以跳过过时的完整画面。
- 鼠标和键盘经 QMP 返回，每个连续移动序列保留最后一对坐标。按键和按钮形成边界，防止将点击移动到另一个位置。宿主指针在窗口内显示，截屏不叠加第二个指针。关闭查看器停止本次画面采集，虚拟机继续运行。
- 在 Windows 的 `tandem-distro` 目录执行 `python -B graphics/test_transport.py` 可离线测试区块合并、边界检查和点击顺序。若需测往返时间，先确保专用 GPU 写入层空闲、桌面已解锁、无查看器连接，运行 `python -B graphics/check-display.py --cycles 5`。脚本依次发送 Ctrl+Shift+J 和 Esc。每次统计从发送到 Windows 收到并解码第一张中央区域明显变化画面的时间，输出两组中位数。结果不含 Tk 绘制和物理显示器扫描时间，也不代表持续帧率。

## 局部刷新与复验

GPU 查看器把绘制耗时算入 7 毫秒的轮询间隔，至少留 1 毫秒给界面事件。输入队列先处理已有按键和点击。仅有鼠标移动时，额外等一次 3 毫秒合并连续坐标。运行 `python -B graphics/test_pacing.py PATH_TO_1440x900.png`，可在隐藏 Tk 窗口同步比较旧版和新版的绘制间隔。它只测试 Windows 端的调度和图像更新，不反映完整的输入延迟。

「新版体验」窗口把 F1 留给宿主的本机密码帮助。该键不会发给客体。在 Windows 运行 `python -B graphics/test_vm_help.py` 可用模拟数据检查镜像匹配和会话切换，测试不会读取本机初始密码。

即使只有输入光标闪烁，Wayland 也可能报告整屏变化。客体端 `damage.h` 保存上一帧的像素，1440 × 900 时约占 4.94 MiB。在报告范围内逐行比较可见像素，跳过没有变化的画面。发生变化时，发送包住所有变化的矩形，边缘按 16 像素向外对齐并裁至屏幕内。这样能保持 JPEG 分块位置稳定。图像翻转或区域未知时比对整屏。初次连接、缓冲区重建、格式或尺寸变化时重新发送完整画面。此项优化随新版虚拟硬盘交付。

在装有 Qt 5 开发工具的 Linux 系统下，从 `graphics` 目录运行以下测试。接收端逐帧还原两种像素格式，检查与编码前画面逐字节一致。JPEG 传输本身有损。

```bash
work=$(mktemp -d)
c++ -std=c++17 -O2 -fPIC test_damage.cpp -o "$work/test-damage" $(pkg-config --cflags --libs Qt5Gui)
"$work/test-damage"
```

GPU 查看器在接收线程解码 JPEG，再持锁合成补丁，绘制线程每次只取自上次读取以来的变化范围。尺寸变化时必须先收到完整帧。小于整屏三分之一的更新只向 Tk 图像复制对应的区域。关闭连接前有未绘制的画面时，会先显示最后一次合成结果。

缩放时会缓存横向缩放后的图像。局部刷新先更新发生变化的行，再对受影响的列做纵向缩放。两个方向都按完整长度采样，覆盖相邻像素的插值范围。原尺寸不需要缓存，窗口或客体分辨率改变后重建画面。接收到较大的更新时仍整屏绘制。新代码在重新打开查看器后生效，虚拟机可以保持运行。

在 Windows 下执行 `python -B graphics/test_paint.py` 可离线核对原尺寸、单像素边缘、整宽横条、窄列和非整数缩放后的逐像素结果。加上 `--benchmark ../.lab/gpu-review.png` 可用上述往返测试生成的 1440 × 900 图片比较新建图像、复用图像并整幅粘贴、按变化范围刷新三种方式。每轮轮换顺序，预热 4 轮后取 30 轮的中位数。该测试不连接客体，Tk 窗口保持隐藏，只测更新图像的成本。若要在独立待办版上执行往返测试，使用 `python -B graphics/check-display.py --inbox --cycles 5`。此命令向虚拟机发送按键，运行前请确认当前会话仅用于测试。
