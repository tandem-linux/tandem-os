# tandem OS · Rust ACI 发布检查

目标是在 `tandem-os` 主仓与可选的独立 `aci` 仓库之间复用同一版本的 Rust ACI。锁定树摘要记录在 [aci-compat.json](../scripts/aci-compat.json)。

## 从主仓运行

使用 Linux、Python 3.11+、Git、支持 Rust 2024 edition 的稳定工具链和 rustfmt。复验脚本保持 Cargo 离线，不下载或切换版本，不安装日常登录服务。执行前确认相邻目录和使用的二进制可信。

~~~sh
python3 -B scripts/check-release.py --embedded-only
python3 -B scripts/check-release.py --aci ../aci
python3 -B scripts/check-release.py --aci ../aci --runtime-target ../aci/target --desktop apps/desktop
~~~

- `--embedded-only` 仅检查主仓内置 `services/aci` 的 Git 树摘要、工作树状态、6 个核心 Rust 包依赖边界和 App Functions 同步清单。未提交的 ACI 改动会报错。
- 指定 `--aci` 时，会比对独立 ACI 仓库与主仓 `services/aci` 的 Git 树对象，并检查 Rust 格式与脚本语法。
- `--runtime-target` 指向可信 Cargo 构建目录，其下的 `release/` 应包含 ACI 程序、提供方、示例和 `examples/check_dispatch`。可在独立 ACI 仓用 `./build.sh` 构建。预先安装 dbus-daemon、dbus-bin，并保证系统允许创建本机套接字。可选的 `--desktop` 需要已构建 Qt 桌面和运行时。

## 持续集成

[ACI compatibility 工作流](../.github/workflows/aci-compat.yml) 在相关推送和拉取请求中自动检查内置 ACI 版本。手动触发 `workflow_dispatch` 时，可配置仓库变量 `TANDEM_ACI_REPOSITORY`（`owner/repo` 格式；读取私有仓时另配只读 `TANDEM_DEPENDENCY_READ_TOKEN`），核对独立 ACI 仓库并运行 D-Bus、UDS 与 MCP 联调测试。完整 Qt 及窗口验证见 [原生 ACI 工作流](../.github/workflows/aci.yml)。

更多维护步骤见 [GitHub 手册](GITHUB.md) 和 [Agent 窗口验收](AGENT-ACCEPTANCE.md)。

## 历史可复现打包记录

### 固定时间的打包对照

在同版本 Debian 工具链中从同一份已编译程序、Qt 运行库和第三方声明构建。使用工作树中本次发布记录的时间基准，正式发布时应改用相应发行提交的时间戳并和摘要一起保存。

~~~sh
export SOURCE_DATE_EPOCH=1798302076
scripts/package.sh "$DIST" "$QT_RUNTIME" "$AGENT_NOTICES"
scripts/check-reproducible.sh "$DIST" "$QT_RUNTIME" "$AGENT_NOTICES"
~~~

第二步在临时目录中复制依赖并改变其时间戳，使用独立输出路径、不同的时区输入和 umask 077。打包逻辑固定归档顺序、权限、归属、时间戳和压缩参数。不会更改原依赖。两次的 Debian 包及 gzip 便携包各自逐字节相同。检查只覆盖指定的构建输入与工具链，不检验第三方二进制文件的原始构建或签名。

| 文件 | SHA-256 |
| --- | --- |
| tandem-os_4.1.0~preview6-1_amd64.deb | `bf757ed4d7057cb334c15a9dbd91b92f74e2ceecd316a86921795558c89ef0e2` |
| tandem-os-4.1-preview6-linux-x86_64.tar.gz | `1587b9bbd15db5620da58beaf9e7a180f9a7a7272ef3af73819f7ab2fe4b4786` |

## 预览七

使用相同的可复现打包步骤和固定时间值 1798311600，核对两份 deb 和两份便携包，路径、时间和 umask 改变后各自相同。桌面主进程包含默认关闭的临时任务入口。程序包包含公共 NativeFrame.qml，隔离测试的 Rust 适配器、预览程序和启动脚本保留在主仓源码。未创建新的后台服务或开放日常权限。

