# Debian 安装、升级和回退验收

## 预览 22 · Debian 13 与 Qt 6

本检查针对主仓的 `tandem-os` amd64 安装包。先安装基础版，升级到同一预览版中版本号更高的 Agent 版，再降级到原基础版、移除、重新安装 Agent 版并彻底清除。它不覆盖从 Qt 5 迁移到 Qt 6，也不处理虚拟机专用的 `tandem-desktop-vm`。

在 Linux 上使用普通用户、Python 3.11 以上、支持 `--size` 和 `--perms` 的 bubblewrap 以及非特权用户命名空间。准备两个互不嵌套的绝对路径，均不经过符号链接。

* `PACKAGES` 是自己拥有的私有目录，权限为 0700，放入下表两份包并留出解包和升级空间。从可信的构建记录分别取得两个 SHA-256，重新构建后须使用相应的新摘要。
* `DEBIAN_ROOT` 是可信、静止的 Debian 13 amd64 测试根副本，位于包目录之外。需要可读的系统工具、Python 3、dpkg、所需库和 `/var/lib/dpkg/{status,info/*.list}`，其中已登记两包的系统依赖且未安装 Tandem。不要使用正在运行的系统根。

从仓库根目录运行。

~~~sh
python3 -IB platform/session/check-upgrade.py --qt6 \
    "${PACKAGES:?缺少私有包目录}" "${BASE_SHA256:?缺少基础版摘要}" \
    "${AGENT_SHA256:?缺少 Agent 版摘要}" "${DEBIAN_ROOT:?缺少 Debian 测试根}"
~~~

| 本次输入文件 | SHA-256 |
| --- | --- |
| `tandem-os_4.1.0~preview22-1_amd64.deb` | `81d5bcaa47f6bc65e6eddbcf5fd8143526fbcaf530ed5c72db1ded994432afc3` |
| `tandem-os_4.1.0~preview22-1+agent1_amd64.deb` | `e659a362885b8506944b95726723043f4e86ac0e215a10a9761453166630ab8c` |

沙盒以只读方式挂载测试根的工具、库、包状态和 `info` 目录，仅复制 `status` 与 `*.list` 来初始化私有数据库。安装写入沙盒内限额 192 MiB 的 tmpfs，使用独立的 `--root` 和 `--admindir`，不跳过依赖检查。每步用 `dpkg-query` 核对登记状态、版本与文件清单，逐文件比较内容摘要、模式和属主，并检查其他包的状态及八份包外样本。检查范围不含 apt 联网求解、实际依赖文件是否齐备、系统触发器、运行桌面或恢复真实用户数据。

### 预览 22 实测

使用 Debian 13 的 dpkg 1.22.22、Qt 6.8.2 构建产物和 856 个已登记软件包的元数据快照。Agent 版取自 `66b360d`。初次安装有 360 个文件，升级后 417 个，新增 57 个、变更 19 个。回退后与初装的 360 个文件逐一一致。移除后剩余 0 个，重新安装 Agent 版恢复全部 417 个，彻底清除后剩余 0 个。每一步的 856 个其他包版本与状态均未改变，八份包外样本的内容、权限、inode 和 ctime 均保持不变。

另在测试用的元数据副本中去掉 `qt6-svg-plugins`，dpkg 因依赖缺失拒绝完成安装。传入错误的 Agent 版摘要时，脚本在启动安装前拒绝。上述结果仅对应表中的两个样包。

## 旧版 Qt 5 验收记录

不带参数时仍复验 preview2 → preview3。下列旧版命令使用固定交付路径，脚本支持相邻版本直至 preview20 → preview21，沙盒内外分别比对摘要。

