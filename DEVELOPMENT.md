# 本地虚拟机开发与测试

自动登录各版支持[离线试装、回退和切回新版](UPDATES.md)。某个版本开始使用试装后，关机再执行该版本的 `open` 会恢复所选会话。要主动新建写入层，请使用 `start`。

## 独立登录版

### 从 Qt 5 构建目录升级

先按下文运行 `bash tests/lab-native.sh login`。脚本会在开发根内补足 Qt 6 运行库和构建工具，再生成桌面、索引与三个 `.frag.qsb`。更新 C++、构建脚本或着色器后请重做这一步。`build.sh refresh` 只同步兼容的源码，保留 Debian 生成的着色器。不要将旧版的 Qt 5 二进制重打包为新版。旧镜像的增量验收工具 `tests/lab-package.py` 绑定历史基盘，重放时使用该版本的脚本和源码。新构建使用下文的登录版流程。

需要保留现有默认版本时，给镜像构建命令添加 `TANDEM_KEEP_CURRENT=1`。凭据、摘要和新镜像仍按新的构建号记录，`current` 链接保持不变。临时原始磁盘和压缩文件可用 `TANDEM_IMAGE_SCRATCH` 指向单独的 Linux 文件系统目录，要求绝对路径、root 所有、权限 0700、支持 loop 设备并有足够可用空间。不要把普通 Windows 共享目录直接作为临时构建根。

在 Windows PowerShell 7 中进入本仓库。使用 VirGL 时运行 `.\login.ps1 gpu`，使用软件渲染时运行 `.\login.ps1`。首次打开会使用 `H:\tandem-linux\vm-login` 下的新写入层。以后优先连接运行中的虚拟机，已关机则恢复原来的磁盘。重新构建镜像不会替换已有写入层。两版分别使用 `~/.local/state/tandem-vm-login-gpu` 和 `~/.local/state/tandem-vm-login`。窗口、磁盘、显示连接都相互独立。初始密码与基盘对应，两个写入层如果使用同一基盘，初始密码也相同。

下面列出软件渲染版命令。GPU 版在脚本名后加 `gpu`，例如 `.\login.ps1 gpu check`。它会检查当前登录界面或桌面的合成器和 Qt 进程是否打开渲染设备，同时输出该会话中的 OpenGL 渲染器。出现 `virgl (D3D12 (NVIDIA ...))` 表示走了本机 NVIDIA 显卡。GPU 版需要带 `login-gpu.sha256` 的新镜像，登录页出现前窗口会短暂显示正在连接。

| 命令 | 行为 |
| --- | --- |
| `.\login.ps1 open` | 打开或恢复登录版，并启动 Windows 查看器。已打开窗口时请直接切换到该窗口 |
| `.\login.ps1 start` | 只在首次使用时创建写入层并无窗口启动，检测到已有会话则拒绝覆盖 |
| `.\login.ps1 view` | 仅连接已经运行的登录版 |
| `.\login.ps1 info` | 检查 QEMU 与 KVM |
| `.\login.ps1 check` | 检查当前活动的 SDDM 会话或已登录的用户桌面 |
| `.\login.ps1 logs` | 读取登录版这次启动的 SDDM 和桌面用户日志 |
| `.\login.ps1 wake` | 恢复本版本已暂停的会话，即使查看器已经关闭。不会启动已关机的虚拟机 |
| `.\login.ps1 password` | 和窗口内的 F1 一样，打开当前镜像的初始密码提示。需要主动点击才显示 |
| `.\login.ps1 stop` | 请求正常关机。下次用 open 启动，仍需登录 |

启动后单用户直接输入密码，按回车。密码已改过时用新密码。按 **Ctrl+Alt+L** 锁定，解锁后仍在原来的桌面。保存文件后按 **Ctrl+Q** 注销，重新登录会创建新会话。若登录版正在运行，关闭查看器只会断开显示。