| 文件 | SHA-256 |
| --- | --- |
| tandem-os_4.1.0~preview7-1_amd64.deb | 31cb78511b2d7785d428dffe59ed7b3a0536b77ba33eeeab6f5457a746b43ee2 |
| tandem-os-4.1-preview7-linux-x86_64.tar.gz | 6403d36cdd7eccbcc0f881e32846a97f192638b0e32b3d508cc2518583f6e0cd |

程序包自检通过本机 Qwen3 的隔离推理与 A2UI 生成。使用从 deb 解出的桌面和相同包内 Qt 库再运行 [独立窗控测试](../platform/wayland-lab/FRAME.md)。常规离线检查已纳入 [天气回放](WEATHER-CHECK.md)。

## 预览八

SOURCE_DATE_EPOCH 取 1798313400。两轮使用相同构建输入，分别改变打包工作目录、依赖时间和文件权限掩码。两个产物各自逐字节相同。另行检查 [升级和回退](../platform/session/UPGRADE-CHECK.md)。日常安装包没有注册实验窗管或开放新的 Agent 控制。独立 Qt 预览与 Rust 适配器随源码提供。

| 产物 | SHA-256 |
| --- | --- |
| tandem-os_4.1.0~preview8-1_amd64.deb | 040216d634973607633f13d09222d3cbdc86333dcfeb158a8c2a74c54470c402 |
| tandem-os-4.1-preview8-linux-x86_64.tar.gz | 05af5c7d4eeedfe6d8a65a57a62991b3d816139e4ba9d08af4ec74c794d66b11 |

交付目录保留 deb 和源代码。便携包在构建期间完成比对，仅记录摘要。未签名，未创建远端发布。

## 4.1 预览九

固定 SOURCE_DATE_EPOCH 为 1798315200。主程序额外启用了可选的 TANDEM_BUILD_MENU，运行时仍只在私有双预览会话按需启用。构建输入见[本次复验](PREVIEW-4.1.9.md)。两个独立打包目录使用不同依赖时间和权限掩码，所得 deb 和便携包分别逐字节相同。另有[私有升级与回退](../platform/session/UPGRADE-CHECK.md)。交付保存 deb、源码和验收材料，便携包记录摘要，未签名或发布到远端。

| 产物 | SHA-256 |
| --- | --- |
| tandem-os_4.1.0~preview9-1_amd64.deb | 28a2473c1841a7e5807c35dd8f6603cf5d9bc2568f238b95ce086eec01b5e816 |
| tandem-os-4.1-preview9-linux-x86_64.tar.gz | 15c0612f6e9b5e4e717f520a91462b390337c7cfbcd4a25d7e504bc9866e2b3f |

## 4.1 预览十

SOURCE_DATE_EPOCH 固定为 1798316400，使用 TANDEM_BUILD_MENU=1 构建主程序。修正恢复卡片焦点和锁定期间的指针事件后再打包，复验以本表两份归档为准。检查覆盖桌面、索引、Rust 提供方与桥接、QML、模型辅助脚本、Qt 文件清单和隔离目录。使用不同绝对路径、依赖时间与权限掩码复打，两个归档均逐字节一致。[复验步骤](PREVIEW-4.1.10.md)和[安装回退](../platform/session/UPGRADE-CHECK.md)列出运行条件。保留 deb、源码和验收产物，便携包只记录摘要。没有签名或远端发布。

| 产物 | SHA-256 |
| --- | --- |
| tandem-os_4.1.0~preview10-1_amd64.deb | b1ff19d786113c28597689f7d6ee8076dcf02e2290eaf07c2763f72a24332395 |
| tandem-os-4.1-preview10-linux-x86_64.tar.gz | cf6a1dd78a1f241d87f63d26888760dd12b01bef9532cfc7867271ab6c7d41f8 |