| 固定输入文件 | SHA-256 |
| --- | --- |
| `/workspace/交付/tandem/4.1-preview2/tandem-os_4.1.0~preview2-1_amd64.deb` | `11031fdd9762a02751ba9ce88aded0e29bb5851bcedc031917a81a62fae8f5be` |
| `/workspace/交付/tandem/4.1-preview3/tandem-os_4.1.0~preview3-1_amd64.deb` | `65ca2191e40a36a889a92f1d017de855245377e9aa9385285596f1736631c256` |
| `/workspace/交付/tandem/4.1-preview4/tandem-os_4.1.0~preview4-1_amd64.deb` | `3f7b986f6074de9c3e60d93b7945d2c4be78baa1b76554d154f4d613cd1a9de3` |
| `/workspace/交付/tandem/4.1-preview5/tandem-os_4.1.0~preview5-1_amd64.deb` | `dd508ba7af8a2bb2783aefb582348fb4019af7a4702cc1d78bd0a0292b6c49e3` |

## preview2 → preview3 实测记录

在 dpkg 1.22.22 上多轮完整运行均通过，包括新增可选参数及隔离副本后的回测。preview3 相对 preview2 新增 4 个文件，改变 11 个，无删除项。降级后新增的 4 个文件全部移除，旧版本的文件哈希和权限全部恢复。

| 步骤 | 私有数据库结果 | 匹配的包文件 | 未改变的样本 |
| --- | --- | ---: | ---: |
| 初装 preview2 | 4.1.0~preview2-1 已安装 | 1,109 | 8/8 |
| 升级 preview3 | 4.1.0~preview3-1 已安装 | 1,113 | 8/8 |
| 降级 preview2 | 4.1.0~preview2-1 已安装 | 1,109 | 8/8 |
| 清除 tandem-os | 无该软件包记录 | 0 | 8/8 |

两个包的文件内容总量分别为 130,912,727 和 130,994,270 字节。先将压缩包复制到私有目录，核对并只读挂载副本，避免测试期间交付目录中的文件被重新构建。原始清单由 dpkg-deb 流式读取，无须把两份基准树解压到磁盘。控制归档必须只含根目录和 control。检查包名、版本、架构、普通文件、目录、属主、权限和路径范围，拒绝链接、特殊文件、维护脚本和触发器。

每一步将 dpkg-query 的包状态和已登记路径与独立清单比对，再遍历整个安装根，逐一核验文件 SHA-256、类型、权限、属主和目录集合。只有一次性数据库内部状态单独检查。清除后也会核对是否留下额外文件或目录。8 个未入包的样本覆盖用户配置、文稿、状态库、SDDM 配置、另一个 Wayland 会话、另一个用户服务、主题目录本地配置及应用目录下的个人文件。每步都检查其内容、权限、inode 和 ctime。

## 复验方法

在备有所选两份固定文件的 Debian amd64 环境，以普通用户从仓库根目录执行。需要 Python 3.11 以上、dpkg、bubblewrap、可用的非特权用户命名空间、可写的 /dev/shm 和足够的临时空间。实测环境为 Python 3.13.5 和 bubblewrap 0.12.0。无参数复验 preview2 → preview3 → preview2 → 清除。

~~~sh
/usr/bin/python3 -IB platform/session/check-upgrade.py
~~~

### preview3 → preview4 专项验收

从可信构建记录或已验签的发布清单取得 preview4 包的 SHA-256，赋给 shell 变量 `PREVIEW4_SHA256` 后运行。命令只接受一个选项及一串恰好 64 位的十六进制字符。缺少参数值、重复选项、任意路径或其他参数都将被拒绝。

~~~sh
/usr/bin/python3 -IB platform/session/check-upgrade.py --preview4-sha256 "${PREVIEW4_SHA256:?缺少可信构建摘要}"
~~~

SHA-256 用于核对文件是否与可信记录一致。脚本不验证发布者签名。单独计算待测文件的摘要并直接回填，无法证明文件来源。只使用已核对来源的自有构建包。

脚本会在安装前核对两份清单，并在每次 dpkg 操作后单独检查 `/opt/tandem/tools/studio.mjs` 和 `/opt/tandem/tools/local_wish.py`。preview3 初装时两者均应缺失。升级到 preview4 时两者均须为非空普通文件，内容与权限须匹配新包。降级到 preview3 后必须全部移除。清除后还会再查一次。

