# Windows 本地显示通道

使用 [GPU 启动入口](../DEVELOPMENT.md) 创建带 VirGL 的虚拟机。客体 Qt 和 Sway 通过 virtio-vga-gl 将图形工作交给宿主。Windows 显示路径仍有从 GPU 回读、JPEG 编解码、WSL 管道传输、缩放和 Tk 绘制的开销。图形加速不会改变本机语言模型的推理后端。

- `display.cpp` 作为客体桌面用户按需运行。首次连接发送完整画面，此后等候 Wayland 报告变化。协议取自 [wlr-protocols](https://gitlab.freedesktop.org/wlroots/wlr-protocols/-/blob/master/unstable/wlr-screencopy-unstable-v1.xml)，源码中的版权和许可声明随 XML 保留。构建时由 `wayland-scanner` 生成客户端代码。
- 适用于本项目的 amd64 虚拟机。每帧前 20 字节为小端无符号 32 位整数，依次表示 JPEG 字节数、画布宽度和高度、左上角横纵坐标。数据通过私有 virtio 串口及 WSL Unix 套接字送入 Windows 查看器。查看器逐帧合并变化，只有绘制阶段可以跳过过时的完整画面。
- 鼠标和键盘经 QMP 返回，每个连续移动序列保留最后一对坐标。按键和按钮形成边界，防止将点击移动到另一个位置。宿主指针在窗口内显示，截屏不叠加第二个指针。关闭查看器停止本次画面采集，虚拟机继续运行。
- 在 Windows 的 `tandem-distro` 目录执行 `python -B graphics/test_transport.py` 可离线测试区块合并、边界检查和点击顺序。若需测往返时间，先确保专用 GPU 写入层空闲、桌面已解锁、无查看器连接，运行 `python -B graphics/check-display.py --cycles 5`。脚本依次发送 Ctrl+Shift+J 和 Esc。每次统计从发送到 Windows 收到并解码第一张中央区域明显变化画面的时间，输出两组中位数。结果不含 Tk 绘制和物理显示器扫描时间，也不代表持续帧率。

WSL 收到同一次读取中已排队的多行输入后，连续且完整的绝对坐标对只提交末尾的一对。遇到按键、鼠标按钮、滚轮、唤醒等事件时会先提交此前的位置。跨次读取不等待、不合并。在 Linux 运行 `python3 -IB tests/test-gpu-input.py --benchmark` 检查顺序与提交次数。在[局部刷新测试](../DEVELOPMENT.md#测量客体局部刷新)的 `env` 后再加 `TANDEM_QA_POINTER_BURST=1`，可在独立登录版中交替测量积压 0、32、64 组坐标后一次按键的往返时间。重新连接查看器后生效。

## 登录版会话切换

`.\login.ps1 gpu` 使用专用的 `org.tandem.login.0` 端口。端口仅供系统服务使用，当前登录页或桌面的采集进程按该会话的普通用户身份运行。Windows 查看器连接时启动服务，断开时停止。登录页和桌面没有权限直接写入显示或管理端口。

服务只接受 seat0 上本地、活动的 Wayland 会话。系统切换账户时，原合成器的 Wayland 连接结束。服务丢弃不完整数据包，发送固定的五整数头 `(0, 1440, 900, 0, 0)` 让查看器清空整幅旧画面，然后由新会话发送完整首帧。其他零长度包仍会被拒绝。桌面锁定和解锁期间合成器保持运行。

在 [GPU 登录版验收](../DEVELOPMENT.md#构建与复验) 中，同一连接会经历两次登录和一次注销。测试检查三次清屏、采集进程身份、实际打开的渲染设备、查看器关闭后的清理和重新连接后的桌面。可通过 `.\login.ps1 gpu logs` 查看本版的显示服务日志。

## 暂停时的画面与输入

登录版开启 `TANDEM_VIEWER_STATE=1` 时，查看器只处理标准错误上的独立状态行 `TANDEM_VM_PAUSED`、`TANDEM_VM_RUNNING` 和 `TANDEM_VM_WAKE_FAILED`。暂停时遮盖画面、清空待发输入。按 F2 或点恢复后只向本机控制进程送一个 `tandem-wake` 事件。恢复后等待完整帧，旧的局部更新不能解除遮盖。暂停失败可在原窗口重试恢复。

桌面请求由专用串口 `org.tandem.pause.0` 传递。它只允许固定的 `TANDEM_PAUSE_1` 请求和 `TANDEM_READY_1` 回复，客体没有 QMP 访问权。显示连接和暂停端口共用同一把查看器锁。暂停期间断开串口会丢失未交付的回复，因此重新连接时重新排队。无窗口执行 `wake` 时，控制进程临时持有查看器锁，确认端口和监视器属于同一进程，再恢复并等待客体读取。GPU 版收到客体恢复标记后清屏并重新采集。软件渲染版丢弃旧帧缓存。

在 Windows 用 `python -B graphics/test_pause_ui.py` 检查隐藏窗口的遮盖与输入处理。在 Linux 用 `python3 -IB tests/test-guest-pause.py`、`python3 -IB tests/test-pause.py` 和 `python3 -IB tests/test-wake.py` 检查模拟端口、监视器和恢复命令。另见[登录版完整复验](../DEVELOPMENT.md#暂停与恢复)。

## 局部刷新与复验

GPU 查看器把绘制耗时算入 7 毫秒的轮询间隔，至少留 1 毫秒给界面事件。输入队列先处理已有按键和点击。仅有鼠标移动时，额外等一次 3 毫秒合并连续坐标。运行 `python -B graphics/test_pacing.py PATH_TO_1440x900.png`，可在隐藏 Tk 窗口同步比较旧版和新版的绘制间隔。它只测试 Windows 端的调度和图像更新，不反映完整的输入延迟。

「新版体验」窗口把 F1 留给宿主的本机密码帮助。该键不会发给客体。在 Windows 运行 `python -B graphics/test_vm_help.py` 可用模拟数据检查镜像匹配和会话切换，测试不会读取本机初始密码。

即使只有输入光标闪烁，Wayland 也可能报告整屏变化。客体端 `damage.h` 保存上一帧的像素，1440 × 900 时约占 4.94 MiB。在报告范围内逐行比较可见像素，跳过没有变化的画面。变化范围向外对齐到 16 像素并裁至屏幕内，保持 JPEG 分块位置稳定。图像翻转或区域未知时比对整屏。初次连接、缓冲区重建、格式或尺寸变化时重新发送完整画面。

相隔较远的变化最多拆成四个独立的 JPEG 包，沿用原有包头。同行两端发生小变化时必须先确认中间像素未变。区域重叠、过多或节省面积不足时用一个外接矩形。接收端逐包应用，旧版查看器也能解码。客体不会保证多个包同时显示，接收端可能短暂显示尚未全部更新的画面。此项优化随新版虚拟硬盘交付。

在装有 Qt 6 开发工具的 Linux 系统下，从 `graphics` 目录运行以下测试。接收端逐帧还原两种像素格式，检查与编码前画面逐字节一致。JPEG 传输本身有损。

```bash
work=$(mktemp -d)
c++ -std=c++17 -O2 -fPIC test_damage.cpp -o "$work/test-damage" $(pkg-config --cflags --libs Qt6Gui)
"$work/test-damage"
c++ -std=c++17 -O2 -fPIC benchmark_damage.cpp -o "$work/bench" $(pkg-config --cflags --libs Qt6Gui)
"$work/bench"
```

GPU 查看器在接收线程解码 JPEG，再持锁合成补丁，绘制线程每次只取自上次读取以来的变化范围。尺寸变化时必须先收到完整帧。相邻区域合并后，单块更新面积不超过整屏 45% 时保留局部刷新。多块更新最多保留八块，超过八块或累计面积达到整屏三分之一时绘制整屏。关闭连接前有未绘制的画面时，会先显示最后一次合成结果。

缩放时会缓存横向缩放后的图像。局部刷新先更新发生变化的行，再对受影响的列做纵向缩放。两个方向都按完整长度采样，覆盖相邻像素的插值范围。原尺寸不需要缓存，窗口或客体分辨率改变后重建画面。接收到较大的更新时仍整屏绘制。新代码在重新打开查看器后生效，虚拟机可以保持运行。

软件渲染查看器同一时间只发一个截屏请求，Windows 绘制线程取最新完整帧。输入会唤醒采集线程。连续输入时请求间隔至少 20 毫秒，最近 350 毫秒内有输入时空闲轮询间隔为 43 毫秒，之后降到每 180 毫秒一次。最小化后暂停空闲采集。两种模式都在失焦时释放仍按下的鼠标按钮。

在 Windows 下运行 `python -B graphics/test_cpu.py --benchmark` 检查输入排队和最小化、失焦行为，运行 `python -B graphics/test_paint.py --benchmark-bursts` 测量分区绘制。两项测试都不连接虚拟机。在 WSL 中从仓库根目录运行 `python3 -IB tests/test-channel.py` 核对 QMP、QGA 短回包和事件分发。[独立登录虚拟机对照](../DEVELOPMENT.md#测量客体局部刷新)会同时经过真实的按键输入、客体绘制与编码、传输和 WSL 解码。

在 Windows 下执行 `python -B graphics/test_paint.py` 可离线核对原尺寸、单像素边缘、整宽横条、窄列和非整数缩放后的逐像素结果。加上 `--benchmark ../.lab/gpu-review.png` 可用上述往返测试生成的 1440 × 900 图片比较新建图像、复用图像并整幅粘贴、按变化范围刷新三种方式。每轮轮换顺序，预热 4 轮后取 30 轮的中位数。该测试不连接客体，Tk 窗口保持隐藏，只测更新图像的成本。若要在独立待办版上执行往返测试，使用 `python -B graphics/check-display.py --inbox --cycles 5`。此命令向虚拟机发送按键，运行前请确认当前会话仅用于测试。