## 4.1 预览十一

SOURCE_DATE_EPOCH 为 1798318200，主程序使用 TANDEM_BUILD_MENU=1。用不同路径、依赖时间戳和 umask 再次打包，deb 与便携归档各自逐字节一致。两份归档均保留。解包后检查 QML、二进制、资源、Qt 清单与模型辅助程序，另配本机 Qwen3 验证推理与画室生成。使用 deb 解包目录运行两种主题下的截图文字检索和 MCP 关闭测试。参见[本轮复验](PREVIEW-4.1.11.md)与[安装回退](../platform/session/UPGRADE-CHECK.md)。无签名，未发布至远端。

| 产物 | SHA-256 |
| --- | --- |
| tandem-os_4.1.0~preview11-1_amd64.deb | 6572f3e364f5b63b8f73d657e18620865abc3785a5f6578185db6df5454b91aa |
| tandem-os-4.1-preview11-linux-x86_64.tar.gz | 008d6191507d2a71fd6e10621813be1ed275a4a7783a5034507a2c0226c00cf5 |

## 4.1 预览十二

SOURCE_DATE_EPOCH 为 1798319300，主程序启用 TANDEM_BUILD_MENU=1。验证时解包两种归档，比较二进制、QML、助手脚本和 Qt 文件清单。官方 MCP SDK 通过私有会话与打包的 Qt 桌面、Rust 窗口提供方通信。使用独立的设置和样本。Qwen3 本机推理与画室生成另行加载本机权重。重打包时使用 scripts/check-reproducible.sh 更改构建路径、依赖时间和权限掩码，结果见交付目录 checks.json。[本轮复验](PREVIEW-4.1.12.md)与[升级回退](../platform/session/UPGRADE-CHECK.md)记录详细步骤。未签名，未远端发布。

| 产物 | SHA-256 |
| --- | --- |
| tandem-os_4.1.0~preview12-1_amd64.deb | c0a7e3d68f567464cd6a6abdf1357931f356e4a2c2994668a15d7307feb4ff69 |
| tandem-os-4.1-preview12-linux-x86_64.tar.gz | efa7955e30c46cd11701a22059afb5be9c8642979b65bff9e5ac7911edb9ad37 |

## 4.1 预览十三

SOURCE_DATE_EPOCH 为 1798320600，主程序构建开启 TANDEM_BUILD_MENU=1 和 TANDEM_BUILD_OUTPUT_WATCH=1。Wayland 原生输出监听的开发依赖见[本轮复验](PREVIEW-4.1.13.md)。解开两种归档核对程序、模型适配器、桌面 QML 和 Qt 清单。使用 scripts/check-reproducible.sh 变化绝对路径、依赖时间、时区和权限掩码后两种归档完全一致。检查针对相同的预编译输入，不能推断所有平台从源码重编都逐字节一致。离线[升级与撤回](../platform/session/UPGRADE-CHECK.md)只触及私有 dpkg 数据库。未签名、未远端发布。

| 产物 | SHA-256 |
| --- | --- |
| tandem-os_4.1.0~preview13-1_amd64.deb | 60f137e1d4e09333ab5c8f23e54f9d65f5b6d8801c95205225e17d884bf1254d |
| tandem-os-4.1-preview13-linux-x86_64.tar.gz | c34e897a051867174d00398efef01ef8df0d9ce782a91c6c102910c66e7bc1a9 |

## 4.1 预览十四

构建基准时间 SOURCE_DATE_EPOCH 为 1798321800，主程序启用 TANDEM_BUILD_MENU=1 与 TANDEM_BUILD_OUTPUT_WATCH=1。历史包使用自己的时间基准。本轮首次重复打包因为临时文件系统空间不足而中止。回收本次构建缓存后重新在独立目录打包。