## preview3 → preview4 实测记录

构建摘要为 `3f7b986f6074de9c3e60d93b7945d2c4be78baa1b76554d154f4d613cd1a9de3`。本次隔离回测从 1,113 个文件升级到 1,115 个，新增 2 个、变更 14 个、移除 0 个。降级后再次匹配 1,113 个文件，两个新工具均已移除。清除后包文件数为 0。四个阶段中每次核对的 8 份其他文件均未改变。

### preview4 → preview5 专项验收

旧包摘要已从 `4.1-preview4/SHA256SUMS.txt` 核对，并与交付包实际 SHA-256 比对一致。脚本将该摘要固定为本轮基线。新包的可信摘要通过另一个互斥选项传入。

~~~sh
/usr/bin/python3 -IB platform/session/check-upgrade.py --preview5-sha256 "${PREVIEW5_SHA256:?缺少可信构建摘要}"
~~~

两个版本的安装清单必须都包含非空的 `tools/studio.mjs` 和 `tools/local_wish.py`。以下路径相对 `/opt/tandem/`。脚本在安装前检查两份归档，在升级后再检查两次实际安装所得的文件，要求以下五项均非空，各自的内容摘要发生变化，且权限符合预期。

| 路径 | 两个版本的权限 |
| --- | --- |
| `tandem-os` | 0755 |
| `tandem-indexd` | 0755 |
| `tools/tandem-agent` | 0755 |
| `tools/semantic-worker` | 0755 |
| `qml/WishPane.qml` | 0644 |

降级到 preview4 后，两项工具必须保留。所有包内文件的路径集合、权限和内容摘要都须与初装实测记录完全一致。清除时再检查两个工具均已移除。每一步照常核对目录、软件包登记和 8 个未入包样本。

加入 preview5 选项后，原有 preview2 → preview3 → preview2 和 preview3 → preview4 → preview3 两组隔离回归均通过。另用内存样本检查了 6 组错误选项、15 组目标文件缺失、权限错误或内容未变的情形，以及 4 组缺少既有工具的情形。

## preview4 → preview5 实测记录

修复选图校验后重新构建的 preview5 已通过四步回测。新旧两包都有 1,115 个文件，变更 11 个，没有增删。五项指定程序和资源的内容发生变化，权限符合预期。降级后全部包文件与首次安装的路径、权限和内容摘要一致。清除后包文件数为 0。每步核对的 8 份包外样本均未变更。

## 隔离范围与旧版测试边界

旧版检查在 `/dev/shm` 或 `/tmp` 内新建权限为 0700 的随机测试目录，Qt 6 检查在私有包目录下新建，退出时清理。每个压缩包至多 96 MiB，文件内容总量须小于 160 MiB，归档条目至多 4,096 个。隔离环境使用 bwrap --unshare-all，清空宿主环境，移除有效 Linux capabilities。命名空间内 UID 0 仅对应外部一个普通用户。系统工具及测试输入只读挂载，宿主的 /var、/etc、/run、家目录、包数据库和登录会话均不挂载。测试遇到隔离或摘要校验失败时直接退出，不会退回宿主安装。

私有根为 `/work/root`，数据库位于 `/work/root/var/lib/dpkg`，日志和临时文件均位于此次私有工作区。仅旧版空数据库测试使用 `--force-depends`。所有版本使用 `--no-triggers`。这些选项仅用于本测试，勿用于真实系统安装。

验收覆盖 dpkg 的文件替换、登记、降级和卸载行为。它没有验证 apt 求解、依赖齐备性、系统触发器、正在运行的桌面、应用数据迁移、真实 SDDM 登录、整机重启或断电恢复。全程没有执行包内程序，也没有更改主机的默认会话或启用服务。

## preview5 → preview6 实测记录

预览六发布候选摘要为 `bf757ed4d7057cb334c15a9dbd91b92f74e2ceecd316a86921795558c89ef0e2`。两次独立打包后通过字节对照。预览五的摘要固定在脚本内。仍需从可信记录取得新包摘要。