两个版本使用 4 个虚拟 CPU、3 GiB 内存和 KVM，默认不接入网络。软件渲染版通过 virtio-vga 和 QMP 取图。GPU 版通过 virtio-vga-gl 和[专用显示通道](graphics/README.md#登录版会话切换)接收局部更新。键鼠均通过本机 QMP 传递。宿主保留虚拟机管理通道和初始密码文件，请仅存放开发测试数据。

### 指定登录镜像版本

已有登录版会话时，默认入口继续使用原来的写入层。要保留它并试用别的构建，指定 `H:\tandem-linux\vm-login` 下完整的镜像目录名。版本号区分大小写。下面几条命令均只操作指定版本的 GPU 会话。

```powershell
$version = 'debian13-20261227-232001-hvGilc'
.\login.ps1 gpu build $version
.\login.ps1 gpu build $version check
.\login.ps1 gpu build $version view
.\login.ps1 gpu build $version stop
```

首条命令创建或恢复窗口。用 `view` 重新连接已经运行的版本。也支持上表中的其他操作。去掉 `gpu` 可使用同一镜像的另一个软件渲染会话。窗口标题和 F1 帮助会列出构建号。`vm.py - sessions` 和 `vm.py - load` 用 `login-gpu@构建号` 或 `login@构建号` 标识这些会话。

此功能供本机构建使用。每次冷启动会核对 WSL 构建目录中的独立摘要记录、H 盘清单和实际基盘，可能需要几十秒。恢复前还会核对原写入层的基盘路径。记录或初始密码文件缺失时会停止。请重新构建，勿用 H 盘清单自行替代构建记录。自动选择的默认登录版与指定构建号的登录版各有独立写入层，即使二者恰好使用同一基盘。

### 构建与复验

#### 新机器首次准备

需要 x86_64 主机、名为 `Ubuntu` 的 WSL2 发行版和普通默认用户。本机用户 UID 为 1000。WSL 需要可用的 KVM、loop 设备、挂载命名空间和 OverlayFS。先确认 `/mnt/h` 真的是 H 盘挂载点，镜像会写入 `H:\tandem-linux\vm-login`，原生构建目录和初始密码留在 WSL。Windows 查看器使用 PowerShell 7、带 Tk 和 Pillow 的 Python。GPU 运行还需要 WSLg 和支持 VirGL 的 QEMU。

在一个空目录里检出以下两个工作目录。桌面和索引服务使用 Debian 13 的系统 Qt 6.8，与登录页使用同一套 Qt。依赖见 [qt6-runtime](qt6-runtime)。

```bash
git clone --single-branch --branch vm/tandem-distro https://github.com/tandem-linux/tandem-os.git tandem-distro
git clone --single-branch --branch main https://github.com/tandem-linux/tandem-os.git tandem-os
```

在 WSL 中进入 `tandem-distro`，安装[基础构建依赖](README.md#在-ubuntu-或-debian-重新构建)中列出的软件包，另需近期 Rust 稳定版、Go 1.22 以上、Python 3.11 以上、编译工具和带 JPEG 的 Pillow。首次准备要从 Debian 和 Cargo 下载依赖，已备好缓存时可按[附加组件说明](BUILD-AGENT.md)离线编译。在同一个 Bash 终端执行以下步骤。

```bash
set -euo pipefail
mountpoint -q /mnt/h
test -c /dev/kvm
sudo apt-get install --no-install-recommends build-essential pkg-config python3-pil curl
out="$HOME/tandem-build/agent-$(date +%Y%m%d-%H%M%S)"
bash stage-agent.sh "$out"

# 只有首次缺少开发根目录时才运行 bootstrap。普通 build.sh bootstrap 使用另一目录。
if ! sudo test -f /var/tmp/tandem-distro-dev/root/etc/debian_version; then
    sudo bash dev.sh bootstrap
fi
sudo bash tests/lab-native.sh login

tmp=$(mktemp -d)
src="$tmp/swaylock_1.8.2.orig.tar.gz"
curl -fL https://deb.debian.org/debian/pool/main/s/swaylock/swaylock_1.8.2.orig.tar.gz -o "$src"
sudo bash build-locker.sh "$src" | tee "$tmp/locker.log"
locker=$(sed -n 's/^TANDEM_LOCK_DIR=//p' "$tmp/locker.log")
[[ $locker =~ ^/var/tmp/tandem-login-build/locker-[[:alnum:]]{8}$ ]]
common=(TANDEM_EXTRAS="$out" TANDEM_LOCK_DIR="$locker" TANDEM_VM_TIMEZONE=Asia/Shanghai
        TANDEM_TRAVEL_DEMO=1 TANDEM_WIFI_AGENT=1 TANDEM_BROWSER=1)
```

[锁屏构建脚本](build-locker.sh)在临时叠加层安装开发依赖。桌面源码内的构建脚本先验证 swaylock 1.8.2 的 SHA-256，再在无网络的 Debian 环境以普通权限编译。可直接使用已保存的源码压缩包。若有与当前 Debian 索引匹配的完整依赖缓存，在 `sudo` 后加 `env TANDEM_LOCK_CACHE=/绝对路径/archives`。传入专用目录，脚本将逐个核对其中的 deb 文件并禁止补下载。默认构建不会自动选择上次新生成的 `locker-XXXXXXXX`，请传入当前的 `TANDEM_LOCK_DIR`。

#### 选择镜像

以下两种构建任选其一，沿用上一步的变量。它们都保留 SDDM、定制锁屏、中文输入、ACI、本机提醒、示例清单应用、浏览器和系统服务。普通启动没有网卡。

**不带模型**时无需准备模型权重。手选图片、本机规划规则和普通索引仍可用。通过语言模型控制窗口、BGE 和 CLIP 语义检索不可用。此选项只供 `login` 使用，同时传入任意模型目录或压缩包会报错。

```bash
sudo env "${common[@]}" TANDEM_LOGIN_NO_MODELS=1 bash build-inbox.sh login
```

**完整版**需要另行准备 [Qwen3 运行目录](model/README.md#从固定版本重建)及[中文语义组件](#后台索引与中文语义检索)。以下是本机路径。

```bash
sudo env "${common[@]}" \
  TANDEM_AI_DIR="$HOME/tandem-qwen-test/debian13" \
  TANDEM_CLIP_DIR=/mnt/h/tandem-linux/models/chinese-clip-f2690486-int8 \
  TANDEM_BGE_ARCHIVE=/mnt/h/tandem-linux/models/bge-small-zh-v1.5-int8-1.0.0.tgz \
  bash build-inbox.sh login
```

#### 验证登录和任务

从 `Built` 行复制自己的绝对路径，并核对 WSL 构建记录。以下示例指向本机的完整版。若用了无模型版，需要将 `qa=()` 换成 `qa=(TANDEM_QA_NO_MODELS=1)`，测试将检查模型目录和环境覆盖都不存在。不要在有模型的构建中启用它。

```bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261228-090418-gFNOXH/tandem.qcow2
folder=$(dirname "$disk")
version=$(basename "$folder")
digest=$(sudo cut -d' ' -f1 "/var/tmp/tandem-login-build/$version.sha256")
(cd "$folder" && sha256sum -c SHA256SUMS)
qa=()
check_login() {
    sudo env TANDEM_DEV_UID="$(id -u)" "${qa[@]}" "$@" bash tests/lab-lock.sh "$disk" "$digest" gpu
}
check_login
check_login TANDEM_QA_DESKTOP=manual TANDEM_QA_PICK_BOTH=1
check_login TANDEM_QA_DESKTOP=reminder TANDEM_QA_WEEK=1
check_login TANDEM_QA_DESKTOP=files TANDEM_QA_FILE_DETAILS=1
check_login TANDEM_QA_DESKTOP=files TANDEM_QA_TRASH=1
check_login TANDEM_QA_REVIEW=1 TANDEM_QA_LIST_HISTORY=1 TANDEM_QA_DELIVERIES=1
```

可去掉函数末尾的 `gpu` 复验软件渲染版。不同用例分别创建临时写入层，登录前核实没有用户桌面，使用一次性测试账户密码，完成后核对基盘。只运行 `check_login` 会测试明暗切换、大小写提示、登录、输入法、音频、网络管理和索引服务、锁屏、注销、重新登录及设置持久性。不会读构建时的初始密码。手选用例在未授权索引的目录验证「手记和清单」只使用手选图片，提醒用例使用下周一上午九点，交付用例验证询问「这份清单交给了哪些应用？」后仍须单独核对副本。

### Qt 6 登录版专项复验

使用带对应功能的新镜像。将上方的 `disk` 设为要复验的本地基盘，重新读取构建时保留的可信摘要，再调用 `check_login`。无模型版本只运行不依赖模型的操作，按构建配置设置 `qa=(TANDEM_QA_NO_MODELS=1)`。旧版的基盘可能缺少下列功能。

```bash
check_login TANDEM_QA_DESKTOP=note-list
check_login TANDEM_QA_DESKTOP=reminder TANDEM_QA_CALENDAR_FILE=1
check_login TANDEM_QA_DESKTOP=browser TANDEM_QA_WORKSPACES=1
check_login TANDEM_QA_DESKTOP=terminal TANDEM_QA_WORKSPACES=1
check_login TANDEM_QA_DESKTOP=refresh TANDEM_QA_POINTER_BURST=1 TANDEM_QA_REFRESH_REPEATS=60
```

- 手记用例新建一段合成文字，跳过首行，只把选区交给清单。检查空行、空白、重复项，确认前无输出，导出后归档同一文件。重新打开原任务撤销清单，核对源笔记未变。
- 提醒用例核对次日的本地时间、提醒正文、文件内容、删除与归档分离。导出前要取消一次，另行确认后才生成 iCalendar 文件。注销重登后再次检查原文件身份，归档后单独撤销提醒。
- 工作区测试需包含 Firefox ESR 或 foot。浏览器仅访问来宾回环地址。测试检查全屏与还原、通过快捷键返回同一窗口和关闭后回到原桌面。需要复核用户管理器完全退出时的行为，可在包含再次登录的用例中另加 `TANDEM_QA_WAIT_LOGOUT=1`。
- 刷新用例只用于 GPU 版。每组重复 3 至 120 次，默认 12 次。每次通过输入管道让 foot 更新色块，再核实每个标记，统计延迟中位数与 P95。混合输入组在按键前分别排入 0、32、64 个位置，检测按键后的画面，不判断指针落点。测量不包含 Windows Tk、显示器，也无法换算成帧率。性能对照时请避免并行构建或其他大量读写。

### 按次联网

普通 `open` 冷启动或恢复时不创建网卡。需要联网时，先保存文件并正常关闭**同一个构建、同一种图形模式**的虚拟机。然后显式使用 `open-online`，一次启动有效。命令要求完整构建号，不接受默认镜像。

~~~powershell
$version = 'debian13-20261228-090418-gFNOXH'
.\login.ps1 gpu build $version open-online
.\login.ps1 gpu build $version info
.\login.ps1 gpu build $version view
.\login.ps1 gpu build $version stop
.\login.ps1 gpu build $version open
~~~

- `info` 中 `network` 为 `user-ipv4` 时使用 QEMU 用户态 IPv4 网络，允许应用访问局域网和互联网，不配置端口转发。连接能力取决于 WSL 的路由、DNS 和网络策略。系统服务、浏览器和卡片可能在后台发出请求。只放入演示所需数据。
- `none` 表示启动时无网卡。`unknown` 表示未能核实启动参数。`isolated` 用于其他版本的受限网络实验。该字段不表示某个网站是否可达。
- 关闭查看器或暂停虚拟机后，原有启动模式仍然有效。要断开网络请用 `stop` 关机。联网运行时用 `view` 重连。普通 `open` 不会把已经联网的会话切回离线，也不会自动附着到联网窗口。下次关机后用 `open` 恢复原写入层时回到无网卡模式。
- 此功能模拟有线网卡。宿主无线网络由宿主管理，虚拟机不会取得实体 Wi-Fi 设备。

在 WSL 的工程目录中，`python3 -IB tests/test-login-network.py` 可离线检查命令分派和拒绝条件。下方的真实启动复验在单独的 Linux 网络命名空间中执行，只有回环设备和一次性网页。不会向外部网络发送测试请求。

~~~bash
sudo bash tests/lab-network.sh /mnt/h/tandem-linux/vm-login/debian13-20261228-090418-gFNOXH/tandem.qcow2 \
  24428fc6b2b763960ab25ae714301a78237f02a1eb99d8ff9766a3f72b3c8a8e
~~~

### 在来宾核对真实天气和新闻

可选的 `--live` 验收会访问两个公开 HTTPS 服务。使用与上节相同的独立网络空间、一次性写入层和关机后离线复验。当前目录是 `tandem-distro`，相邻的 `tandem-os` 需要与来宾桌面源码一致。使用已安装 Qt 6 开发包、curl、bubblewrap、CA 证书与 Python 3 的开发镜像。

~~~bash
sudo python3 -IB tests/lab-public-cards.py --live \
  /mnt/h/tandem-linux/vm-login/debian13-20261228-050930-VL6zXC/tandem.qcow2 \
  8aa3842e3c01918d3f23472239417e1fbb009bf4d4a5f012c733ff9d4a5dc69f
~~~

两条私有通道分别只接一次到 `api.open-meteo.com:443` 和 `www.debian.org:443` 的连接，主机只解析固定域名的公网 IPv4 地址。通道限制目的主机和端口，不解密流量或检查 TLS 内的路径。来宾中的 [天气](https://open-meteo.com/en/docs)和 [新闻](https://www.debian.org/News/)测试程序分别请求固定的上海天气与 Debian RSS，使用来宾证书链，不跟随文章链接。不会传入 Windows 代理配置、个人位置或登录凭据。若网络只允许企业代理，请保留默认的隔离测试。

脚本在登录前以普通用户和临时 HOME 编译并运行 Qt 测试，使用镜像内的天气 QML 和同版的后端头文件。它检查组件获取和解析，桌面交互另用下一节的回环文章。默认的 `lab-network.sh` 不需要也不会建立这些连接。

### 浏览器与新闻卡片

需要完整的登录镜像。在上面的 `sudo env` 命令中再传入 `TANDEM_BROWSER=1 TANDEM_WIFI_AGENT=1 TANDEM_TRAVEL_DEMO=1` 可制作下方验收所用的组合。附加组件须包含第三方示例清单提供方。浏览器选项单独安装 Debian 的 `firefox-esr` 和 `firefox-esr-l10n-zh-cn`，镜像在 `browser.sha256` 中记录程序和策略摘要。Firefox 的[企业策略](https://mozilla.github.io/policy-templates/)在来宾内关闭遥测及自动开出的欢迎和更新页，避免离线首启时额外打开加载失败的页面。策略文件若已存在，打包会停止。

按 **Ctrl+K** 输入 `Firefox`，按回车进入单独的工作区。浏览器资料在客体账户的 `~/.local/share/tandem/firefox-esr`。从「控制中心 → 更多 → 小组件」添加「新闻订阅」，点击新闻卡片，订阅公开 HTTPS 源，点标题在浏览器查看。天气页也能点开数据来源。关闭最后一页后会回到原窗口。此入口不会授权助手使用浏览器。

在本版本中可用 **Ctrl+Alt+Page Up** 与 **Ctrl+Alt+Page Down** 来回切换桌面、浏览器和终端，保留应用进程。桌面的内部工作区仍用 **Ctrl+Alt+左/右** 切换。按 **Ctrl+Alt+Shift+L** 可直接锁定浏览器或终端所在的会话。解锁后仍需自行切换到想看的应用。

以下测试均使用 `-nic none` 和独立写入层。前两项从搜索或新闻卡片启动浏览器，检查进程、Sway 焦点、网页渲染和关闭后的原桌面。加上 `TANDEM_QA_WORKSPACES=1` 还会验证外部应用中的锁屏、解锁与工作区切换。终端用例核对来回切换时进程是否保留。新构建请替换路径和摘要。

~~~bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261228-090418-gFNOXH/tandem.qcow2
digest=24428fc6b2b763960ab25ae714301a78237f02a1eb99d8ff9766a3f72b3c8a8e
sudo env TANDEM_QA_DESKTOP=browser bash tests/lab-lock.sh "$disk" "$digest" gpu
sudo env TANDEM_QA_DESKTOP=browser TANDEM_QA_BROWSER_MEDIA=1 \
    bash tests/lab-lock.sh "$disk" "$digest" gpu
sudo env TANDEM_QA_DESKTOP=browser TANDEM_QA_BROWSER_RSS=1 TANDEM_QA_WORKSPACES=1 \
    bash tests/lab-lock.sh "$disk" "$digest" gpu
sudo env TANDEM_QA_DESKTOP=terminal TANDEM_QA_WORKSPACES=1 \
    bash tests/lab-lock.sh "$disk" "$digest" gpu
sudo env TANDEM_QA_DESKTOP=wireless TANDEM_QA_WIFI_PERSONAL=1 TANDEM_QA_WIFI_LONG_LOCK=1 \
    bash tests/lab-lock.sh "$disk" "$digest"
~~~

最后一项在隔离的虚拟无线网络中打断系统密码框，保持同一把锁 110 秒，解锁后检查原全屏桌面、焦点、无密码框和无线断开状态。普通测试省略 `TANDEM_QA_WIFI_LONG_LOCK`。

### 用桌面卡片控制 Firefox

在「控制中心 → 更多 → 小组件」开启「正在播放」。让 Firefox 播放媒体，按 **Ctrl+Alt+Page Up** 切回桌面，卡片应显示播放器提供的标题。点「暂停」和「播放」控制同一播放器。播放器没有提供的动作会呈灰色。

上面的 `TANDEM_QA_BROWSER_MEDIA=1` 用例通过真实 Firefox ESR 和 MPRIS 会话总线验证。它只在一次性无网卡来宾中播放内嵌的低电平测试信号，要求默认输出为 PipeWire 的 `auto_null`，不接宿主扬声器或麦克风。每次点击后按 Firefox PID 重新核对播放器、标题和播放状态。不同网站能否显示曲名取决于播放器和页面。

### 交付记录和无线网络

使用带 `TANDEM_TRAVEL_DEMO=1` 的登录镜像。按[出行备忘与副本核对](#出行备忘与副本核对)创建副本后，在 **Ctrl+Shift+J → 交付记录** 中点「核对状态」。该页仅核对指定目标的当前状态。关闭面板会清除核对结果。预览或取消不会新增记录。

无线测试只适用于本脚本全新创建的无网卡临时客体。测试前核对 QEMU 参数、写入层和系统网卡，随后在客体内用 `mac80211_hwsim` 模拟两块无线网卡。一块由 NetworkManager 管理，另一块用 wpa_supplicant 提供开放热点 `MAPLE`，systemd-networkd 在本机分配测试地址。全程无转发、无默认路由，不会连接宿主无线网络。普通登录版默认没有网卡，无法在其中直接搜索到这个测试热点。

~~~bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261228-030040-ZEBmvR/tandem.qcow2
digest=84faaed8937806f177a363e27db658b112704ae2fe76d1c343ab19fb475bd4fa
for mode in '' gpu; do
    sudo env TANDEM_QA_REVIEW=1 TANDEM_QA_DELIVERIES=1 TANDEM_QA_PROVIDER_ISOLATION=1 \
        bash tests/lab-lock.sh "$disk" "$digest" ${mode:+"$mode"}
    sudo env TANDEM_QA_DESKTOP=wireless bash tests/lab-lock.sh "$disk" "$digest" ${mode:+"$mode"}
done
~~~

### 加密热点与本机助手开关

登录版构建命令可加 `TANDEM_WIFI_AGENT=1`。此选项要求 `TANDEM_VM_LOGIN=sddm` 和 `TANDEM_DESKTOP_SERVICES=1`，用 Debian 的 `network-manager-applet` 显示系统密码框。构建时指定 `mate-polkit` 满足依赖，会话不自动启动它，也不修改授权策略。默认虚拟机仍无网卡。

从控制中心进入「无线网络」，扫描并选择加密热点。先确认系统窗口中的网络名称，再点密码框输入并按回车，或按 Esc 放弃。桌面接收连接状态，口令交给系统处理。这是本次用户的临时连接。断开后不会自动重连。

在「设置 → 账户与登录 → 管理」中可以关闭或重新开启「本机助手与新图片任务」。关闭时 **Ctrl+Shift+J** 仍可查看和撤销已有结果。重新开启后请重新选图。旧的文件索引授权和外部窗口访问各自管理。

下方使用包含测试组件的独立基盘，重建后替换路径和摘要。无线实验只用本次生成的热点数据。输入前核验模拟网卡、连接、系统对话框的进程和焦点。省略最后的 `gpu` 参数可改用软件渲染。

~~~bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261228-034850-HhK8Uf/tandem.qcow2
digest=b59cbfa6d8fa9a8d807cb9991b018bddb5d9fe0b1ecb52bec4dbd4d501650dc2
sudo env TANDEM_QA_DESKTOP=wireless TANDEM_QA_WIFI_PERSONAL=1 \
    bash tests/lab-lock.sh "$disk" "$digest" gpu
sudo env TANDEM_QA_DESKTOP=planning bash tests/lab-lock.sh "$disk" "$digest" gpu
~~~

### 蓝牙数字比对

登录虚拟机的控制中心及设备设置可以发起数字比对。选中未配对设备，核对设备名称、地址尾号和两端六位数字。确认相同后点击「数字相同，配对」。默认选择「取消」，按 Tab 切换选择，空格执行，Esc 放弃。回车不会同意配对，锁屏或等待 25 秒会取消待核对的请求。当前只处理本次本机主动配对的数字比对，未提供输入 PIN 或永久信任的选项。

[BlueZ 配对代理](https://bluez.readthedocs.io/en/latest/agent-api/)只为本次操作注册，桌面不申请默认代理。其他应用的操作仍由系统管理。测试基盘额外包含 `bluez-test-tools`，普通镜像不含模拟器。下方测试在仅有回环接口且没有既有蓝牙设备的临时客体中，使用 `btvirt -l2 -B` 建立两个虚拟 BR/EDR 控制器。发起端从桌面点击「配对」。对端的测试代理只处理预期控制器的请求。客体在内存中以两种缩放读取弹窗数字，两次均与对端相同才允许按确认按钮。数字不会写到日志或截图。

~~~bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261228-043617-Ft0vo1/tandem.qcow2
digest=0a019fd5fe56a99f1d890c05f4a625da260d391cacbcbe139e8a5309197efcc6
sudo env TANDEM_QA_DESKTOP=bluetooth TANDEM_QA_BT_CONFIRM=1 \
    bash tests/lab-lock.sh "$disk" "$digest" gpu
sudo env TANDEM_QA_DESKTOP=bluetooth TANDEM_QA_BT_CONFIRM=1 TANDEM_QA_BT_LOCK=1 \
    bash tests/lab-lock.sh "$disk" "$digest" gpu
~~~

第二条命令改为在确认前发起系统锁屏。对端不会同意配对。测试会在移除虚拟控制器之前核对两端断开、没有配对记录和永久信任，再解锁回到同一桌面。重建后需替换基盘和独立校验的摘要。

### 蓝牙设备的单独断开

在控制中心点蓝牙详情和「扫描」，找到已连接的设备后点「断开」。此操作会中断这个设备的所有蓝牙服务，保留配对记录和适配器电源。设备变化时需要重新扫描。

蓝牙实验使用专门的 SDDM 测试构建目录。构建时添加 `TANDEM_TEST_BLUEZ=1` 安装 `bluez-test-tools`，常规镜像无需安装。测试在无网卡且没有既有控制器的临时客体内运行。它用 btvirt 建立两个双模虚拟控制器，用一个未配对的模拟低功耗设备测试扫描与连接。默认验证 BlueZ 服务，额外设置 `TANDEM_QA_BT_PANEL=1` 才会操作图形面板。仅测试机临时控制器使用别名 MAPLE。

~~~bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261228-035702-uDuTfh/tandem.qcow2
digest=79a087c15f20c497422179748370dabbebba32e75184b48a9577e8f179f14bec
sudo env TANDEM_QA_DESKTOP=bluetooth TANDEM_QA_BT_PANEL=1 \
    bash tests/lab-lock.sh "$disk" "$digest" gpu
~~~

### 账户与登录

登录后从 Dock 打开「设置」，点「账户与登录」右侧的「管理」。这里可以修改当前本机用户的密码，或把自动锁屏设为 1、5、15 分钟。当前时限和下次登录时限会分别显示。**Ctrl+Q** 或品牌菜单中的「注销…」都要明确确认。按 **Esc** 可以返回，回车不会直接注销。

改密时由独立的 [foot 终端](https://manpages.debian.org/trixie/foot/foot.ini.5.en.html) 运行 [Debian passwd](https://manpages.debian.org/trixie/passwd/passwd.1.en.html)。按照中文提示输入当前密码和两次新密码，每次按回车，输入时不显示字符。提交前可按 Esc 取消。改完后，当前写入层的登录和锁屏都要使用新密码。**F1 只能查看基盘初始密码**，改密不会改写构建记录或其他会话。

下面的验收创建独立的无网卡登录客体，全程只用临时生成的测试输入。先检查快捷键不会误注销，取消改密后仍能解锁，再完成改密及锁屏解锁，通过品牌菜单注销并重新登录。最后等待一分钟自动锁屏，期间加一次输入验证计时重新开始。不会读取基盘的初始密码文件。

```bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261228-023532-FIE0zJ/tandem.qcow2
digest=910b3bc259389ddc1c7c31aa524d8eb2281ddfd4838cc9c6e98ea33239de7b13
sudo env TANDEM_QA_DESKTOP=account bash tests/lab-lock.sh "$disk" "$digest"
sudo env TANDEM_QA_DESKTOP=account bash tests/lab-lock.sh "$disk" "$digest" gpu
```

### 手选照片，无需开启目录索引

在「文件」里进入个人目录下的普通文件夹，按住 Ctrl 选择几张图片。按 **Ctrl+Shift+K**，输入「把选中的图片整理成核对清单」。确认张数和目录，只允许读取本次选图。查看缩略图后预览，给清单命名，单独确认保存。可以按 **Ctrl+Shift+J** 查看回执，重登后未修改的结果仍能撤销。

在当前版本也可直接点「手记和清单」填入选图指令，核对后保存所需结果。没有选图时，这个按钮使用需要索引的差旅截图例句。

在未配置索引的新会话里，测试选中三张样图中的首尾两张。第一次预览后取消，第二次确认保存。核对持久化内容和后台索引服务状态，注销、登录、打开回执、撤销，再核对三张原图的摘要。

```bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261228-022850-AA0xQ7/tandem.qcow2
digest=f2f5167f2ef4558a2d8871d98a6714de76b97c993e9c85af88456f0b163672fd
sudo env TANDEM_QA_DESKTOP=manual bash tests/lab-lock.sh "$disk" "$digest"
sudo env TANDEM_QA_DESKTOP=manual bash tests/lab-lock.sh "$disk" "$digest" gpu
```

### 出行备忘与副本核对

在上面的构建命令中加入 `TANDEM_TRAVEL_DEMO=1`，使用包含 `reviewable_inbox.py` 的新附加组件。它将示例提供方和声明安装在客体的 `/usr/lib/tandem/checklists/net.example.Travel/`，在镜像目录生成 `travel.sha256`。默认构建仅提供 SDK，未向桌面注册此应用。此选项只在构建基盘时生效，单独更换桌面包不会安装示例。

1. 登录后，打开「文件」中的「图片」，点左下角「设置搜索索引」，确认目录为 `/home/tandem/Pictures`，开启「图片文字」并建立索引。
2. 按 **Ctrl+Shift+K** 输入「把差旅报销截图交给出行备忘」。核对应用编号 `net.example.Travel` 后选择方案，确认仅在图片目录查找。检查交通和住宿两张图片，确认保存原清单。
3. 点「核对应用」。确认标题、两条未完成项和应用编号。只有点「确认创建副本」后才交给应用。另点「核对副本」才会读取该副本。此页面只做本机对照，不会把修改同步到另一边。

4. 重新打开原清单，按 **Ctrl+Shift+K** 输入「这份清单交给了哪些应用？」。可以查看已保存的交付记录。应用里的内容可能已变化，请点「核对副本」再判断。

独立复验使用带图形登录、后台索引、图片文字和 JPEG 支持的测试环境。在 WSL 中从本仓库运行以下命令。测试会在临时客体中调用示例应用自己的编辑接口，保持项目总数不变，只改第一项，再从桌面读回。测试后删除临时写入层。

```bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261228-001710-eL7EGW/tandem.qcow2
digest=18262d4b76c3d8208e40b10bb3e82a51b626bd272910ba67f51c22f7c7ba912d
sudo env TANDEM_QA_REVIEW=1 bash tests/lab-lock.sh "$disk" "$digest"
sudo env TANDEM_QA_REVIEW=1 bash tests/lab-lock.sh "$disk" "$digest" gpu
```

### 隔离第三方清单应用

在配套的新版应用包中，第三方清单提供方通过 Bubblewrap 启动。应用发现使用临时空目录。创建和归档会话仅把自己的数据目录挂载为可写，副本核对会话只读挂载它。隔离进程使用独立网络环境和一个专用的管理器套接字。缺少运行条件时不启动该第三方应用。内置待办和 Markdown 清单不依赖这个沙盒。

仍需管理员审核提供方代码。程序在桌面等待用户确认之前就有权管理自己的目录。宿主收到本次确认后才发出写入动作。示例应用模拟用户编辑的命令行入口单独运行。

以下复验在创建副本的确认页检查正在运行的提供方具有独立的网络、挂载和进程命名空间，只读运行文件及本应用的数据挂载。其余步骤与[另存跟进清单](#另存跟进清单)相同。

```bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261228-015828-Yvx806/tandem.qcow2
digest=6b62c5aaaecba2e42dae1f3cf680598fb39155b591f1de7d2c1534564fe69be3
sudo env TANDEM_QA_REVIEW=1 TANDEM_QA_SAVE_COPY=1 TANDEM_QA_PROVIDER_ISOLATION=1 bash tests/lab-lock.sh "$disk" "$digest"
sudo env TANDEM_QA_REVIEW=1 TANDEM_QA_SAVE_COPY=1 TANDEM_QA_PROVIDER_ISOLATION=1 bash tests/lab-lock.sh "$disk" "$digest" gpu
```

### 另存跟进清单

在支持跟进清单的构建中，原清单已完成而副本仍保留的条目也会显示在仅副本一侧。勾选确实需要跟进的项目，点「另存跟进清单」，核对本次读取的文字，再点「确认另存」。新回执支持打开、撤销或另设提醒。没有勾选就不会进入另存预览。若应用修改过副本，先取消勾选并点「再次核对副本」可查看最新内容。

以下复验在临时客体里使用示例应用的编辑功能，把第一项改为「补交住宿明细」，只把这一行另存为新清单，再从独立回执撤销。每一步都重新核对原清单和应用副本。

```bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261228-014931-iCRXuN/tandem.qcow2
digest=25ddc9c6c6cc194f6d269c51a6516afad6b0366e0589c9c1f51b9fe44d823a67
sudo env TANDEM_QA_REVIEW=1 TANDEM_QA_SAVE_COPY=1 bash tests/lab-lock.sh "$disk" "$digest"
sudo env TANDEM_QA_REVIEW=1 TANDEM_QA_SAVE_COPY=1 bash tests/lab-lock.sh "$disk" "$digest" gpu
```

### 声音、通知与日历

登录桌面后点击控制中心，在音量数值旁点右箭头。选择输出设备旁的「使用」，新音频流将使用选定设备。在设置的「设备与输出」中也可查看列表。测试镜像默认只有一个虚拟输出，实际设备名取决于启动方式。锁屏或应用结束时，旧通知的操作按钮会失效。

点顶栏时间打开日历。选定日期后可直接添加普通事项，也可以点「设置时间」，键入四位时分数字再添加。日历按客体本地时钟提醒。勿扰期间可在通知中心查看，锁屏期间顺延至解锁。依赖当前桌面，无需登录外部账号。

以下三组测试各自登录全新的写入层。通知测试从相邻的 `tandem-os/apps/desktop/tests/notify-action.py` 复制临时客户端到客体运行目录。音频测试使用 QEMU HDA、临时 WAV 后端和客体中的第二个 PipeWire 输出，播放静音数据并检查流的目标，不接宿主音响或麦克风。日历测试使用客体时钟，不更改时间。

```bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261228-002214-96Btib/tandem.qcow2
digest=8bf9a1ee7533e3ad84f61541e9c0c2f5d5f5a2bdd6859e12c1bd269144c886b3
for feature in notices audio calendar; do
    sudo env TANDEM_QA_DESKTOP="$feature" bash tests/lab-lock.sh "$disk" "$digest"
    sudo env TANDEM_QA_DESKTOP="$feature" bash tests/lab-lock.sh "$disk" "$digest" gpu
done
```

### 用助手设置和撤销提醒

按 **Ctrl+Shift+K** 输入「明天早上九点提醒我交报销单」或「10分钟后提醒我喝水」。助手先显示本地日期、时间与正文。核对后点击确认才写入本机日历，取消不写入。查看、撤销与新建分别操作。助手只能撤销仍与原始记录一致的提醒，手动勾选再取消也不会恢复撤销权限。到期通知依赖该用户的桌面会话，离线镜像不做网络校时。

复测依赖与登录测试相同。需启用带 OCR、日历管理器和桌面服务的版本。每条命令登录一个全新的写入层，验证取消、单独的日历 ACI 会话、核对显示时间、确认写入、从日历查看、注销、重新登录和确认撤销。依次运行，避免并发启动占满测试机内存。

```bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261228-004635-HpwihA/tandem.qcow2
digest=829a5b84a79b214fdb0849b02e7bfc5afadac5df591815399d5960a2d20b3eb1
sudo env TANDEM_QA_DESKTOP=reminder bash tests/lab-lock.sh "$disk" "$digest"
sudo env TANDEM_QA_DESKTOP=reminder bash tests/lab-lock.sh "$disk" "$digest" gpu
```

### 从提醒继续原任务

任务中心保存手记、清单或两者后，可点「稍后提醒」，编辑日期与时间，保留「提醒我继续这项任务」。也可以从助手指定上次的结果。先核对标题，再确认保存提醒。通知会显示标题。点到期通知或在日历点「继续」可查看原来的回执，需再点一次才打开内容。原任务撤销后不会打开其他同名结果。

以下测试需要支持任务中心与 OCR 的登录版，使用真实客体时钟和临时写入层。两次检索都要取得前台读取许可，保存两个同名清单，在第一个清单的提醒到期后点击横幅，检查打开的窗口编号及两份清单。每轮需等待提醒实际到期。

```bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261228-010116-KkrEFL/tandem.qcow2
digest=07456c41ee6985164f6dfd676b3bfc6655e877aa0add0fab8f9dc0a1fb69081f
sudo env TANDEM_QA_DESKTOP=followup bash tests/lab-lock.sh "$disk" "$digest"
sudo env TANDEM_QA_DESKTOP=followup bash tests/lab-lock.sh "$disk" "$digest" gpu
```

### 从初始桌面分屏、调节音量和打开终端

- 首次登录后直接按 **Ctrl+Shift+K**，输入「打开文件和手记，左右分屏」。核对要打开或恢复的窗口，点「打开并继续」。随后仍需点「允许本次」，核对预览并确认分屏。撤销后保留两个窗口。准备窗口的固定方案会跳过模型分类，常规窗口语句仍经过本机模型。
- 有可用的 PipeWire 输出时，在助手中输入「把音量调到 30%」「把音量调到百分之三十」或「音量设为一半」，确认设备和目标值。在带有中文百分比支持的镜像上，可在下方的音量测试中追加 `TANDEM_QA_CN_VOLUME=1`，分别验证取消和确认。恢复按钮显示原来的百分比，只在当前面板有效。正常登录优先使用可用的 WSLg 播放服务。复验脚本为测试客体加上独立虚拟声卡和 WAV 后端，所有音量变化只发生在测试客体内。
- 按 **Alt+L** 选择「终端」，或按 **Ctrl+K** 查找 `foot`。运行的是登录用户的 shell。空闲时按 **Ctrl+D** 可退出并回到桌面。

在独立登录版复验时，使用下列操作。重新构建前请重新运行 `stage-agent.sh`，让 `tandem-tasks` 包含 `--audio` 支持。分屏还需要本机助手、MCP、图形登录及软件包的完整依赖。

~~~bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261228-032122-8NUkKe/tandem.qcow2
digest=a9ca409bd12d0e05cae0c5ee385d7688d5c3f95089b65c6e461c0bfbdff9abde
for mode in '' gpu; do
    sudo env TANDEM_QA_DESKTOP=layout TANDEM_QA_OPEN_PAIR=1 TANDEM_QA_LAYOUT_TIMES=1 \
        bash tests/lab-lock.sh "$disk" "$digest" ${mode:+"$mode"}
    sudo env TANDEM_QA_DESKTOP=audio TANDEM_QA_VOLUME=1 bash tests/lab-lock.sh "$disk" "$digest" ${mode:+"$mode"}
    sudo env TANDEM_QA_DESKTOP=terminal bash tests/lab-lock.sh "$disk" "$digest" ${mode:+"$mode"}
done
~~~

### 一句话分屏和固定临时相册

登录后打开「手记」，再打开「文件」，让两个窗口都留在当前桌面。在文件中手动选中一至四张普通本机照片。按 **Ctrl+Shift+K**，输入「把文件和手记左右分屏，用选中的照片做一个临时相册」。核对助手意图后点「允许本次」，再核对分屏方向和照片缩略图，确认后点「分屏并固定」。点击临时相册可换图，在撤销入口有效期间点「撤销」可同时收起临时相册并恢复原有两窗布局。

测试使用两张临时生成的色块图。先用 FileManager1 显示目录，再手动全选。测试不需要开启索引。需要随镜像安装本机 Qwen3、Python MCP SDK 和对应的 ACI 组件。

```bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261228-014931-iCRXuN/tandem.qcow2
digest=25ddc9c6c6cc194f6d269c51a6516afad6b0366e0589c9c1f51b9fe44d823a67
sudo env TANDEM_QA_DESKTOP=layout bash tests/lab-lock.sh "$disk" "$digest"
sudo env TANDEM_QA_DESKTOP=layout bash tests/lab-lock.sh "$disk" "$digest" gpu
```

在 `env` 后追加 `TANDEM_QA_LAYOUT_TIMES=1`，可额外记录从提交到首次授权期间的桌面进程 CPU 时间、来宾进程启动间隔和 VirGL 更新次数。每轮冷启动都使用新的临时写入层。测量以画面上可点击的按钮为准，包括进程核对、按钮防误触延迟和采样时间。

需要分解推理耗时，可以在同一套一次性登录环境单独跑下面的探针。脚本只在临时目录给打包的分类器副本插入计时点，保持真实模型、校验、沙箱和指令不变。它不会发出桌面连接或布局请求。后续轮次的文件缓存已热，不能直接同首次冷启动比较。最后的开关单测 SDK 导入耗时。

```bash
sudo env TANDEM_QA_DESKTOP=intent TANDEM_QA_INTENT_THREADS=3,4,3,4 TANDEM_QA_INTENT_IMPORT=1 \
  bash tests/lab-lock.sh "$disk" "$digest"
```

### 在文件中显示

专用会话的文件管理器支持在前台定位同一目录里的 1 至 16 个项目。打开 Markdown 清单的创建或归档回执，点「在文件中显示」。外部应用可以在登录用户的会话总线上调用 `org.freedesktop.FileManager1` 的 `ShowItems` 或 `ShowFolders`。只接受家目录所在本地文件系统内的可见普通文件和目录。多项请求中有重复、超限、跨目录或无效项目时，整次请求都会被拒绝。短暂描边不会产生选区。通过 `ShowItemProperties` 可打开单个文件或文件夹的只读属性，按 Esc 关闭。当前手选文件、打开任务中心、显示欢迎页或锁屏时不会排队切换。

在 `TANDEM_QA_DESKTOP=files` 用例中指定 `TANDEM_QA_TRASH=1`，可在隔离来宾内用一次性文件复验右键、删除确认、回收记录权限、Dock、还原和侧栏后退。

在[新登录版测试](#验证登录和任务)中加入 `TANDEM_QA_FILE_DETAILS=1` 会额外核对 16 项和 17 项的边界、描边、Delete 无影响、只读属性、锁屏拒绝与授权不变。以下为早期单项定位测试，在与 GPU 登录验收相同的 Pillow 和 OCR 环境中复验。两轮各自使用临时写入层，在新客体的家目录创建中文带空格路径及测试用的普通文件与链接。每轮都在真正的 SDDM 登录会话中通过独立的 gdbus 进程发起请求。

```bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261228-013747-3NCm8e/tandem.qcow2
digest=d02a47d99781df0f25efc95d0c4e7ea439c0b277d9940a0ffe8c7bcb7655d21b
sudo env TANDEM_QA_DESKTOP=files bash tests/lab-lock.sh "$disk" "$digest"
sudo env TANDEM_QA_DESKTOP=files bash tests/lab-lock.sh "$disk" "$digest" gpu
```

### 暂停与恢复

带 `vm-pause.sha256` 的 SDDM 镜像支持在本地查看器内暂停。先登录，在桌面菜单或欢迎页（Ctrl+Alt+W）选择「暂停虚拟机」。确认后，桌面先等锁屏程序就绪，再由 logind 发起系统睡眠事务。客体在本次锁屏、设备和会话核验通过后才请求宿主暂停虚拟 CPU。SDDM 登录页不提供暂停。没有查看器时无法从客体发起暂停。

按 **F2** 或点「恢复」，等锁屏显示后输入密码。关闭查看器会保留暂停状态。以下命令按需单独执行，去掉 `gpu` 则操作软件渲染版。

```powershell
$version = 'debian13-20261228-012215-bBPHmj'
.\login.ps1 gpu build $version open
.\login.ps1 gpu build $version info
.\login.ps1 gpu build $version view
.\login.ps1 gpu build $version wake
.\login.ps1 gpu build $version stop
```

`info` 可查看 `paused` 或 `running`。暂停时客体不运行，`check` 和 `logs` 需等恢复后再用。若普通恢复操作失败，先用 `info` 检查会话，避免手动删除 `pause.json`。只有同一宿主启动周期、同一 QEMU 进程和同一写入层对应的回执才能恢复。直接从外部监控器暂停的实例不在管理范围内。`stop` 会先恢复已确认的暂停，再请求正常关机。

虚拟机暂停保留内存、进程和桌面状态。它不保存断电快照，不会释放全部资源，也不会让客体进入硬件睡眠。关机前先保存工作。开发镜像中的管理端口和初始密码文件只适用于本地测试。

使用与 GPU 登录验收相同的 Pillow 和 OCR 环境，每条命令独立创建并清理临时写入层。

```bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261228-012215-bBPHmj/tandem.qcow2
digest=e026b08e4d022aefe613b0cc1b27db5fc6ee3c50653049b36dc0e105c6e1ceff
sudo env TANDEM_QA_DESKTOP=pause bash tests/lab-lock.sh "$disk" "$digest"
sudo env TANDEM_QA_DESKTOP=pause bash tests/lab-lock.sh "$disk" "$digest" gpu
sudo env TANDEM_QA_DESKTOP=pause TANDEM_QA_PAUSE_MODE=reattach bash tests/lab-lock.sh "$disk" "$digest" gpu
sudo env TANDEM_QA_DESKTOP=pause TANDEM_QA_PAUSE_MODE=command bash tests/lab-lock.sh "$disk" "$digest"
sudo env TANDEM_QA_DESKTOP=pause TANDEM_QA_PAUSE_MODE=detached bash tests/lab-lock.sh "$disk" "$digest"
```

### 测量客体局部刷新

在 WSL 中使用与 GPU 登录测试相同的 Pillow 环境。下面两轮在独立写入层的 Sway 工作区运行全屏 Foot 测试终端，不向已有窗口发送按键。终端接收一个按键就改变色块，WSL 查看器验证三个位置都符合预期后再发下一个键。每组 12 次，记录每次的包数、含包头字节数和从发键到还原预期画面的毫秒数。见[验收记录](ACCEPTANCE.md#2026-12-28-局部刷新对照)。

```bash
sudo env TANDEM_QA_DESKTOP=refresh bash tests/lab-lock.sh \
    /mnt/h/tandem-linux/vm-login/debian13-20261228-004123-Ng2Om4/tandem.qcow2 \
    dce97ba4eb641abe5cd5cfe5bee96024a251fd8b614eada9d06e8a18b4d8d369 gpu
sudo env TANDEM_QA_DESKTOP=refresh bash tests/lab-lock.sh \
    /mnt/h/tandem-linux/vm-login/debian13-20261228-004635-HpwihA/tandem.qcow2 \
    829a5b84a79b214fdb0849b02e7bfc5afadac5df591815399d5960a2d20b3eb1 gpu
```

### 移动设备

启用桌面服务的镜像包括 UDisks2、dosfstools 和 exfatprogs。使用带这些组件的新基盘。只升级桌面安装包不会替旧基盘加装系统软件。打开「文件」，插入可识别的移动存储后，侧栏会显示「移动设备」。窄窗口点底部「设备」。确认挂载后进入卷内，卸载成功后返回个人文件。若文件正在使用，先关闭占用它的应用，再点「卸载」。虚拟机不会自动接入 Windows 实体磁盘。

复测使用 Ubuntu WSL 的 `dosfstools` 和 `mtools`。GPU 模式另需带 JPEG 支持的 Python Pillow。以下两轮会从新写入层启动，完成开机登录、U 盘操作、锁屏和再次登录。把镜像路径和摘要替换为要复测的版本。

```bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261227-232001-hvGilc/tandem.qcow2
digest=9081c29c28bde873e5c05fddcdc46337467ac0f1aa403ffcfa66712df74c5b62
sudo env TANDEM_QA_USB=1 bash tests/lab-lock.sh "$disk" "$digest"
sudo env TANDEM_QA_USB=1 bash tests/lab-lock.sh "$disk" "$digest" gpu
```

`tests/usb-fixture.py` 在普通用户拥有的私有临时目录新建两个 32 MiB 文件。每个文件都是独立的 FAT16 文件系统。测试通过 QEMU 的 USB 存储设备接入，不需要宿主挂载或块设备直通。`tests/guest-usb.py` 在确认框打开时更换设备，并分别检查侧栏刷新、旧确认失效、挂载后写入、占用时卸载失败、释放后重试及原始文件内容。

要同时检查多分区，WSL 还需安装 `exfatprogs`。沿用上面的镜像和摘要运行以下命令。

```bash
sudo env TANDEM_QA_USB=multi bash tests/lab-lock.sh "$disk" "$digest"
sudo env TANDEM_QA_USB=multi bash tests/lab-lock.sh "$disk" "$digest" gpu
```

这一模式先跑单卷测试，再接入一个 97 MiB 的 MBR 测试盘。第一分区为 FAT16，第二分区为 exFAT。在文件窗口用 Ctrl+C 和 Ctrl+V 跨卷复制，核对文件内容。单独卸载第一分区，在第二分区新建文件夹。全部卸载后重新插入，只挂载第二分区，核对文件和文件夹。最后断开设备，在 WSL 中分别只读检查两个文件系统。

### 网络共享

在「文件」侧栏选「连接服务器」，或按 **Ctrl+L**。输入 `sftp://用户@主机/目录` 或 `smb://主机/共享名`。有可用的系统凭据时，点「连接」或回车。对允许匿名访问的 SMB 共享，在不含用户名的地址下点「以访客身份连接」。不要把密码写进地址栏。登录虚拟机默认没有网卡，实际外部共享需另外具备网络连接。

带桌面服务的镜像包含 GVFS 后端、FUSE 映射和 OpenSSH 客户端。复测在一次性登录虚拟机里运行，只有回环接口，使用测试文件，不依赖外部主机。以下命令要求本机已有登录镜像构建环境。准备阶段需要从 Debian 仓库下载并校验与该环境匹配的软件包。SFTP 和 SMB 各做一轮。把 `disk`、`digest` 设置为要测的镜像和独立核对的摘要。

```bash
disk=/mnt/h/tandem-linux/vm-login/debian13-20261227-235616-eMeerK/tandem.qcow2
digest=5e13fab4682facd105b84954507f0d69083df4b627b8bbb229dc5aca890b4d08
for protocol in sftp smb; do
    staged=$(sudo bash tests/stage-share.sh "$protocol") || exit 1
    archive=$(printf '%s\n' "$staged" | sed -n 's/^TANDEM_QA_SHARE=//p')
    test -n "$archive" || exit 1
    sudo env TANDEM_QA_SHARE="$archive" bash tests/lab-lock.sh "$disk" "$digest" || exit 1
    sudo env TANDEM_QA_SHARE="$archive" bash tests/lab-lock.sh "$disk" "$digest" gpu || exit 1
done
```

仅测试写入层接收临时服务端。服务绑定客体 `127.0.0.1`，使用独立账号表。SFTP 临时身份与已核对的主机公钥仅用于本轮测试。SMB 共享允许访客访问。先用命令行客户端传输文件并核对原文，再从文件管理器连接、预览、双向复制和尝试粘贴同名文件。卸载后用 Ctrl+L 再次连接，最后从桌面会话另行卸载，检查文件窗口是否自动返回个人文件。服务端不会装入日常镜像。

## 集成预览版

在本目录用 PowerShell 7 执行 `.\gpu.ps1 sessions` 查看已知的本地会话。命令不需 root，直接向各自的 QEMU 查询运行状态和 KVM，然后读取对应进程的常驻内存。数字含共享页，不能等同于 Windows 实际可回收的内存。仅有写入层目录不会被报告为正在运行。`no socket` 表示没有可查询的套接字，`unavailable` 表示无法核实状态。此命令不会启动、停止或连接任何查看器。

有卡顿时运行 `.\gpu.ps1 load`。它沿用相同的只读查询，等待一秒再核对进程启动时间与 CPU 计数，避免将退出后复用的 PID 当作原会话。CPU 的 100% 代表一个逻辑核心，多个线程可以超过这个数。末行的换入和换出速度反映当前 WSL 的换页活动。已有交换空间占用不能单独说明正在换页。

`virtio-vga-gl` 表示启动参数里配置了 3D 虚拟显卡。要核对运行中的客体实际使用哪块显卡，请运行 `.\gpu.ps1 preview renderer`，查看 `GL_RENDERER`。Windows 安装了 `nvidia-smi.exe` 时还会显示所有应用合计的 GPU 占用，无法分摊到单个虚拟机。画面回读、JPEG、查看器和本地语言模型仍会用到 CPU。

运行 `.\gpu.ps1 preview open` 打开「GPU · VirGL · 集成预览版」。如果已有关联的窗口，切回它即可。关闭窗口后用 `.\gpu.ps1 preview view` 重连。正常关机用 `.\gpu.ps1 preview stop`。需要继续使用关机前的文件与撤销记录时，依次运行 `.\gpu.ps1 preview resume`、`.\gpu.ps1 preview view`。未启用试装时，关机后 `preview open` 会从当前版本创建新的写入层，旧数据仍留在之前的写入层。

- 在「文件」中手选同一目录的 1 至 32 个普通文件。按 **Ctrl+Shift+K** 输入 `把选中的文件移到文稿`。核对两个实际目录和文件列表，点击确认才会移动。
- 按 **F6** 打开双栏。在另一栏打开已有文件夹后，回到来源一栏选中文件，输入 `把选中的文件移到另一栏`。仅允许家目录内同一文件系统上的移动，不覆盖同名文件。
- 输入 `撤销上次移动`，复核后另行确认。如果最后一笔是批量改名，请先撤销改名。移动和改名都不能在未确认的登录会话中执行。

按下文待办版准备好 `out`、Debian 环境和本机模型目录。在 Ubuntu WSL 中执行以下命令。镜像验收命令必须使用对应成品盘及独立取得的 SHA-256。它在全新的写入层内运行，结束时仅关闭该测试机。

```bash
sudo bash tests/lab-native.sh preview
sudo env TANDEM_EXTRAS="$out" TANDEM_AI_DIR="$HOME/tandem-qwen-test/debian13" bash build-inbox.sh preview
disk=/mnt/h/tandem-linux/vm-preview/debian13-20261227-190259-tBHRBg/tandem.qcow2
digest=92238e055beddff3a1238203a409fbaeabb821113b4f683bffed64c466578273
sudo bash tests/lab.sh move-image "$disk" "$digest"
```

### 后台索引与中文语义检索

版本 `4.1.0~preview21+vm20261227142657` 的预览镜像通过 systemd 用户服务运行 `tandem-indexd`，配有 BGE-small-zh-v1.5 文本模型和 Chinese-CLIP ViT-B/16 图文模型，均在本机 CPU 上运行。已经打开的会话保持原样。要在空闲的「新版体验」会话试用，先确认旧会话已经保存文件并正常关机，再执行 `.\gpu.ps1 demo start` 和 `.\gpu.ps1 demo view`。新写入层不带入原会话的数据。用 `.\gpu.ps1 demo verify-desktop` 核对版本。只升级桌面包不会给旧系统安装这些用户单元或模型。

1. 打开「文件 → 图片」，从侧栏底部进入「搜索与索引」。确认状态显示「本机后台服务」，选择当前目录，开启「图片文字」，点击「建立索引」。在确认前不会建立目录索引。
2. 等三张样图处理完毕。按 **Ctrl+K** 输入「几时开会商量技术开发安排」。首项应为 `会议通知.png`，原因是「图片文字语义」。也可以输入「酒店报帐需要哪些票据」。
3. 对已授权的实拍照片，关闭「图片文字」也能搜「一只猫的脸部特写」。按 **Ctrl+K** 查看缩略图及「图文语义」标记。按 **Ctrl+Shift+J** 输入「找出猫的照片，整理成手记」，核对授权范围和原图。画面、文字含义或近似文件名推断的候选需要手动勾选。按空格切换选中，点击缩略图放大核对。测试用实拍照片未装入镜像。
4. 后台暂时离线时可以继续浏览文件。全局搜索、照片和最近文件小组件会隐藏索引结果，重连后核对原授权并重新查询。直接选取的本地相册不依赖索引。未确认的清除操作失效。若要停止监听并移除缓存，在索引设置选择「清除索引」并再次确认。已创建的手记、清单和原图均保留。

预览版构建默认启用 `TANDEM_VM_INDEX_MODE=service`，仅为客体账户 `tandem` 启用 `tandem-indexd.socket`。套接字权限为 `0600`。同一账户的程序处在同一信任范围内，第三方应用仍须通过桌面的任务授权接入。构建时不传 `TANDEM_BGE_ARCHIVE` 则不带文本模型。需要内置索引时可另设 `TANDEM_VM_INDEX_MODE=embedded` 并省略模型。

在 Ubuntu WSL 中按[构建指引](BUILD-AGENT.md)准备附加程序、模型目录和[锁屏](#锁屏与系统时间)。以下命令使用本机已缓存的模型归档，SHA-256 为 `a77016eba6803dfb64fbfbc8b7da5ef3156638a8464d4729e3d9156afde290c4`。模型归档来源见同级仓库 `tandem-os/workers/semantic/bge_zh.py` 的 `URL`。准备新缓存时只需下载该版本的 tgz 文件，无需执行 npm 安装。脚本核验归档、模型、分词器和词表后，将模型与许可文件装入 `/opt/tandem-ai/semantic/text`。

图文模型另需 [Xenova 的固定 ONNX 版本](https://huggingface.co/Xenova/chinese-clip-vit-base-patch16/blob/f26904860903e70e050b8f48255e5f48401816e9/onnx/model_quantized.onnx) 和相同版本的中文 WordPiece 词表。词表与此处 BGE 的 `vocab.txt` 逐字节一致。请先核对权重的来源和许可。准备工具离线校验文件并提取联合图中的两个投影，不运行模型仓库代码。测试用 Python 环境需要 onnx、numpy 和 onnxruntime，客体只需要编译后的工具及运行库。省略 `TANDEM_CLIP_DIR` 可以构建无图文模型的版本。

```bash
cache=/mnt/h/tandem-linux/models
clip="$cache/chinese-clip-f2690486-int8"
# 首次准备时指定尚不存在的输出目录
python3 -IB model/prepare-clip.py "$cache/chinese-clip-vit-base-patch16-int8.onnx" \
  --vocab "$cache/chinese-clip-vocab.txt" "$clip"
python3 -IB tests/test-clip.py "$cache/chinese-clip-vit-base-patch16-int8.onnx" "$clip"
sudo bash tests/lab-native.sh preview
sudo env TANDEM_VM_TIMEZONE=Asia/Shanghai TANDEM_EXTRAS="$out" \
  TANDEM_AI_DIR="$HOME/tandem-qwen-test/debian13" \
  TANDEM_CLIP_DIR="$clip" \
  TANDEM_BGE_ARCHIVE=/mnt/h/tandem-linux/models/bge-small-zh-v1.5-int8-1.0.0.tgz \
  bash build-inbox.sh preview
```

以下命令复验本次成品。自行构建后请换成自己的镜像和独立核对过的摘要。省略 `semantic` 仅测试用户服务、界面授权、断线、重连和清除。完整测试会在临时虚拟机的已授权目录中写入并移除六份测试文稿，断网验证文稿与截图的检索及撤销。

```bash
disk=/mnt/h/tandem-linux/vm-preview/debian13-20261227-222559-dqhDA2/tandem.qcow2
digest=6280249be749178a0c9b9a918fec9c02b3beafe468ad33f3f068358e42d98129
sudo bash tests/lab-index.sh "$disk" "$digest" semantic
```

照片验收从 [scikit-image 0.25.2](https://pypi.org/project/scikit-image/0.25.2/#files) 的指定 wheel 中离线读取七张公开样图。脚本只解包、校验并记录来源，不安装或导入该 wheel。宿主保留清单和来源说明，临时客体只收编号图片。授权「图片」目录时关闭「图片文字」，重启服务，检查十张图的向量和空白 OCR 缓存，分别验证完整描述、短词和无关查询。最后从桌面搜索、手动勾选一张图片并撤销索引授权。

```bash
photos=/mnt/h/tandem-linux/vm-tests/photo-fixtures-skimage-0252
# 首次准备时指定新的输出目录
python3 -IB tests/photo-fixtures.py /path/to/scikit_image-0.25.2-cp313-cp313-win_amd64.whl "$photos"
sudo env TANDEM_TEST_PHOTOS="$photos" bash tests/lab-index.sh "$disk" "$digest" photos
```

### 系统服务

从 `4.1.0~preview21+vm20261227133116` 对应的预览基盘启动后，在控制中心调音量、切静音，在设置中查看输出设备、供电状态、有线链路和日期与时间。外部修改音量后，打开的面板会在约两秒内刷新。没有输出设备、无线网卡或蓝牙适配器时，界面会提示原因。仅安装桌面包不会补齐旧基盘的服务和虚拟硬件。

用 `build-inbox.sh preview` 或 `build-inbox.sh login` 构建时默认启用 `TANDEM_DESKTOP_SERVICES=1`，安装 PipeWire、WirePlumber、RealtimeKit、NetworkManager、wpa_supplicant、BlueZ、UPower、UDisks2、FAT 和 exFAT 工具及 systemd-timesyncd。构建和时区参数见[锁屏与系统时间](#锁屏与系统时间)。`preview` 和 `demo` 启动时检查镜像的 `packages.tsv` 和 WSLg 的 `/mnt/wslg/PulseServer`。具备条件时添加仅支持播放的虚拟 HDA 声卡，缺少条件时跳过声卡。直接使用 WSL 启动脚本时可指定 `TANDEM_VM_AUDIO=none` 关闭播放。

正常启动不添加网卡。需要测试有线链路时，先保存文件并正常关闭要测试的会话。在 PowerShell 7 中执行 `.\gpu.ps1 demo start-isolated` 创建新写入层，再执行 `.\gpu.ps1 demo view`。旧文件留在原写入层，后续恢复目标会切换到新写入层。若要沿用上次会话，改用 `.\gpu.ps1 demo resume-isolated`。也可将 `demo` 换成 `preview`。隔离模式只为本次开机添加受限的 QEMU 用户网络和 DHCP，不开通外网。下次普通恢复仍无网卡。

在 Ubuntu WSL 中使用独立基盘及对应摘要复验。前两项测试把测试音写入临时 WAV，退出时清理。第三项要求 GPU、WSLg 和宿主支持 JSON 的 `pactl`，可用 `TANDEM_TEST_PACTL` 指定其绝对路径。该项只发送静音数据，在宿主上按测试虚拟机进程号核对播放流和录音流，保留系统原有音量。三项测试均使用独立写入层，记录保存在 `H:\tandem-linux\vm-tests`。

```bash
disk=/mnt/h/tandem-linux/vm-preview/debian13-20261227-222559-dqhDA2/tandem.qcow2
digest=6280249be749178a0c9b9a918fec9c02b3beafe468ad33f3f068358e42d98129
sudo bash tests/lab-services.sh "$disk" "$digest" none
sudo bash tests/lab-services.sh "$disk" "$digest" isolated
sudo bash tests/lab-services.sh "$disk" "$digest" wslg
```

### 锁屏与系统时间

运行中的 `preview` 不会自动切换镜像。需要并排体验时，用 `.\gpu.ps1 demo open` 启动单独的「新版体验」会话。它使用同一预览版来源，拥有自己的写入层和控制通道，内存上限为 2560 MiB。仅在这个窗口内，**F1** 打开本机密码窗口，等同于 `.\gpu.ps1 demo password`。关闭查看器后会话仍然运行，用 `.\gpu.ps1 demo view` 重连，用 `.\gpu.ps1 demo stop` 正常关机。关机后若要保留改动，依次使用 `.\gpu.ps1 demo resume` 和 `.\gpu.ps1 demo view`。

集成预览版 `4.1.0~preview21+vm20261227130435` 新增锁屏密码框。**Ctrl+Alt+L** 或桌面菜单可以手动锁屏。自动锁屏和系统发出的锁定请求也使用同一主题。输入密码时显示圆点，退格删除，Esc 清空，按回车解锁。大写锁定、验证中和错误会显示相应提示。首次使用时请从宿主 PowerShell 7 运行以下命令。

```powershell
.\gpu.ps1 preview password
```

小窗默认隐藏密码，点「显示密码」后最多显示 45 秒。窗口只识别当前预览会话对应的初始镜像，使用 WSL 管理员权限读取该镜像的本地初始密码，不会自动输入或写入剪贴板。若用户在客体中改过密码，请使用新密码。旧版无输入框时也可直接输入后按回车。

进入「设置 → 日期与时间 → 查看详情」可查看 `org.freedesktop.timedate1` 的时区、网络校时能力和实际同步状态。预览盘的时区为 `Asia/Shanghai`，通过只更新桌面包的方式升级会保留原系统时区。新版默认启用 systemd-timesyncd，未联网时仍会显示未同步。

在 Debian 13 构建环境中按照相邻源码的 `tandem-os/apps/desktop/SESSION.md` 生成锁屏目录，赋给 `TANDEM_LOCK_DIR`，然后在具备构建环境的 WSL 中执行以下命令。预览版默认也会查找 `/var/tmp/tandem-preview-build/locker`。缺少定制程序时构建会提示使用系统 swaylock。其他版本和时区可按需调整。

```bash
sudo env TANDEM_LOCK_DIR="$TANDEM_LOCK_DIR" TANDEM_VM_TIMEZONE=Asia/Shanghai \
  TANDEM_EXTRAS="$out" TANDEM_AI_DIR="$HOME/tandem-qwen-test/debian13" bash build-inbox.sh preview
disk=/mnt/h/tandem-linux/vm-preview/debian13-20261227-222559-dqhDA2/tandem.qcow2
digest=6280249be749178a0c9b9a918fec9c02b3beafe468ad33f3f068358e42d98129
sudo bash tests/lab-lock.sh "$disk" "$digest"
```

锁屏验收只能针对独立预览基盘运行。测试新建临时写入层，在核对路径、摘要和实际挂载后为临时测试账户设置一次性密码。它不会读取任何 `.unlock` 文件。测试通过键盘和画面检查两次锁定与解锁，最后关机、清理临时盘并复核原盘摘要。

### 先看方案

集成预览版 `4.1.0~preview21+vm20261227142657` 可以在助手里指定清单应用，也可根据当前选区或任务清单列出方案。先执行 `.\gpu.ps1 preview verify-desktop` 核对已运行会话的版本。较旧的窗口不会自动替换。需要保留已有文件时，可以用下文的[桌面包试装步骤](#从报销图片到本机待办)。要使用新版基盘，请按[新会话启动步骤](#试用局部刷新)操作。

1. 在任务中心的「搜索与索引」里选择 `/home/tandem/Pictures`，打开图片文字识别，等三张样图完成索引。
2. 在「文件」中手动选一张凭证，按 **Ctrl+Shift+K**，点「先看方案」再点「分析」。核对选图数量和可用选项。点「返回」会保留输入，编辑原句会取消已显示的方案。
3. 想按主题查找时，输入「把差旅报销截图加入本机待办」。核对方案后点「本机待办」，确认本次检索的文件夹。预览后只保存清单。核对待办后点「确认创建」，交通和住宿两项才会加入待办。
4. 当前任务清单已打开时，试试「把未完成项加入本机待办」。这条路径不需要再次查找原图。
5. 要在文稿里得到可编辑的副本，先在待办核对页点「切换应用」。选「Markdown 清单」，核对应用编号、完整路径、标题和各项内容，点「确认保存」。文件位于 `/home/tandem/Documents/Tandem/<任务编号>.md`。首次预览和取消不会生成文件，切换也不会向原应用写入。
6. 直接从清单窗口点「本机待办」时，默认核对本机待办。切回 Markdown 会按原编号查询，点「撤销并归档」会将未修改的文件移入 `archive/`。保留隐藏的 `.state` 回执目录。应用检测到手动修改后不再归档。归档进行中请避免同时编辑文件。

也可以直接输入「把差旅报销截图保存为 Markdown 清单」。点方案里的「Markdown 清单」，核对文件夹并允许查找，勾选结果后保存本地清单。在回执里点「核对 Markdown」，查看路径和内容，最后点「确认保存」。这条路径不需要先打开默认待办。若在保存本地清单后取消，重启后说「继续上次任务」，仍可从该回执核对同一个应用。

在已有任务清单中说「把当前清单保存为 Markdown 清单」会直接核对未完成项。已选好图片时可以点「清单应用」再点「分析」，只读取所选的图片。应用缺失、重名或更新后，按提示重新选择，不会自动转给其他应用。

在 Ubuntu WSL 的 `tandem-distro` 目录执行以下命令，两个测试分别新建独立写入层。`goal-image` 检查直接指定 Markdown 的短句、各审批页上的应用、回执和文件内容，`handoff-image` 检查显式要求手记和清单的原指令以及冷启动恢复。

```bash
disk=/mnt/h/tandem-linux/vm-preview/debian13-20261227-222559-dqhDA2/tandem.qcow2
digest=6280249be749178a0c9b9a918fec9c02b3beafe468ad33f3f068358e42d98129
sudo bash tests/lab.sh goal-image "$disk" "$digest"
sudo bash tests/lab.sh handoff-image "$disk" "$digest"
```

### 试用局部刷新

上节的基盘以及此前的 `debian13-20261227-195309-UUqdlZ` 都包含新版画面采集程序。已打开的窗口和虚拟机不会自动升级。重新打开查看器可以单独使用 Windows 端的缩放优化。要同时用到虚拟机端的像素比对，需要从新基盘启动。只升级桌面包不会替换系统图形程序。

在 `tandem-distro` 目录执行以下命令前，请保存文件并让集成预览版正常关机。新会话有独立写入层，旧文件和回执留在原会话。执行 `start` 会改变下一次 `resume` 的目标，需要继续用旧会话时请用下文的试装方法。

```powershell
.\gpu.ps1 preview start
if ($LASTEXITCODE -ne 0) { throw '请检查 preview info，不要重复启动' }
.\gpu.ps1 preview view
.\gpu.ps1 preview renderer
```

查看[画面传输与像素测试](graphics/README.md)和[实测结果](ACCEPTANCE.md#2026-12-27-输入时的局部刷新)。

### 从报销图片到本机待办

这条流程需要 `4.1.0~preview21+vm20261227113728` 或包含相应功能的新版桌面包。启动后运行 `.\gpu.ps1 preview verify-desktop` 核对版本。若已打开的是上一版虚拟机，`preview open` 只连接已有会话。请先保存工作、关闭查看器并正常关机。要保留已有文件，按照[试装步骤](UPDATES.md)使用 `preview` 会话和以下新包。也可在关机后用 `.\gpu.ps1 preview start`、`.\gpu.ps1 preview view` 从新基盘进入全新的体验会话。

```powershell
$package = '/mnt/h/tandem-linux/vm-preview/debian13-20261227-222559-dqhDA2/tandem-desktop-vm.deb'
$digest = 'f004c458c92c169afd39d94bd1973a66a46657b2bc950792ef70914c4e9aaec7'
.\gpu.ps1 preview stage-upgrade $package $digest
if ($LASTEXITCODE -ne 0) { throw '请先检查 preview history' }
.\gpu.ps1 preview open
```

1. 在「任务中心」的「搜索与索引」中选择 `/home/tandem/Pictures` 并开启图片文字。等三张样图完成索引。回到桌面，按 **Ctrl+Shift+K** 打开本机助手。
2. 没有选图且当前窗口并非任务清单时，点「本机待办」会填入「找出差旅报销截图，整理成手记和核对清单，再把未完成项加入本机待办」。点「分析」后核对读取范围，允许本次查找。复核两张凭证，预览并单独确认保存。
3. 从回执点「核对本机待办」。取消后可重启，打开助手并选择「继续上次任务」。再次打开复核页，确认创建。已有任务清单处于前台时，「本机待办」示例会核对当前清单。再次查看同一份清单只查询原编号。撤销待办不会删除手记或清单。

使用同样的预览版构建命令生成镜像。以下命令复验此前的局部刷新版，当前预览版的两组测试见[先看方案](#先看方案)。

```bash
disk=/mnt/h/tandem-linux/vm-preview/debian13-20261227-195309-UUqdlZ/tandem.qcow2
digest=4226ecd1f0ed79a7ca0b2b0c1083de2533aa38462a3819c632c22c9f69636bad
sudo bash tests/lab.sh handoff-image "$disk" "$digest"
```

## 文件助手版

在本目录执行 `.\gpu.ps1 rename open`，等待标题带有「GPU · VirGL · 文件助手版」的窗口出现。首次使用不需要配置索引。打开「文件」左侧的「图片」，点选一张凭证，按住 Shift 再点相邻的另一张。按 **Ctrl+Shift+K**，选「所选文件加前缀」，点「分析」。逐项核对新名称，确认后执行。需要恢复时，在同一助手内选择「撤销上次批量改名」，再次核对并确认。

关闭窗口后可用 `.\gpu.ps1 rename view` 重新连接。关机用 `.\gpu.ps1 rename stop`。关机后想找回上次的文件和撤销历史，请依次运行 `.\gpu.ps1 rename resume` 和 `.\gpu.ps1 rename view`。未启用试装时，关机后直接使用 `rename open` 会创建新写入层。

沿用下文待办版的准备步骤及 `out` 目录，在编译和打包时分别执行 `sudo bash tests/lab-native.sh rename` 和 `sudo env TANDEM_EXTRAS="$out" TANDEM_AI_DIR="$HOME/tandem-qwen-test/debian13" bash build-inbox.sh rename`。文件助手版的构建目录、初始磁盘和会话指针均独立。成品验收使用全新写入层和系统自带的三张样图，手动窗口不参与。

```bash
disk=/mnt/h/tandem-linux/vm-rename/debian13-20261227-184916-D0AKNl/tandem.qcow2
digest=6db9d1364e18296d446bc1d19e046499c5ab3fa8e0fb3b317f2b4c65b23fd47f
sudo bash tests/lab.sh rename-image "$disk" "$digest"
```

## 助手与本机待办版

在 PowerShell 7 进入 `tandem-distro`，运行 `.\gpu.ps1 inbox open`。窗口标题含「GPU · VirGL · 待办版」。首次试用时，按 **Ctrl+Shift+J**，进入「搜索与索引」，授权图片目录 `/home/tandem/Pictures` 并启用「图片文字」。等三张样图索引完成，再按 **Ctrl+Shift+K**，点「手记和清单」和「分析」。核对检索范围、原图和识别文字后确认保存。点「打开清单」再选「本机待办」可以单独确认创建未勾选的项目。

本版在下表所有命令的 `gpu.ps1` 后加 `inbox`。例如 `.\gpu.ps1 inbox check` 验证桌面，`.\gpu.ps1 inbox renderer` 检查渲染器。关闭查看器后用 `.\gpu.ps1 inbox view` 重连。用 `.\gpu.ps1 inbox stop` 正常关机后，想继续原来的工作请依次运行 `.\gpu.ps1 inbox resume`、`.\gpu.ps1 inbox view`。未启用试装且没有运行中的会话时，`inbox open` 创建全新写入层。

## 在 Windows 中试用

本机已为候选版准备了单独的 H 盘目录和 WSL2 构建环境。打开 PowerShell 7，进入 `tandem-distro` 目录执行 `.\gpu.ps1 open`。未启用试装且没有运行中 GPU 会话时，默认新建写入层。若上次已正常关机，希望继续使用其中的文件，请改用 `.\gpu.ps1 resume`，然后运行 `.\gpu.ps1 view`。

| 命令 | 用途 |
| --- | --- |
| `.\gpu.ps1 open` | 连接或启动 GPU 会话，试装后恢复所选写入层，等待登录后打开 Windows 查看器 |
| `.\gpu.ps1 view` | 仅连接已运行的 GPU 虚拟机，每次只连接一个查看器 |
| `.\gpu.ps1 start` | 新建独立写入层并无窗口启动 |
| `.\gpu.ps1 resume` | 使用上次 GPU 会话的写入层无窗口启动 |
| `.\gpu.ps1 info` | 检查 QEMU 和 KVM 状态 |
| `.\gpu.ps1 check` | 等待登录，检查 Sway、Qt 窗口、显示端口权限以及 VirGL 上下文 |
| `.\gpu.ps1 renderer` | 在客体 Wayland 会话中运行 Qt 6 GL 探针 |
| `.\gpu.ps1 logs \| Select-String GL_RENDERER` | 在启动后查看桌面自身的图形渲染器日志 |
| `.\gpu.ps1 capture` | 在当前写入层目录保存 Wayland 截图 |
| `.\gpu.ps1 stop` | 请求 GPU 虚拟机正常关机。关闭查看器不会自动关机 |

打开桌面搜索按 **Ctrl+K**。将 Windows 输入法切到英文，在搜索框内按 **Ctrl+空格** 切换客体的英文和拼音。输入 `wenjian`，按空格可选中「文件」。中文候选来自 Debian 的 Fcitx5 本机词库。窗口内的组合键可能被宿主输入法拦截，调试时可用 `.\gpu.ps1 key ctrl spc` 将组合键直接送到虚拟机。

这套启动配置在本机使用 WSL2、KVM、QEMU 的 SDL offscreen、VirGL 和 Mesa D3D12。默认优先使用 NVIDIA 适配器。查看器依赖 Windows Python、Tk 和 Pillow。WSL 需要支持 SDL 及 VirGL 的 `qemu-system-gui`、Mesa D3D12 驱动以及可用的 `/dev/dxg` 和 `/dev/kvm`。可在 WSL 中指定 `MESA_D3D12_DEFAULT_ADAPTER_NAME` 选择其他适配器，需在本机重新验证。若看到 `llvmpipe`，该上下文运行在 CPU 上。若宿主不支持此 GPU 路径，仍可使用原有 [CPU 启动入口](README.md)。

## 原版与候选版相互独立

| 入口 | WSL 构建根目录 | H 盘成品 | WSL 用户状态目录，位于 `~/.local/state` |
| --- | --- | --- | --- |
| `vm.ps1` | `/var/tmp/tandem-distro` | `tandem-linux\vm` | `tandem-vm` |
| `dev.sh` 无窗口 CPU 测试 | `/var/tmp/tandem-distro-dev` | `tandem-linux\vm-dev` | `tandem-vm-dev` |
| `gpu.ps1`、`gpu.sh` | `/var/tmp/tandem-distro-dev` | `tandem-linux\vm-dev` | `tandem-vm-gpu` |
| `gpu.ps1 inbox` | `/var/tmp/tandem-lab-build` | `tandem-linux\vm-inbox` | `tandem-vm-inbox` |
| `gpu.ps1 rename` | `/var/tmp/tandem-rename-build` | `tandem-linux\vm-rename` | `tandem-vm-rename` |
| `gpu.ps1 preview` | `/var/tmp/tandem-preview-build` | `tandem-linux\vm-preview` | `tandem-vm-preview` |

构建候选版只更新独立目录中的 `current`。CPU 和 GPU 可以从同一个候选基础盘创建各自的写入层，互不共用套接字、进程号或上次会话指针。内核、内存和硬盘带宽依然是宿主共享资源。自动测试会占用相应的会话指针，适合在单独的开发会话中运行。候选版每次构建单独生成测试账户的解锁文件，仅保存在 WSL 的 `/var/tmp/tandem-distro-dev/<镜像目录名>.unlock`。

只有 `gpu.sh` 会提供 `org.tandem.display.0` 设备。udev 只给 `tandem` 用户授予该设备的读写权限。会话启动时检测到此设备才使用 GLES2 并输出 Qt 图形日志，普通 CPU 模式继续使用 Pixman 和软件 GL。查看器通过开发用户私有目录下的 Unix 套接字接收画面。该通道没有 TCP 监听端口，虚拟机不挂载宿主个人目录。

## 重建候选盘

在 Ubuntu WSL 的 `tandem-distro` 目录以 root 身份执行。首次构建可从已有的 Debian 13 编译环境复制，约需 2 GiB，另为打包预留数 GiB 的 Linux 空间。若没有已有编译环境，用 `bash dev.sh bootstrap` 代替前两条命令。WSL 的默认桌面用户 UID 为 1000，其他账户请设置 `TANDEM_DEV_UID`。QEMU 始终以普通用户运行。

```bash
bash dev.sh prepare
bash dev.sh extras
bash dev.sh native
TANDEM_EXTRAS="$HOME/tandem-build/agent-multi" \
TANDEM_AI_DIR="$HOME/tandem-qwen-test/debian13" \
    bash dev.sh image
```

- `prepare` 仅复制 Debian 根文件系统，遇到已有开发根目录会停止。已有环境无需再次运行。更新开发依赖可执行 `bash dev.sh extras`。若 Debian 软件索引过期，请先用 `bash dev.sh bootstrap` 更新。
- `native` 从相邻的 `tandem-os` 复制源码并编译桌面。附加组件与离线模型分别按 [组件构建说明](BUILD-AGENT.md) 和 [模型说明](model/README.md) 准备。省略两项路径可制作只含原生桌面的测试盘。
- 开发入口默认启用 `TANDEM_PINYIN=1`、`TANDEM_GL_TOOLS=1` 和 `TANDEM_INPUT_CHECKS=1`。分别用于拼音配置、图形辅助程序和测试剪贴板工具。原版构建入口默认关闭。按需在准备与打包前设置开关。关掉选项不会卸载之前已经装入开发环境的软件包。
- `image` 将图形代码复制到 Debian 编译环境，再由 `graphics/build.sh` 生成 `/usr/local/bin/tandem-display`。系统级图形工具、输入法和模型随磁盘交付，单独升级桌面应用包不会安装这些系统组件。

### 重建本机待办版

先按上文准备好 `/var/tmp/tandem-distro-dev/root` 的 Debian 13 环境和开发依赖，确保没有挂载其子目录。在 Ubuntu WSL 的 `tandem-distro` 目录执行。用普通账户准备新组件目录，可按[离线构建说明](BUILD-AGENT.md)设置 Cargo 缓存。示例使用本机已解包的模型目录。

```bash
out="$HOME/tandem-build/agent-inbox-$(date +%Y%m%d-%H%M%S)"
bash stage-agent.sh "$out"
sudo bash tests/lab-native.sh
sudo env TANDEM_EXTRAS="$out" \
    TANDEM_AI_DIR="$HOME/tandem-qwen-test/debian13" bash build-inbox.sh
```

首次原生编译会复制 Debian 环境。打包前校验组件和桌面随附的 ACI SDK 是否一致。构建完成后只切换 `/var/tmp/tandem-lab-build/current`，并在此构建根目录下保存本版测试账户的独立解锁文件。不要共享该文件或含有个人记录的写入层。

## 回归验证

### 保留正在使用的桌面

若需要在保留已有 GPU、CPU 会话的同时复验工作区变更，使用 [隔离测试入口](tests/lab.sh)。本机测试基盘固定为 `H:\tandem-linux\vm-dev\debian13-20261227-180509-Boqizu\tandem.qcow2`。入口不会读取交互会话的进程号、套接字或上次会话指针。每次执行都在 `H:\tandem-linux\vm-tests` 下创建新的随机目录和 QCOW2 写入层，在 WSL 的 `/tmp/tandem-lab-XXXXXXXX` 下创建一组私有套接字。不同测试可共用只读基盘，内存、硬盘和显卡仍由宿主共享。

在本目录下用 PowerShell 运行以下任一命令。入口先切换到普通 WSL 用户，再执行打包和无窗口测试。正常结束或断言失败时，只向本次测试机发送关机请求，并保留该测试的写入层和证据。

```powershell
wsl.exe -d Ubuntu -u root -- bash tests/lab.sh baseline
wsl.exe -d Ubuntu -u root -- bash tests/lab.sh baseline qml/TaskButton.qml
wsl.exe -d Ubuntu -u root -- bash tests/lab.sh assistant qml/
wsl.exe -d Ubuntu -u root -- bash tests/lab.sh task qml/
```

- `baseline` 验证 Qt、VirGL 和 Ctrl+Shift+K 输入框。它在独立客体剪贴板中输入和复核一句中文，不提交任务。
- `assistant` 显式授权合成示例图片目录，启用 OCR。按 Ctrl+Shift+K，选择「手记和清单」，核对真实输入框内容，再点击「分析」。检查屏幕显示的等待授权范围、无新增任务及原图校验值，之后点击「允许本次查找」，继续复核、保存、冷启动与撤销。
- `task` 从任务中心的示例进入同一流程，可与助手入口对照。
- 末尾的 `qml/` 会把相邻 `tandem-os/apps/desktop/qml` 树中所有 QML、JS 和 SVG 同步到候选包。也可逐个列出已确认的文件，如 `qml/LocalAgent.qml tools/local-assistant`。增量包以原始桌面包为底，核对原始包的 SHA-256，再在临时目录替换指定文件。其余程序、原生二进制和本机模型保持原版。只在新写入层中执行本地 `.deb` 升级，升级后逐个核对替换文件的摘要。涉及原生接口变化时，需要另行编译匹配的程序。
- 查看输出目录中的 `lab.log`、`overlay.json`、`patch.sha256`、`update.deb`、`task-test.log` 和截图。只有请求增量包或完整任务流程时才会生成对应文件。该入口不启动 Windows 查看器。

### 重编并复验本机待办

进入 Ubuntu WSL 的 `tandem-distro` 目录，使用 root 运行以下步骤。单独的编译环境 `/var/tmp/tandem-lab-build` 首次会从开发根复制 Debian 13 系统，后续复用。编译和测试均不更新任何 `current` 链接。请把第二条命令中的路径换成第一条输出的 `TANDEM_LAB_NATIVE` 值。

```bash
bash tests/lab-native.sh
TANDEM_LAB_NATIVE=/mnt/h/tandem-linux/vm-tests/native-20261227-181927-hyerd07Z bash tests/lab.sh inbox
```

`inbox` 核验程序及编译输入的摘要，再装入全量 QML、本机工具和独立 `aci/sdk/python` 的本机待办与 Markdown 提供方、测试及文档。新写入层完成更新后，测试 SDK 和工作流，再按助手示例生成手记与核对清单，打开「本机待办」。脚本模拟用户确认，检查提交前后的本机 SQLite 记录，重新启动虚拟机，核对同一清单并撤销本次待办创建。该流程保留原手记、清单与图片。

### 复验已打包的待办镜像

已有完整待办镜像时，在 Ubuntu WSL 的本目录以 root 执行 `bash tests/lab.sh inbox-image "$disk" "$digest"`。变量 `disk` 必须是明确给出的 `/mnt/h/tandem-linux/vm-inbox/debian13-…/tandem.qcow2` 文件路径，`digest` 是独立取得的 64 位十六进制 SHA-256。脚本拒绝符号链接、依赖其他磁盘的写入层和校验值不符的文件。

```bash
disk=/mnt/h/tandem-linux/vm-inbox/debian13-20261227-182615-CVDrOH/tandem.qcow2
digest=2540431c4e633add681f0351c2bf43ed4cdd9b2ddf4983ef1eaba08b7fd75456
bash tests/lab.sh inbox-image "$disk" "$digest"
```

此模式不读取工作区桌面源码或增量包。脚本创建独立写入层，检查客体内已安装的桌面包，再执行同样的待办测试。校验结果记录在测试目录的 `verified-image.txt`。保留该测试时，请一起保留原始 QCOW2，因为测试写入层使用绝对路径引用它。复制到其他开发机时，优先使用校验过的原始基盘。测试层含合成任务、索引授权与归档记录，勿将它当作未使用的基础镜像。

### 在空闲开发会话中复验

在独立的空闲 CPU 开发会话运行 `bash dev.sh pinyin-test`，或在空闲的 GPU 候选会话运行 `.\gpu.ps1 pinyin-test`。测试从全新写入层启动，通过虚拟键盘输入拼音，截图记录候选词和上屏结果，在隔离的来宾剪贴板中精确比对「文件」，随后关机。测试期间不传输宿主剪贴板。含任务组件和示例图片时，可用 `bash dev.sh task-test` 复验保存与撤销。

在 WSL 里执行 `TANDEM_TEST_INPUT=1 bash gpu.sh task-test` 可从一份全新的 GPU 写入层连续验证任务、冷启动、撤销和拼音。包含 SDK 或本地模型时，脚本还会执行其自检。

检查 GPU 传输时，请先确保当前 GPU 会话只用于测试、没有查看器连接。运行 `.\gpu.ps1 start`，等待 `.\gpu.ps1 check` 成功后，执行 `python.exe graphics/check-display.py`。脚本通过虚拟键盘打开和关闭任务中心，检查收到的 JPEG 区块能否组成 1440 × 900 的完整画面，在工作区 `.lab` 下保存一张测试截图。完成后执行 `.\gpu.ps1 stop`。详见 [验收记录](ACCEPTANCE.md)。
