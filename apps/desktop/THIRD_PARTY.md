# tandem 桌面使用的第三方组件

## 当前版本 · 系统 Qt 6

Linux x86_64 桌面和独立索引进程动态链接系统 Qt 6。发行包不复制 Qt 共享库、插件或 QML 模块。Qt Base 提供 Core、Gui、Widgets、Network 和 D-Bus，Qt Declarative 提供 QML、Quick、Controls 和布局。Qt SVG 解码图标，Qt Wayland 连接合成器。着色器由构建机上的 Qt Shader Baker 从项目源码生成。

Qt 版权归 The Qt Company Ltd. 及各文件注明的贡献者所有。Debian 13 中各组件的归属和许可可查 `/usr/share/doc/<软件包名>/copyright`。使用者可以替换 ABI 兼容的 Qt 共享库和插件，重新链接应用，并为调试这些修改进行逆向工程。若另行分发含系统库的镜像，须按镜像实际包含的软件版本保留各自声明、许可和对应源码等材料。[Qt 许可说明](https://www.qt.io/licensing/open-source-lgpl-obligations)

### 构建和核验

在目标发行版的干净源码树中安装匹配的 Qt 6 开发包、moc、qsb 和 [构建依赖](../../README.md)。打包另需 Bash、binutils、GNU coreutils、GNU tar、gzip 和 dpkg。下列命令从源码根目录运行，生成桌面压缩包和 Debian 包，不修改系统设置。

```sh
./build.sh
export SOURCE_DATE_EPOCH=$(git log -1 --format=%ct)
./scripts/package.sh dist --system-qt
./scripts/check-reproducible.sh dist --system-qt
dpkg-deb -f dist/*.deb Depends
```

在 Debian 13 上请用该发行版的 Qt 6.8 和工具链构建。核对来源和依赖后，可在目标机执行 `sudo apt install ./dist/tandem-os_4.1.0~preview22-1_amd64.deb`。安装包提供可选的 Sway 会话和 SDDM 主题，不替换默认会话。其他系统上的 Qt、glibc 和 C++ 运行库版本可能不同。打包器读取 ELF 的 Qt 次版本及 glibc 符号下限，仍需在目标系统实测。

压缩包依赖系统库。解压后先在包目录执行 `sha256sum --strict -c SHA256SUMS` 并检查 `QT6-DEPENDS` 中的 Debian 13 Qt 运行依赖。摘要只校验内容一致性，使用前还应通过可信来源核对包本身。已安装相应依赖时，可在 Wayland 会话运行 `./run.sh --windowed`。使用系统库时请清除旧的 `TANDEM_QT_RUNTIME`，不要混用旧版 `runtime/`。

### 网关和可选 Agent

网关使用 Go 标准库，随桌面附 `LICENSE-Go`，源码副本位于 `services/wish-gateway/LICENSE-Go`。独立 Agent 包不带网关。Agent 版还保留 `LICENSE-ACI`、`tools/wish-model/LICENSE-tandem` 和 `third-party/`。提供构建好的 Agent 组件后，将以下示例中的 `/path/to/notices` 换成实际依赖的版权和许可文件目录。打包器检查目录非空，具体内容需与使用的依赖逐项核对。Node.js、模型及其运行环境另行提供。

```sh
./scripts/package.sh dist-full --system-qt /path/to/notices
./scripts/package-agent.sh dist-agent --system-qt /path/to/notices
```

## 历史版 · 随包 Qt 5

下文仅用于识别和维护带有 `runtime/` 的旧包，包括后文的命令。重建旧包时应使用对应的 [Qt 5 版脚本](https://github.com/tandem-linux/tandem-os/blob/1aff18d2d9ca1b254f67c762340cf5fcfa43edb8/apps/desktop/tools/qt-runtime.sh)。当前脚本拒绝随包运行时和不完整的许可材料。

Linux x86_64 应用通过共享库加载 Qt。随附运行时取自 Riverbank Computing 发布的 PyQt5-Qt5 5.15.19 Linux manylinux2014 x86_64 wheel。该 wheel 的发行元数据声明 LGPLv3。tandem 从中复制 Qt 库、QML 模块和插件，应用直接通过 C++ 调用 Qt。发行包中的 `runtime/SHA256SUMS` 记录每个文件的摘要，`runtime/licenses/Qt-runtime-metadata.txt` 保留原始包元数据。[二进制发行来源](https://pypi.org/project/PyQt5-Qt5/5.15.19/)

| 组件 | 在桌面中的用途 | 版本对应的源码 |
| --- | --- | --- |
| Qt Base | Core、Gui、Widgets、Network、DBus、XCB、图像格式与原生对话框 | [qtbase 5.15.19](https://github.com/qt/qtbase/tree/v5.15.19-lts-lgpl) |
| Qt Declarative | QML 引擎、模型、Qt Quick、布局、窗口和软件渲染 | [qtdeclarative 5.15.19](https://github.com/qt/qtdeclarative/tree/v5.15.19-lts-lgpl) |
| Qt Quick Controls 2 | 控件、样式及 Templates | [qtquickcontrols2 5.15.19](https://github.com/qt/qtquickcontrols2/tree/v5.15.19-lts-lgpl) |
| Qt Graphical Effects | Qt Quick Controls 样式引用的视觉效果 | [qtgraphicaleffects 5.15.19](https://github.com/qt/qtgraphicaleffects/tree/v5.15.19-lts-lgpl) |
| Qt SVG | 应用图标和 SVG 图像解码 | [qtsvg 5.15.19](https://github.com/qt/qtsvg/tree/v5.15.19-lts-lgpl) |
| Qt Wayland | Wayland 客户端、窗口装饰、图形集成和 xdg-shell | [qtwayland 5.15.19](https://github.com/qt/qtwayland/tree/v5.15.19-lts-lgpl) |
| ICU 56.1 | Unicode 文本、国际化和数据 | [Unicode ICU 56.1](https://github.com/unicode-org/icu/tree/release-56-1/icu4c) |

Qt 版权归 The Qt Company Ltd. 及各文件注明的贡献者所有。ICU 56.1 版权归 International Business Machines Corporation、Unicode, Inc. 及原件注明的其他作者所有。Qt 源文件中的单独版权和许可声明继续适用。[Qt 官方代码托管](https://code.qt.io/cgit/qt/) · [Qt 开源许可](https://www.qt.io/licensing/open-source-lgpl-obligations) · [ICU 56.1 版权声明](https://github.com/unicode-org/icu/blob/release-56-1/icu4c/license.html)

### 随附许可

- `runtime/licenses/LGPL-3.0.txt` 是随二进制发行的完整 GNU Lesser General Public License version 3。该许可使用 GPLv3 正文及 LGPLv3 的附加条款。
- `runtime/licenses/GPL-3.0.txt` 是从上述 Qt Base 标签复制的完整 GNU General Public License version 3。
- `runtime/licenses/icu-56.1-license.html` 是 ICU 56.1 完整的版权、许可和附属组件声明。
- `runtime/licenses/qt-components/` 按 Qt 原目录保存各模块源码中的第三方归属、许可和版权文件。部分目录对应上游可选构建配置。具体部署的动态库和插件见 `runtime/SHA256SUMS`。

### 替换和重新链接

使用者可以修改、替换 Qt 共享库，并为调试这些修改进行逆向工程。将自己编译的、ABI 兼容的 Qt 5.15 x86_64 库、对应的插件和 QML 模块分别放入同一个前缀的 `lib/`、`plugins/` 和 `qml/`，然后指定这个前缀启动桌面。

```sh
TANDEM_QT_RUNTIME=/path/to/custom-qt ./run.sh
```

应用也可直接加载同目录下的 `runtime/`。可以替换其中的文件并保留一份原目录用于还原。用系统库运行时，可将 `runtime/` 移出应用目录，再运行 `./run.sh`。使用自己的 Qt 5.15 开发包重新链接应用时，可在源码根目录运行以下命令。Qt 头文件、moc 和目标共享库应来自同一套构建。

```sh
PATH=/path/to/custom-qt/bin:"$PATH" \
PKG_CONFIG_PATH=/path/to/custom-qt/lib/pkgconfig \
QT_MOC=/path/to/custom-qt/bin/moc ./build.sh
TANDEM_QT_RUNTIME=/path/to/custom-qt ./run.sh
```

### 重建运行时和分发源码

在 Linux 打包机上解开上面指定的 wheel，运行下列命令。输出目录须是一个新路径。第三个参数可选，提供已填好的缓存时可离线打包。首次填充缓存需要访问 Qt 官方项目镜像和 ICU 上游。工具校验 QtCore 与源码归档摘要，并复制许可原件。组装使用 Bash、GNU tar、coreutils、binutils 和 curl，运行桌面只需要对应平台的系统图形、字体和基础系统库。

```sh
./tools/qt-runtime.sh /path/to/unpacked/PyQt5/Qt5 ./runtime /path/to/source-cache
(cd runtime && sha256sum -c SHA256SUMS)
```

上表链接标识 Qt 5.15.19 对应的官方公开源码标签和 ICU 56.1 源码。wheel 元数据没有列出打包者构建配置或补丁清单。对外分发二进制时，应同时向接收者提供与该份二进制对应的完整源码、实际使用的修改及构建和安装脚本，可将这些材料与应用放在同一下载位置，并保留许可和版权声明。发行者应向二进制供应方核对其构建材料，或从自己保存的源码构建并分发可追溯的 Qt。此处的链接与摘要记录上游来源。

### Go 网关

4.0 的网关使用 Go 1.24.4 标准库编译，未引入第三方 Go 模块。发行包附 LICENSE-Go，源码树中的副本位于 services/wish-gateway/LICENSE-Go。Node.js 和 curl 由操作系统单独提供。