| 文件 | SHA-256 |
| --- | --- |
| tandem-os_4.1.0~preview14-1_amd64.deb | 8fe3a5a115ee0087b5e80d4f63e7d176dea95d1ed25d9027d9454f0f5115f31d |
| tandem-os-4.1-preview14-linux-x86_64.tar.gz | d7fda5e7c68404242864b7b93736e9a21a9862d96eb2f79cbc1006c1f51d202f |

[桌面与助手验收](PREVIEW-4.1.14.md)用包内桌面测试输入和授权，核对临时相册与手记、文件的布局。独立仓的运行检查使用本版安装包内的 aci-manager、aci-cli 和 aci-mcp，以及相同锁定版本下构建的示例和测试提供方。提供方路径需要与实际登记一致，临时符号链接不满足校验，改用真实的测试文件。复测通过独立消息总线、MCP、UDS、取消传播、权限收回、Qt 只读投影与客户端注册。完整 Shortcuts 应用的[依赖预检](SHORTCUTS-WAYLAND.md)仍然未通过。

## 4.1 预览十五

使用 SOURCE_DATE_EPOCH=1798323100、TANDEM_BUILD_MENU=1 和 TANDEM_BUILD_OUTPUT_WATCH=1。对同一批编译产物，在不同路径、依赖时间、时区和 umask 下重新打包，两份交付物各自的字节完全一致。未验证从零编译所有依赖的可复现性。

| 文件 | SHA-256 |
| --- | --- |
| tandem-os_4.1.0~preview15-1_amd64.deb | d31e822b593c814d566da109b9751c9af37426b73f070491f4fdfc678519f3d2 |
| tandem-os-4.1-preview15-linux-x86_64.tar.gz | 57628961cfdda3a70935fb864863a7e37382a555739b3a03754accc88a268335 |

解开两种包后，逐一核对桌面、ACI、推理工具、QML 与 Qt 运行时清单。使用包内工具与单独准备的本机依赖通过 Qwen3 查询分类和 A2UI 生成自检。包内没有 GGUF、ONNX 和 Node 依赖。见[预览十五](PREVIEW-4.1.15.md)与[私有升级记录](../platform/session/UPGRADE-CHECK.md)。

## 4.1 预览十六

本轮使用 SOURCE_DATE_EPOCH=1798324200、TANDEM_BUILD_MENU=1 和 TANDEM_BUILD_OUTPUT_WATCH=1。在路径、依赖时间、时区和 umask 不同的环境，以同一批编译产物重新打包，两种包都逐字节一致。未从零重新编译全部依赖。

| 文件 | SHA-256 |
| --- | --- |
| tandem-os_4.1.0~preview16-1_amd64.deb | b83d843c549a4a75c363adc320cde25a444e6631a0e47aad181c81e9ed400ec6 |
| tandem-os-4.1-preview16-linux-x86_64.tar.gz | f0daa20d16a838fe8a1348aea56889ecd6e686e2faa52b4da6c51fbc07fc3c63 |

首轮候选在本机锁屏失败的延迟确认测试中暴露问题，已撤下。这里的摘要只适用于修复后的版本。两个包均已解开，对照本机桌面、Rust 窗口提供方、ACI、QML、Qt 清单及助手工具。使用另备的模型与依赖，通过本机 Qwen3 和 A2UI 自检。模型权重、Python SDK 和 Node 依赖需要另备。见[预览十六](PREVIEW-4.1.16.md)与[私有安装回退](../platform/session/UPGRADE-CHECK.md)。

## 4.1 预览十七

使用相同的编译产物与依赖，固定 SOURCE_DATE_EPOCH 为 1798325100，在不同路径、文件时间和 umask 下打包两次。两组文件分别逐字节一致。两个包内的二进制、QML、Qt 清单、工具和资源均通过比对。此检查不涉及从独立源码重编全部依赖。使用方法与[预览十七](PREVIEW-4.1.17.md)中的复验入口配套。