~~~sh
/usr/bin/python3 -IB platform/session/check-upgrade.py --preview6-sha256 "${PREVIEW6_SHA256:?缺少可信构建摘要}"
~~~

两版均有 1,115 份包文件。预览六更新 4 份，没有增删。专项检查要求桌面程序、tools/tandem_host.py 和 AGENT.md 字节有变化且权限正确，并保持两份画室工具。初装、升级、降级、清除全部通过。降级后的路径、权限和摘要全部复原，每一阶段 8 份包外样本均保持原有节点、状态变化时间和内容。

## 预览六与预览七

~~~sh
python3 -IB platform/session/check-upgrade.py --preview7-sha256 31cb78511b2d7785d428dffe59ed7b3a0536b77ba33eeeab6f5457a746b43ee2
~~~

在同一隔离测试流程中从预览六升级至预览七。包文件从 1,115 个增至 1,116 个。无删除。新增 NativeFrame.qml，主程序、Dock.qml、WidgetData.js、WeatherStore.qml 以及 ROADMAP.md 共 5 个文件变化。升级脚本在解包与安装两个阶段均检查新增窗框和四个运行文件。回退后 1,115 个旧文件的内容和模式完整匹配。清除后无包文件残留。8 份非包样本始终未变。此结果未涵盖实体机的依赖解析、系统触发器、登录与解锁。

## 预览七与预览八

~~~sh
python3 -IB platform/session/check-upgrade.py --preview8-sha256 040216d634973607633f13d09222d3cbdc86333dcfeb158a8c2a74c54470c402
~~~

两版实测均为 1,116 个文件。新增 0，移除 0，变化 9 个。检查脚本分别确认桌面程序、tandem-agent 和 6 个 QML 文件被替换，另有一份 ROADMAP.md 更新。降级后原文件内容和权限复原。清除后包文件为零，全程 8 份包外样本未变。保留上文的宿主和实体机限制。

## 预览八 → 预览九 → 预览八

~~~sh
python3 -IB platform/session/check-upgrade.py --preview9-sha256 28a2473c1841a7e5807c35dd8f6603cf5d9bc2568f238b95ce086eec01b5e816
~~~

两版均为 1,116 个文件，6 个文件有变化。预览九共 131,151,755 字节。强制检查桌面主程序、tandem-agent、DesktopMenu.qml 和 ROADMAP.md 的替换，另有两份说明文档变更。隔离根中回退后，预览八的文件内容及权限全部复原。清除后没有包文件，8 份包外样本不变。本轮没有安装系统服务或切换宿主登录会话。

## 预览九 → 预览十 → 预览九

脚本由 /workspace/交付/tandem 下的 4.1-preview9 和 4.1-preview10 子目录读取两个 deb，验证包名、版本、归档结构及固定摘要。使用临时 dpkg 数据库，未改宿主。

~~~sh
python3 -IB platform/session/check-upgrade.py --preview10-sha256 b1ff19d786113c28597689f7d6ee8076dcf02e2290eaf07c2763f72a24332395
~~~

预览十共 1,117 个包文件，解包内容 131,192,347 字节。新增 LayoutRestore.qml。另有主程序、Main.qml、WindowReview.qml、AGENT.md 和 ROADMAP.md 共 5 个文件改变。回退后预览九的 1,116 个文件全部恢复原内容和权限。清除后包文件为零。8 份包外样本始终不变。该检查不启动桌面或验证实际登录。

## 预览十到预览十一

使用同一套隔离目录和固定的预览十摘要。在上文约定的交付路径放置两份原始 deb 后，从仓库根目录执行以下命令。

~~~sh
python3 -IB platform/session/check-upgrade.py --preview11-sha256 6572f3e364f5b63b8f73d657e18620865abc3785a5f6578185db6df5454b91aa
~~~

