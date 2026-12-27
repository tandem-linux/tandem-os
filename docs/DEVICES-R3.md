# tandem OS · 控制中心与本机助手 R3

## 如何看演示

手机可直接播放 center-light.mp4 与 center-dark.mp4。用浏览器打开离线回放页 tandem-panels.html 可以切换明暗主题、查看菜单和助手截图，或放大画面右上角。宽度不超过 640 像素时默认放大。放大仅调整播放器里的显示范围，下载保留完整桌面。

两段视频都录自实际 C++ / Qt Quick 桌面，1440 × 810，H.264，无声，使用私有 Wayland / Sway、软件渲染和临时用户目录。每秒 24 帧是编码设置，不能推算设备性能。桌面通过正常的 D-Bus 接口访问隔离测试服务。视频里的网络、蓝牙耳机和登录状态都是模拟数据。没有连接真实网络、输入凭据或配对实体设备。截图里的灰色亮度与音量表示测试环境没有这些可用设备。

| 时间约 | 操作 |
| --- | --- |
| 0–3 秒 | 展开控制中心。左侧圆形图标切换开关，名称和箭头进入详情 |
| 3–10 秒 | 点击「扫描」，选择 Tandem guest。当前网络名称和确认信息一起更新 |
| 10–18 秒 | 打开蓝牙，主动发起发现，等待实际程序的 6.5 秒发现窗口 |
| 18 秒至结束 | 点击配对，读取设备状态。按 Esc 回到控制中心 |

## 在桌面使用

- 宽屏顶栏可点无线图标直接进详情。网络详情可以发起临时连接，密码由系统的认证窗口处理。蓝牙配对需要系统代理处理确认。控制中心不保存凭据。
- 打开详情仅刷新状态。需要扫描时点「扫描」。返回、关闭、锁屏时会结束控制中心发起的蓝牙发现并丢弃对应结果。已提交的连接、配对和无线开关操作可能继续执行，关闭面板不会撤销这些操作。Agent 没有新增设备权限。
- 「设置」和控制中心共用一套设备服务。若设置中已有列表，请先在那里收起。仅打开控制中心不会读取或清除设置中的设备列表。
- 配置本地模型后，打开左上角 tandem OS 菜单选择「本机助手」，或按 Ctrl + Shift + K。窄屏支持滚动、Home 和 End。宽屏仍保留顶栏入口。点例句只填充输入框。外部 Agent 接入期间，本机助手入口暂停使用。模型和运行依赖见 docs/AGENT.md。
- 回放页里的助手与菜单是 1024 × 540 实际截图。设备录像、助手入口测试与外部 MCP 接入测试分别运行。本轮没有重新测量模型能力。

## 便携包

适用于 Debian 13 amd64 的独立 Wayland 测试会话。R3 是累计更新，直接配合预览二十原便携包使用。R1、R2 无需另装。两次生成的增量字节一致，核对 1,134 个文件及执行标志，其中 23 个由增量提供。默认目录已存在时会停止。程序不会修改显示管理器或升级系统单元。

把两个文件放到同一目录，核对 SHA-256。原包应为 `bce1e3dfcb12c67a69f2ff04e5f1e9d0e461be7cba51f015d8f04772a141e8b0`，R3 的摘要见随附清单。

~~~sh
sha256sum tandem-os-4.1-preview20-linux-x86_64.tar.gz tandem-desktop-r3.pyz
python3 -IB tandem-desktop-r3.pyz
cd tandem-desktop-r3
TANDEM_INDEX_MODE=embedded ./run.sh --offline --fresh
~~~

这条命令使用临时配置，适合看控制中心。`--fresh` 和 `--inspect` 都不提供日常助手。体验本机助手需要单独准备可信的 Qwen3 权重、运行时及 MCP SDK，按 AGENT.md 进行自检后从正常用户会话启动。包内没有权重。文管、无线和其他设置仍可能影响真实系统，建议在测试账户使用。R2 的索引协议 v2 要求同版桌面和后台。退回早期版本前应先退出新桌面、停用不匹配的服务并按 SEARCH-R2.md 处理测试索引。

## 复验

在源码根目录按项目说明构建。使用普通用户，安装 Qt 5.15 开发组件、Sway、D-Bus、grim 和 FFmpeg。助手测试需按 AGENT.md 导出 TANDEM_AGENT_NODE、TANDEM_AGENT_PYTHON 和 TANDEM_AGENT_MODEL_DIR。以下测试创建独立的无头 Wayland 会话，禁用 XWayland。

~~~sh
./build.sh --agent
./build.sh --gateway
bash scripts/check.sh
OUT=$(mktemp -d)
for theme in light dark; do
    bash apps/desktop/tests/quick-panels.sh assistant "$OUT" 1024 "$theme"
    bash apps/desktop/tests/quick-panels.sh assistant "$OUT" 1440 "$theme"
    bash apps/desktop/tests/quick-panels.sh devices "$OUT" 1024 "$theme"
    TANDEM_RECORD_DEVICES=1 bash apps/desktop/tests/quick-panels.sh devices "$OUT" 1440 "$theme"
    TANDEM_TEST_THEME="$theme" TANDEM_TEST_ASSISTANT_ENTRY=1 TANDEM_MCP_SANDBOX=1 \
        bash apps/desktop/tests/window-actions.sh live
    for screen in controls wifi bluetooth; do
        ffmpeg -nostdin -v error -n -i "$OUT/$screen-1440-$theme.png" -frames:v 1 -q:v 3 -pix_fmt yuvj444p "$OUT/$screen-$theme.jpg"
    done
    for screen in assistant menu; do
        ffmpeg -nostdin -v error -n -i "$OUT/$screen-1024-$theme.png" -frames:v 1 -q:v 3 -pix_fmt yuvj444p "$OUT/$screen-$theme.jpg"
    done
done
python3 -IB apps/desktop/tests/review-panels.py "$OUT"
python3 -IB scripts/search-update.py "$OUT/tandem-desktop-r3.pyz"
~~~

两套主题分别验证真实键鼠打开助手、点选例句、关闭后用快捷键重新打开，以及外部只读授权期间的互斥。设备测试使用检查入口只读控件位置和状态，输入由 Sway 接收。回放结束后仍继续检查拒权、已配对设备连接、面板退出、锁屏和设置之间的列表隔离。最终计数及文件版本见 evidence.json。源码补丁从 R2 源码包起算。验收不包含实体硬件、手机浏览器实机、系统级登录与解锁、自然照片语义、完整 Shortcuts 图形客户端和远端发布。
