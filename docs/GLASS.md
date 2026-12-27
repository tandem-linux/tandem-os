# tandem OS · 玻璃桌面

## 直接试用

在 Debian 13 amd64 本地 Wayland 图形会话中，以普通用户运行。建议使用 Qt Quick 默认的 OpenGL 渲染路径。运行包内带 Qt，系统需要 Wayland 基础库及中文字体。

~~~sh
tar -xzf tandem-agent-wayland-amd64.tar.gz
cd tandem-agent-wayland
QT_QPA_PLATFORM=wayland ./run.sh --fresh --offline --dark
# 关闭程序后再体验浅色
QT_QPA_PLATFORM=wayland ./run.sh --fresh --offline --light
~~~

- 按右上角控制中心图标打开面板。点标题右侧的「…」展开台前调度、小组件、外观和设置入口。音量和亮度按实际可用设备显示，没有设备时保留禁用滑轨。
- 新配置的桌面默认收起小组件。在桌面空白处点右键，选择「显示桌面小组件」。固定项目与原来排列保留，显示小组件时文件图标避让到右侧。老配置按原有显示习惯加载。
- 打开「设计资料」再将其最小化，即可复现参考图中的任务栏标题。菜单跟随前台窗口和通知状态变化。直接运行桌面不会启用 Agent 权限，演练请看 AGENT.md。
- --fresh 使用临时桌面配置，文件管理器仍然能访问真实磁盘。上面的命令没有注册服务或更改登录管理器。

## 自有窗口

文件、手记、设置、许愿画室、生成窗口和独立卡片都由 `AppFrame.qml` 创建。它们属于同一个 Qt Quick 场景。Sway 管理外层 Wayland 窗口，第三方应用和系统文件选择器保留各自的装饰。

- `WindowBar.qml` 统一绘制左上角三色按钮和标题。悬停显示符号，空白处可以拖动、双击最大化或还原，右键打开窗口菜单。右侧双窗图标可直接平铺、最大化、居中和还原。B 版普通窗口居中显示 17 像素标题，浅色雾白、深色墨蓝灰，独立标题栏高 54，带贯通侧栏的窗口为 68，紧凑模式为 50，单位均为逻辑像素。
- `WindowSurface.qml` 让同一块玻璃延伸到侧栏底部，正文区域过渡到不透明底色。自由窗口圆角半径 22，平铺、组合或最大化时为 16。前台投影更深，后台按钮降低饱和度。
- `Main.qml` 把非活动窗口放在桌面背景层。前台窗口采样桌面、组件和下方窗口的合成结果。非活动窗口只采样壁纸，用同一组高斯纹理避免逐窗递归模糊。Qt Quick 软件后端保留颜色、外轮廓和分层投影，实时高斯模糊与边缘折射需要 OpenGL 路径。

### 接入新应用

应用只提供正文就能得到默认标题栏。需要导航或搜索时，在 `AppFrame.qml` 的页面实例中传入 `windowBar:header`。应用根项可公开 `windowTitle` 覆盖显示标题，`windowSidebarWidth` 返回当前可见侧栏的实际宽度，收起时返回 0。正文从标题栏下方开始，页面根项和侧栏背景保持透明。以下示例将已有搜索命令放到标题右边。

~~~qml
Item {
    id: page
    required property WindowBar windowBar
    FileButton {
        parent: page.windowBar.trailing
        anchors.verticalCenter: parent.verticalCenter
        iconName: "search"
        tip: "搜索"
        onClicked: desk.command("search")
    }
}
~~~

左侧操作使用 `windowBar.leading`，根据 `windowBar.availableWidth` 收起次要动作。切换子页面时同步设置操作区的 `visible` 和 `enabled`。应用只负责自身命令，窗口移动、贴边、缩放、关闭和 Dock 动画由公共窗框处理。

在宽度至少 800 的 Wayland 桌面，从 `apps/desktop` 运行 `python3 -B tests/window-frame.py light` 和 `python3 -B tests/window-frame.py dark`。测试会用临时用户目录检查标题栏、窄窗、拖拽、双击、窗控和 Dock 恢复。运行 `tests/window-actions.sh light` 可验证手动调整布局后旧的 Agent 撤销回执失效。

## 实录复验

在主仓运行 `./scripts/review-wayland.sh light /tmp/tandem-light` 或以 dark 指定深色。需要独立 Sway、Qt Wayland、grim、FFmpeg、Inkscape 和 Python 3。只录制新建的无头输出。脚本通过应用检查器定位控件，用 Wayland 虚拟鼠标操作桌面，按采集时间输出 1440 × 810 的 H.264 文件。24 帧封装不能表示显卡性能。

## 为什么调整着色器

原先使用窄描边和角度高光，原稿的左上弧与右下弧还有一片向内逐渐消散的亮区。Glass.qml 现在分别控制背景采样、弧面折射、高光、柔光和阴影。SceneTexture.qml 提供双向高斯模糊。位置按控件几何计算，控件移动或改变尺寸时边缘随之变化，文字和图标保持清晰。壁纸仍来自应用资源。两张设计稿只用于对照，未打包为桌面背景。

如果显式设置 QT_QUICK_BACKEND=software，Qt Quick 软件后端不执行 ShaderEffect。GlassFallback.qml 为控制中心和 Dock 绘制渐变与弧形高光，仍缺少实时折射。Qt Quick 的 OpenGL 后端可由 GPU 或 Mesa llvmpipe 执行，本次没有测量独立显卡帧率。

## 复核条件与差异

按上一轮自适应图标设计稿的 1584 × 990、缩放 1 倍复核。新版由解压后的真实程序运行在隔离 Sway Wayland 会话中。为避免画面停在转场中，采图时开启减少动效。使用模拟设备服务提供连接状态、亮度 72% 和音量 46%，应用仍通过原系统接口取得数据。模拟环境没有装进运行包。历史截图没有接入这些测试设备。

| 检查项 | 设计稿 | 旧版 | 新版 |
| --- | --- | --- | --- |
| 控制中心宽高，逻辑像素 | 约 444 × 322 | 444 × 407 | 444 × 322 |
| 暗色左上弧亮度峰值 | 249 | 160 | 249 |
| 暗色右下弧亮度峰值 | 246 | 163 | 241 |
| 浅色中部平均 RGB | 229,232,237 | 209,228,250 | 230,231,237 |

亮度以 Rec.709 权重计算 8 位 sRGB 码值，不是屏幕亮度或整体还原百分比。暗色左上角高光面积仍有差异，亮度达到 210 的区域在原稿为 123 像素，新版为 172 像素。应用保留 tandem OS 品牌、实时时钟和更多操作。壁纸纹理、字体栅格化以及反光轮廓仍有细微差异。

将对照 PNG 解压到同一目录，使用 Python 3 和 Pillow 复核。以下命令在源码根目录执行，参数依次指向设计稿、旧版和新版。

~~~sh
python3 apps/desktop/tests/measure-glass.py /path/to/design-dark.png /path/to/prior-dark.png /path/to/controls-dark.png
~~~

桌面、卡片、工作区及 Dock 的脚本在 apps/desktop/tests 下。此次通过 desktop.py light、cards.py 和 spaces.py dark --pointer。新包另通过 window-actions.sh light 与 launcher 模式的私有会话复验。