预览十一解包后为 131,221,872 字节，仍有 1,117 个文件。主程序、索引服务、FileManager.qml、DiskView.qml、FileSheets.qml、SEMANTIC.md 和 ROADMAP.md 共 7 个文件改变。降级后所有包文件的 SHA-256 与权限逐一恢复，清除后没有包文件残留，8 份包外样本始终不变。未变更宿主 dpkg 数据库。测试未启动登录会话，也未回退用户索引的数据库结构。

## 预览十一到预览十二

在独立用户、挂载、网络与 PID 命名空间中使用空数据库。安装预览十一、升级至十二、回退十一、清除。预览十二共 1,117 个包文件，解包内容 131,264,806 字节。11 个文件改变，包括主程序、窗口提供方、三份宿主及中文指令相关工具、四份 QML 以及两份文档。回退后逐个核实预览十一的文件内容和权限，清除后 0 个包文件，8 份独立样本始终不变。未更改宿主数据库。

~~~sh
python3 -IB platform/session/check-upgrade.py --preview12-sha256 c0a7e3d68f567464cd6a6abdf1357931f356e4a2c2994668a15d7307feb4ff69
~~~

## 预览十二到预览十三

脚本固定上一个预览包的摘要。预览十三共 1,117 个包文件，解包内容 131,282,753 字节。与预览十二相比只替换了 tandem-os、AGENT.md 和 ROADMAP.md，文件模式一致。降级后先前版本的每个文件都恢复了原权限和摘要。最后清除时包文件归零，8 份独立样本全程不变。测试仅在独立命名空间与临时数据库中执行。

~~~sh
python3 -IB platform/session/check-upgrade.py --preview13-sha256 60f137e1d4e09333ab5c8f23e54f9d65f5b6d8801c95205225e17d884bf1254d
~~~

## 预览十三到预览十四

脚本在空的私有 dpkg 数据库中从十三升级到十四，再回退十三并清除。预览十四共 1,117 个包文件，解包内容 131,287,191 字节。新增和删除均为零。替换了主程序、LocalAgent.qml、local_plan.py、intent.mjs、AGENT.md 和 ROADMAP.md。检查覆盖文件权限和摘要，回退恢复了全部初始包文件。八份独立测试文件不受影响。

~~~sh
python3 -IB platform/session/check-upgrade.py --preview14-sha256 8fe3a5a115ee0087b5e80d4f63e7d176dea95d1ed25d9027d9454f0f5115f31d
~~~

## 预览十四到预览十五

本轮在独立命名空间中验证初装十四、升级十五、回退十四和清除。两个包各含 1,117 个文件。十五的解包总量为 131,294,374 字节。仅 7 处发生变化，分别为主程序、助手启动器、三份 Python 脚本和两份文档。回退后逐项核对文件路径、模式和摘要。清除后没有包文件残留。八份配置及个人文件样本全程不变。

~~~sh
python3 -IB platform/session/check-upgrade.py --preview15-sha256 d31e822b593c814d566da109b9751c9af37426b73f070491f4fdfc678519f3d2
~~~

脚本使用 /dev/shm 下的一次性目录。新旧包快照、当前安装和 dpkg 临时文件可能同时存在。本轮剩余约 292 MiB 时在写入 libicudata.so.56.dpkg-new 时空间不足。释放已核对的临时解包副本后，在约 420 MiB 空闲空间下从空数据库重新通过。上述大小是本轮环境观察值。此检查不会安装到本机根目录，也不验证外部依赖求解、SDDM 登录和真实用户数据迁移。

## 预览十五到预览十六

本次从空白的私有 dpkg 数据库安装十五，升级到十六，回退到十五再清除。全程断网，不接管当前登录会话。十六安装后共 1,117 个文件、131,299,850 字节。没有添加或移除文件。变动限于主程序、Rust 窗口提供方、接入工具和宿主脚本、四个 QML 文件、两份文档。回退时逐项核对原始路径、文件模式与 SHA-256。清除后包文件数为零。8 份设置和个人样本保持不变。

~~~sh
python3 -IB platform/session/check-upgrade.py --preview16-sha256 b83d843c549a4a75c363adc320cde25a444e6631a0e47aad181c81e9ed400ec6
~~~