| 文件 | SHA-256 |
| --- | --- |
| tandem-os_4.1.0~preview17-1_amd64.deb | ea7a89d841070ef62a73245335702897f78008501f65953ee21c522ed3c7b3cd |
| tandem-os-4.1-preview17-linux-x86_64.tar.gz | d4a84de78d28652574d1615ba84d93aee3ac0c5bdd41a716f878a314cf648d50 |

对解包的可执行文件运行私有 D-Bus、MCP、UDS 和 Qt 图形测试。[离线升级与降级](../platform/session/UPGRADE-CHECK.md)全程核对 8 份非包文件。使用外部本机推理环境复测助手。模型、Python SDK 与 Node 依赖需要另行准备。此版本未签名，未发布到仓库。

## 4.1 预览十八

固定 SOURCE_DATE_EPOCH 为 1798326540，复用本轮已构建的程序和依赖。用 scripts/check-reproducible.sh 改变路径、依赖时间、时区及 umask 后重新打包。两种格式各自逐字节相同。解包复查了应用、Qt 清单、Rust 提供方、QML 和本机助手。没有独立重编全部依赖。

| 文件 | SHA-256 |
| --- | --- |
| tandem-os_4.1.0~preview18-1_amd64.deb | 17281f79a242f618daf73ed110f498ae8ffdfd66f03f777b29ef2f98f807a797 |
| tandem-os-4.1-preview18-linux-x86_64.tar.gz | 5eaf73c6948d37edf8b5f643125686dbd6c1a62ea46c302ff20ddc19e7794d35 |

[复验与使用范围](PREVIEW-4.1.18.md)包括日常相册接管和隔离的 niri 窗管实验。以本次解包的程序复测跨仓链路，输出 31 条通过记录，包括 Rust ACI、Qt 只读选区、D-Bus 激活、Unix 套接字和 MCP。Shortcuts 图形依赖、构建与运行仍待验。[升级与回退](../platform/session/UPGRADE-CHECK.md)采用私有离线数据库。软件包未签名，未发布到外部仓库。模型和配套的推理依赖需要另备。

## 预览十九

使用 SOURCE_DATE_EPOCH=1798327800。对同一套已构建输入改变路径、依赖时间戳、时区和 umask，分别重建两个包，均逐字节相同。该测试检查打包结果，不对独立工具链编译后的二进制作可复现性承诺。

| 文件 | SHA-256 |
| --- | --- |
| tandem-os_4.1.0~preview19-1_amd64.deb | b290bfe701af877ee11a93a67186b9f1e4551bc1f8ddcbdc063d2940821cea10 |
| tandem-os-4.1-preview19-linux-x86_64.tar.gz | b651e47329c19bf6c1301cda36ec9c2525f213050d5952ab2e3431962e77a3a9 |

[验收说明](PREVIEW-4.1.19.md)和[隔离回退](../platform/session/UPGRADE-CHECK.md)列出界面与数据恢复测试。使用包内的程序重跑跨仓脚本，共 31 条通过记录，Shortcuts 图形依赖预检、构建和界面验收仍待完成。

## 预览二十

SOURCE_DATE_EPOCH 固定为 1798329600。沿用相同应用二进制，变更目录、Qt 与许可文件时间戳、时区和文件权限掩码后再次打包。下列两个产物的字节对比均通过。此次没有比较两次从零编译的二进制。

| 文件 | SHA-256 |
| --- | --- |
| tandem-os_4.1.0~preview20-1_amd64.deb | 6f5c35c4c9ec910ebcc8a600872c279dc4c65b20cd1d1b7011a21056ef7a8db0 |
| tandem-os-4.1-preview20-linux-x86_64.tar.gz | bce1e3dfcb12c67a69f2ff04e5f1e9d0e461be7cba51f015d8f04772a141e8b0 |

[电源与窗口验收](PREVIEW-4.1.20.md)使用包内 Qt 程序和 Rust 操作提供方。[私有 dpkg 验收](../platform/session/UPGRADE-CHECK.md)完成升级、回退及清除。真实登录、设备唤醒和公开发布需单独验收。