十五的固定摘要为 d31e822b593c814d566da109b9751c9af37426b73f070491f4fdfc678519f3d2。复验需要把两个版本放在 /workspace/交付/tandem 下对应的 4.1-preview15 和 4.1-preview16 目录。此项只验证包的文件切换和回退，不包括在线安装依赖、用户数据迁移或 SDDM 登录。

## 预览十六到预览十七

本次在隔离的空数据库运行四个步骤。先装十六，升级到十七，回退到十六，最后清除。未使用宿主的软件包数据库。升级后 1,117 个文件共 131,302,009 字节。仅替换桌面主程序、tools/local_plan.py、tools/intent.mjs、AGENT.md 和 ROADMAP.md。五个文件的内容与模式均与新包一致。回退后核对所有路径、权限与 SHA-256。清除后剩余 0 个包文件。8 份非包文件样本在每一步均保持原样。

~~~sh
python3 -IB platform/session/check-upgrade.py --preview17-sha256 ea7a89d841070ef62a73245335702897f78008501f65953ee21c522ed3c7b3cd
~~~

使用上文同一目录约定。十六的固定摘要为 b83d843c549a4a75c363adc320cde25a444e6631a0e47aad181c81e9ed400ec6。本项不测试在线依赖求解、桌面登录或真实数据迁移。

## 预览十七到预览十八

私有 dpkg 数据库从空白状态依次完成十七的安装、升级到十八、降级到十七和彻底清除。没有操作当前系统数据库。升级后 1,117 个包内文件共 131,304,175 字节。新增 0 个、移除 0 个，替换主程序、qml/SessionAlbum.qml、tools/local_plan.py、AGENT.md、ROADMAP.md 五项。降级后验证了每个文件的路径、模式和 SHA-256。卸载后有 0 个包内文件残留，8 份非包样本全程不变。

~~~sh
python3 -IB platform/session/check-upgrade.py --preview18-sha256 17281f79a242f618daf73ed110f498ae8ffdfd66f03f777b29ef2f98f807a797
~~~

使用前文的固定目录约定。十七的固定摘要为 ea7a89d841070ef62a73245335702897f78008501f65953ee21c522ed3c7b3cd。未验证真实机器的登录、依赖下载与数据迁移。

## 预览十八与十九

对预览十八使用已固定的包摘要。预览十九使用[本轮打包记录](../../docs/RELEASE-CHECKS.md)中的摘要。命令从主仓根目录执行，需要两个交付目录中的原始 deb。

~~~sh
python3 -IB platform/session/check-upgrade.py --preview19-sha256 b290bfe701af877ee11a93a67186b9f1e4551bc1f8ddcbdc063d2940821cea10
~~~

测试使用私有挂载、网络、用户和 PID 命名空间及空白 dpkg 数据库。新包 1,117 个文件，合计 131,311,817 字节。没有增删文件。发生变化的是桌面二进制、DesktopMenu.qml、Main.qml、WishStore.qml、AGENT.md 和 ROADMAP.md。降级后逐项校验旧包文件的权限和 SHA-256。清除后包文件为零，8 份模拟个人数据内容不变。该流程未修改实体机器的软件包或登录配置。

## 预览十九与二十

预览十九使用脚本内固定的摘要。预览二十采用[单独的打包校验](../../docs/RELEASE-CHECKS.md)。在两个原始交付目录保留不变的情况下，从源码根目录运行

~~~sh
python3 -IB platform/session/check-upgrade.py --preview20-sha256 6f5c35c4c9ec910ebcc8a600872c279dc4c65b20cd1d1b7011a21056ef7a8db0
~~~

两版都包含 1117 个文件，预览二十包内文件共 131328360 字节。没有增删文件。桌面主程序、DesktopMenu.qml、AGENT.md 和 ROADMAP.md 更新。使用隔离命名空间与空白 dpkg 数据库，回退后旧版每个文件的模式和内容一致，清除后没有包文件，8 份额外的测试文件均未变化。
