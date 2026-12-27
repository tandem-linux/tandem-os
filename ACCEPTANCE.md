# 虚拟机验收记录

本次在 Windows 的 Ubuntu WSL2 环境使用 QEMU 10.2.1 和 KVM，客体为 Debian 13.8 amd64、Linux 6.12.117。虚拟机从 QCOW2 自带的 EXTLINUX、内核及 initramfs 启动。默认没有网卡，未把宿主个人目录映射进虚拟机。测试使用 Qt 生成的示例图和独立写入层。

## 2026-12-28 终端、音量与首次分屏

[复验步骤](DEVELOPMENT.md#从初始桌面分屏调节音量和打开终端)使用 `debian13-20261228-032122-8NUkKe` 和桌面包 `4.1.0~preview21+vm20261227192135`，对应桌面提交 `636522b`、`b852821` 和 `49d3e75`。WSL 和 Windows 核对了基盘与包的 SHA-256。每项从独立临时层登录，退出后清除，记录位于本机 `H:\tandem-linux\vm-tests`。

| 测试 | 软件渲染 | VirGL |
| --- | --- | --- |
| 助手调节音量 | `audio-login-20261228-032429-eSR0PkYJ` | `audio-login-gpu-20261228-032309-kQdSai0O` |
| 首次分屏 | `layout-login-20261228-032546-ZkVxWIwC` | `layout-login-gpu-20261228-032638-AD82iKkT` |
| 打开终端 | `terminal-login-20261228-032731-U7hnzyY1` | `terminal-login-gpu-20261228-032813-fnySpeta` |

音量测试核对了实际 PipeWire 输出。虚拟耳机静音且初始值为 43%，取消后维持原状。确认后调为 30%，恢复后为 43%。手动改到 27% 后不再接受快速恢复。预览后切换输出，两端音量均未被旧请求改变。测试使用虚拟设备和静音音轨，不涉及宿主音量。额外的 Qt 进程测试覆盖手动调节与助手写入重叠、等待系统会话回复期间外部调节及恢复期限到达。

两种模式分别由启动器和搜索打开 `/usr/bin/foot`。按 Ctrl+D 前核对前台终端的工作区和进程，退出后确认原桌面与焦点恢复。双击脚本仅在临时目录用模拟启动器验证了参数。隐藏的 Tk 窗口验过窗口类匹配，已有窗口的激活、还原和闪烁使用模拟 API 回归。

分屏测试先点返回，确认仍是初始最小化窗口。再确认准备、连接和布局，检查实际位置与存储，撤销后保留两窗，文件及手记无变化。下表统计从「打开并继续」到看见分屏，含两次确认、画面采样和脚本点击。每格为一次新建客体的记录，调度和缓存会影响结果。

| 构建 | 软件渲染 | VirGL |
| --- | --- | --- |
| `030714-qrl3oU`，打开后分类 | 13.80 秒 | 13.61 秒 |
| `031512-kHWAgW`，直接使用已选方案 | 10.06 秒 | 6.20 秒 |
| `032122-8NUkKe`，直接使用已选方案 | 6.10 秒 | 6.10 秒 |

原有的分屏和临时相册组合在 `031512-kHWAgW` 通过软件渲染和 VirGL 回归。检查了普通语句仍由本机模型分类、两次确认、两张照片及撤销。另用最新桌面和独立 ACI 运行跨仓检查，记录于 `release-20261228-032213-jDPuyyED`。

## 2026-12-28 交付记录与临时 Wi-Fi

[复验步骤](DEVELOPMENT.md#交付记录和无线网络)使用 `debian13-20261228-030040-ZEBmvR` 和桌面包 `4.1.0~preview21+vm20261227190052`，对应桌面提交 `030a2dd` 和 `37b4559`。WSL 和 Windows 分别核对基盘与包的摘要。下列目录均在本机 `H:\tandem-linux\vm-tests`。

| 测试 | 软件渲染 | VirGL |
| --- | --- | --- |
| 交付记录 | `review-login-20261228-030229-DZrlFH1U` | `review-login-gpu-20261228-030522-D2qLPEN7` |
| 无线网络 | `wireless-login-20261228-030414-vGA4R8lI` | `wireless-login-gpu-20261228-030705-emFNPoPL` |

交付前和原清单刚保存时没有记录。确认创建副本后仅记录任务、清单和应用标识。出行备忘改动一行且项目总数不变时，核对结果仍能显示「副本已修改」。返回后原清单和应用副本的内容摘要均未变化。

无线网络测试在登录桌面主动扫描并接入模拟热点。普通用户取得 `192.0.2.10/24`，NetworkManager 确认配置仅供本次用户使用。单独断开后配置消失，Wi-Fi 仍开启。总开关关闭再打开没有自动重连。未验证实体无线设备、密码代理、互联网或漫游。四个独立写入层均已删除，基盘摘要未变。

## 2026-12-28 账户与登录

[复验步骤](DEVELOPMENT.md#账户与登录)使用 `debian13-20261228-023532-FIE0zJ`，桌面 `cf00dfc`，桌面包 `4.1.0~preview21+vm20261227183543`。WSL 和 Windows 各自校验过 QCOW2 与桌面包。

| 渲染方式 | 最后一次输入到空闲锁屏 | 证据目录 |
| --- | --- | --- |
| 软件渲染 | 60.2 秒 | `account-login-20261228-024003-fCS4dBX8` |
| VirGL | 60.4 秒 | `account-login-gpu-20261228-023720-4qjjYOHI` |

两轮均验证 Ctrl+Q 和回车未误注销，Esc 关闭确认。设置页能读到当前账户。修改锁屏时间后旧监视器仍为 300 秒，重登后为 60 秒。核对新密码页标题和取消提示，Esc 取消改密后旧测试输入仍可解锁。系统改密后，使用新的临时输入通过本次会话解锁、品牌菜单确认注销后 SDDM 重新登录及空闲锁屏解锁。两次测试均使用独立写入层，退出后删除，基盘摘要未变。未改动原有运行窗口。

## 2026-12-28 无索引手选照片

[手选照片复验](DEVELOPMENT.md#手选照片无需开启目录索引)使用 `debian13-20261228-022850-AA0xQ7`，桌面手选逻辑对应 `8711b21`。软件渲染 `manual-login-20261228-023032-uf3jQvmD` 和 VirGL `manual-login-gpu-20261228-023557-386ritoo` 均通过。实测在无索引的普通个人文件夹中通过 Ctrl 点击选择 MAPLE 和 RIVER，中间的第三张图未进入预览或结果。首次取消零写入，第二次保存后注销再登录，回执支持撤销。索引服务始终没有目录授权，未创建索引数据库，三张文件的散列不变。

私有 Wayland 在浅色内置索引和深色独立服务模式中额外检查预览后同名替换，内容和修改时间相同也不能继承授权。脚本 `TANDEM_TEST_MANUAL_ONLY=1 bash tests/window-actions.sh tasks` 在桌面源码目录运行，图像证据位于 `manual-pair-20261228-023439-xUqG8DX8`。

## 2026-12-28 本机助手等待时间

对比 `debian13-20261228-015828-Yvx806` 与 `debian13-20261228-021238-cHFqWZ`（桌面 `78d6c98`）。后者仅将分析期间连续变化的三点动画换成每秒更新的等待时间。两版都用 CPU 执行 Qwen3，保留相同的校验、进程配对、防误触等待与两次明确确认。使用[完整桌面测试](DEVELOPMENT.md#一句话分屏和固定临时相册)并打开 `TANDEM_QA_LAYOUT_TIMES`，每次新启动一台 4 vCPU、3 GiB 的离线虚拟机，第二组交换新旧顺序。

| 渲染方式 | 回车至允许本次（旧 → 新，秒） | 桌面进程 CPU 时间（旧 → 新，秒） | 期间传输更新次数（旧 → 新） |
| --- | --- | --- | --- |
| VirGL ① | 14.51 → 8.26 | 7.40 → 0.22 | 670 → 12 |
| VirGL ② | 13.01 → 8.26 | 6.23 → 0.28 | 598 → 12 |
| 软件 ① | 12.57 → 8.19 | 23.97 → 1.18 | 未统计 |
| 软件 ② | 11.53 → 8.44 | 21.41 → 0.94 | 未统计 |

CPU 时间为桌面进程各线程用户态和内核态用时之和，不包含分类器进程，可以超过墙钟时间。视频更新计数包括局部补丁，没有换算为显示器帧率。八次都走完预览、分屏、切换照片和撤销，并重新核对原文件。结果限这台机器和这条冷启动指令。证据在 `vm-tests/layout-login[-gpu]-20261228-*`，按表中顺序的后缀为 `021059-TDnVnVKy → 021412-fMdlMnFh`、`021658-zE8K3BQp → 021600-AqxwifEl`、`021159-IpTHCMVp → 021502-F9FSE4iK`、`021853-dQQjcCTV → 021759-4wHS8Dyj`。

## 2026-12-28 第三方清单应用隔离

[复验步骤](DEVELOPMENT.md#隔离第三方清单应用)使用登录版 `debian13-20261228-015828-Yvx806`，桌面功能对应 `0b7483a`，桌面包版本 `4.1.0~preview21+vm20261227175840`。Windows 和 WSL 分别核对摘要。

| 文件 | SHA-256 |
| --- | --- |
| QCOW2 | `6b62c5aaaecba2e42dae1f3cf680598fb39155b591f1de7d2c1534564fe69be3` |
| 桌面包 | `36054af1c71af44ee00cd016d1459bdb57c83866584326953571c874c84cf385` |

在两个独立的 Debian 登录客体里，实际观察了出行备忘在确认前的命名空间及只读挂载，随后核验创建、修改、回读、另存跟进事项和撤销。两次均通过，清理临时盘后基盘摘要不变。软件渲染证据在 `H:\tandem-linux\vm-tests\save-review-login-20261228-020238-4FAfntfP`，VirGL 证据在同目录的 `save-review-login-gpu-20261228-020049-9LQjcSQY`。

WSL 私有管理器另测 v1 和 v2 的挂载标志、显式读取时数据只读、发现时看不到现存应用数据、离线例程修改后读取，以及缺少 Bubblewrap 时仍能使用内置应用。见 `checklist-isolation-20261228-015819-O6j0evy3`。这是运行环境与业务结果的功能验收，仍需审核管理员选择安装的代码。

## 2026-12-28 一句话分屏和固定临时相册

[复验步骤](DEVELOPMENT.md#一句话分屏和固定临时相册)使用下节同一登录构建 `debian13-20261228-014931-iCRXuN`。真实 SDDM 桌面接收中文指令，等待本机 Qwen3 和进程配对。核实两次确认前窗口保持原位，预览包含两张选中照片。执行后「文件」在左、「手记」在右，临时相册可在两张照片之间切换。撤销后原布局恢复，图片摘要未变化。两次临时写入层均已清理。

| 显示路径 | 提交到可点「允许本次」 | 含两次自动点击确认到分屏 | 本地证据目录 |
| --- | ---: | ---: | --- |
| 软件渲染 | 14.14 秒 | 17.42 秒 | `layout-login-20261228-015753-uubhM7gJ` |
| VirGL | 13.76 秒 | 16.97 秒 | `layout-login-gpu-20261228-015632-7yByRR2z` |

每条路径测了一次，计时包括脚本点击间隔、画面采样和界面防误触等待。图形渲染路径不改变本机 Qwen3 的 CPU 推理配置。以上数据不足以比较两种渲染方式的模型性能。

## 2026-12-28 另存跟进清单

[复测步骤](DEVELOPMENT.md#另存跟进清单)使用登录版 `debian13-20261228-014931-iCRXuN`，桌面 `da0af1c`、包 `4.1.0~preview21+vm20261227174944`。Windows 与 WSL 核对了以下摘要。

| 文件 | SHA-256 |
| --- | --- |
| QCOW2 | `25ddc9c6c6cc194f6d269c51a6516afad6b0366e0589c9c1f51b9fe44d823a67` |
| 桌面包 | `bdd4ddf0962f87575ed83ba87a30e43890e0154c8ff30368bf1734a2954b265c` |

真实 SDDM 登录后建立图片文字索引，助手按“出行备忘”匹配第三方应用，依次核对查找、清单和副本。通过应用自己的接口修改一项，确认项目数量未变。再次读取后只勾选该项。预览阶段两边不变。另存产生单独的一条未完成事项，新清单编号独立，未继承第三方应用授权。撤销只改变新清单的归档状态与修改时间，原清单及副本内容和版本均未变。

两轮均通过，临时写入层已清理。软件渲染证据在 `H:\tandem-linux\vm-tests\save-review-login-20261228-015113-MTDcjmKK`，VirGL 证据在同目录下的 `save-review-login-gpu-20261228-015303-DikyS9zK`。另在独立 Sway 明暗主题下验证取消、回退、重选和原手记不变，见 `copy-save-20261228-014921-MTkfVd33`。测试使用预安装的示例应用，未对接在线差旅服务。

## 2026-12-28 在文件中显示

[复测步骤](DEVELOPMENT.md#在文件中显示)使用登录版 `debian13-20261228-013747-3NCm8e`，桌面版本 `4.1.0~preview21+vm20261227173758`。对应桌面 `5657d1d` 的功能，镜像打包后给测试接口增加了定位和选区计数。Windows 与 WSL 分别核实以下 SHA-256。

| 文件 | SHA-256 |
| --- | --- |
| QCOW2 | `d02a47d99781df0f25efc95d0c4e7ea439c0b277d9940a0ffe8c7bcb7655d21b` |
| 桌面包 | `811095c39a89e6c72c7a27144da0f5bc6c6896d4e854d92a97ebab6720c6ec6b` |

软件渲染与 VirGL 均通过单项定位、等待描边消失后按 Delete 文件不变、目录切换、错误参数拒绝和恢复验证。选中、路径输入、任务中心、欢迎页和原生锁屏期间拒绝跳转，解锁后仍在原目录，只有新的请求才生效。测试使用无网卡的隔离客体，远程地址只检查立即拒绝。两轮基盘摘要均未改变。

证据在 `H:\tandem-linux\vm-tests` 的 `files-login-20261228-013921-37TCVr5y`、`files-login-gpu-20261228-014037-aqB0WpXC`。另在独立的 Sway 明暗主题会话中，实际保存和归档 Markdown 后点定位，断言目标文件与目录、空选区、无改名和读图授权，文件编号与修改时间不变。见 `reveal-md-20261228-014035-qkb5tAcj`。

## 2026-12-28 暂停与恢复

[操作与复测](DEVELOPMENT.md#暂停与恢复)使用登录版 `debian13-20261228-012215-bBPHmj`，桌面功能对应 `68f1024`，包版本 `4.1.0~preview21+vm20261227172225`。Windows 和 WSL 核对了以下 SHA-256。

| 文件 | SHA-256 |
| --- | --- |
| QCOW2 | `e026b08e4d022aefe613b0cc1b27db5fc6ee3c50653049b36dc0e105c6e1ceff` |
| 桌面包 | `a9a19690204529b50d0b3fdff4606bd8db2c9cd7ceddf22d5ada998d0bf793f3` |

每轮使用新写入层，退出后核对基盘摘要。证据在 `H:\tandem-linux\vm-tests`。两种渲染模式均检查确认窗、取消后保持运行、实际暂停、屏蔽普通按键、恢复后的同一内核启动编号、无内核睡眠记录、同一桌面与原生锁屏。按正确密码解锁并核对原会话。完整流程使用查看器协议模拟恢复事件，Windows 隐藏 Tk 测试单独检查 F2 和鼠标入口。

| 路径 | 证据目录 |
| --- | --- |
| 软件渲染与 VirGL 查看器 | `pause-login-20261228-013520-lZLv06Pp`、`pause-login-gpu-20261228-013430-UG9ET4Lk` |
| 暂停时关闭并重连 GPU 查看器，不自动恢复 | `pause-login-gpu-20261228-013337-5kzlP9Md` |
| 软件渲染查看器保持连接、关闭后分别从命令行恢复 | `pause-login-20261228-013248-aOsKbgq0`、`pause-login-20261228-013146-N5JiX4ns` |
| VirGL 重新验证开机登录、两次锁屏、注销、再次登录、重连 | `login-gpu-20261228-013610-VNeaifKG` |

首轮重连在服务完成前检查失败。随后在无查看器的命令行复验中确认串口断开会丢失未交付的确认，客体超时。已改为恢复前重新连接专用端口，复验等待客体确认文件与服务结果，不能只看监视器的运行状态。

**范围限制**　此前隔离客体的硬件睡眠测试中，`sleep-login-20261228-011341-WuibFlCs` 记录了内核进入和退出深度睡眠，但恢复后无法获取活动画面。`sleep-login-20261228-011629-4Pj2vr1U` 的浅睡眠恢复后只有 720 × 400 输出。当前镜像明确使用虚拟机暂停。硬件睡眠、断电恢复、长期暂停后的时钟校正仍待验证。

## 2026-12-28 提醒与同名清单

[复测步骤](DEVELOPMENT.md#从提醒继续原任务)使用 `H:\tandem-linux\vm-login\debian13-20261228-010116-KkrEFL`，桌面版本 `4.1.0~preview21+vm20261227170128`。对应桌面 `7a2e5d9` 的功能，镜像构建后为回执标题补了测试控件名。Windows 和 WSL 分别核对了以下摘要。

| 文件 | SHA-256 |
| --- | --- |
| tandem.qcow2 | `07456c41ee6985164f6dfd676b3bfc6655e877aa0add0fab8f9dc0a1fb69081f` |
| tandem-desktop-vm.deb | `176f5f6cef89172ab39cbd92b0ea43a54bbd41e56f13cb687ab999dfa0246fe6` |

以下记录均在 `H:\tandem-linux\vm-tests`。两轮登录虚拟机均已正常关机，临时写入层移除，基盘摘要不变。

| 项目 | 证据目录 |
| --- | --- |
| 软件渲染 | `followup-login-20261228-010626-5Dlm1IfA` |
| VirGL | `followup-login-gpu-20261228-010337-xWz61Ef1` |
| Sway 浅色与深色，原手记与原图、重启、通知与源任务撤销 | `task-delivery-20261228-010238-WhFGFBXT` |

登录版在客体的「图片」目录建索引，先生成一份含两张差旅凭证的清单，输入「2分钟后提醒我继续上次任务」。预览阶段日历无写入，确认后记录第一份清单的任务及应用编号。随后再次保存同名清单。等待实际时钟到期，点击通知横幅，再点「打开清单」。持久化的前台窗口编号属于第一份，两个清单的内容摘要均未变化，通知已读。记录见 `followup-04-review.png`、`followup-07-notification.png` 和 `followup-09-opened.png`。

## 2026-12-28 局部刷新对照

[两轮测试](DEVELOPMENT.md#测量客体局部刷新)均在独立 Debian 13 KVM 写入层使用 SDDM、VirGL 和 1440 × 900 全屏 Foot。旧版 `004123-Ng2Om4` 和新版 `004635-HpwihA` 的日志依次位于 `H:\tandem-linux\vm-tests\refresh-login-gpu-20261228-005604-MF3wjsIx`、`refresh-login-gpu-20261228-005655-r9uACiBm`。每轮 36 次按键全部还原了预期颜色。两次关机后已清理写入层，基盘摘要不变。

| 变化位置 | 旧版字节中位数 | 新版字节中位数 | 旧版耗时中位数 | 新版耗时中位数 |
| --- | ---: | ---: | ---: | ---: |
| 一处 | 1,295 | 1,295 | 18.10 ms | 19.02 ms |
| 同行两端 | 18,064 | 3,129 | 19.67 ms | 20.14 ms |
| 对角两端 | 216,518 | 3,209.5 | 29.83 ms | 22.12 ms |

每格 12 次样本，计入每包 20 字节头。固定负载下，分区编码让两端变化的传输量下降约 83% 和 99%。仅对角组的响应时间中位数有改善。计时止于 WSL 查看器解码后检查三个标记，不含 Windows 绘制与显示器，不能据此推算日常桌面帧率。早期脚本在桌面独占全屏时找不到终端，随后又过早读取了终端的初始 80 × 24 字符尺寸。上述两轮均使用独立工作区并等待全屏尺寸就绪。

[离线测试](graphics/README.md#局部刷新与复验)还覆盖两种格式共 1,248 次无损的编码前还原、窗口缩放、断开重连、按钮失焦释放和通道读取。固定纹理测试中，近邻、密集、五块回退三种情况的传输字节数与旧程序一致。Windows 隐藏 Tk 测试中，1440 × 900 缩放至 1080 × 675 的两处远隔更新，绘制耗时中位数从 14.65 ms 降至 1.79 ms，近邻更新从 0.84 ms 变为 0.89 ms。这部分只测主机端绘制。

## 2026-12-28 本机助手设置日历提醒

[复测步骤](DEVELOPMENT.md#用助手设置和撤销提醒)使用 `H:\tandem-linux\vm-login\debian13-20261228-004635-HpwihA`，桌面对应 `1626e90`，版本 `4.1.0~preview21+vm20261227164647`，包含出行备忘示例与分区发送画面的客体程序。Windows 和 WSL 已核对以下摘要。

| 文件 | SHA-256 |
| --- | --- |
| tandem.qcow2 | `829a5b84a79b214fdb0849b02e7bfc5afadac5df591815399d5960a2d20b3eb1` |
| tandem-desktop-vm.deb | `98ae6628d6dc01f20ec1659804abaaeb67b4be0cb0712813590e93b73c698e11` |

以下记录在 `H:\tandem-linux\vm-tests`。三次均使用 KVM 和临时写入层，关机后已删除写入层并复核基盘。

| 测试 | 证据目录 |
| --- | --- |
| 软件渲染下的提醒 | `reminder-login-20261228-005107-bzIG7MG5` |
| VirGL 下的提醒 | `reminder-login-gpu-20261228-004958-GbAMbdrm` |
| VirGL 登录、锁屏、再次登录、重连 | `login-gpu-20261228-004849-AFHUoZO7` |

两轮提醒测试均输入「明天早上九点提醒我交报销单」，用客体 OCR 核对提案中的明日日期和 09:00。此时仅有日历 ACI 管理器，按 Esc 退出后无写入。再次提案、确认后核对实际日历条目，打开当天日历，注销后重新登录并核对原编号与版本。输入「撤销上次提醒」时仍未改动，确认后只留下编号与版本的撤销回执。见 `reminder-01-proposal.png`、`reminder-04-calendar.png`、`reminder-05-undo.png` 和 `reminder-06-removed.png`。

较早的 `debian13-20261228-004123-Ng2Om4` 在并行测试中有一次软件渲染注销超时（`reminder-login-20261228-004300-VxGG5tm2`），原因未确认。脚本增加关闭日历后的画面检查和超时诊断，旧镜像单独复测 `reminder-login-20261228-004509-bfUTsxA1` 通过。

## 2026-12-28 声音、通知与日历

[复测命令](DEVELOPMENT.md#声音通知与日历)使用 `H:\tandem-linux\vm-login\debian13-20261228-002214-96Btib`，桌面对应 `e0a643f`，安装包版本 `4.1.0~preview21+vm20261227162225`，包含出行备忘示例。Windows 和 WSL 已核对以下摘要。

| 文件 | SHA-256 |
| --- | --- |
| tandem.qcow2 | `8bf9a1ee7533e3ad84f61541e9c0c2f5d5f5a2bdd6859e12c1bd269144c886b3` |
| tandem-desktop-vm.deb | `a811da75dc4420735821e6b44366389fc15e328c2d87197d186dab7343a74914` |

日志与截图在 `H:\tandem-linux\vm-tests`。以下各次运行都从登录页开始，结束后关机、清理临时写入层并复查基盘。

| 项目 | 软件渲染 | VirGL |
| --- | --- | --- |
| 音频输出 | `audio-login-20261228-002441-u2vPPWg2` | `audio-login-gpu-20261228-002551-55YtMFrG` |
| 应用通知 | `notices-login-20261228-002351-pxivZ7Lz` | `notices-login-gpu-20261228-002656-kUv3nDLw` |
| 日历 | `calendar-login-20261228-002551-DQAoxIKv` | `calendar-login-gpu-20261228-002441-mtsZoly9` |
| 锁屏、注销、再次登录 | `login-20261228-002656-Xij9HOvc` | `login-gpu-20261228-003003-K9ml1fkt` |

- 音频在虚拟 HDA 和临时输出之间往返切换，移除当前输出后回退。每次比对 `wpctl`、`pactl` 与新建静音音频流的实际输出，未测试物理声卡或蓝牙耳机。
- 通知应用通过 D-Bus 收到指定按钮、默认动作、同编号替换后的新动作及关闭原因。过期时只收到关闭信号。
- 日历在次月勾选和删除待发事项，在当前分钟添加提醒。到点后核对通知中心和本地状态，再添加普通事项后仍只有一次通知。未来事项的到期取消另用离屏时钟测试。
- GPU 首轮解锁后未及时捕获设置窗口。改为等待系统解除锁定并确认窗口已显示，再执行后续步骤。复测通过两次锁屏、明暗切换、注销、再次登录与查看器重连。

## 2026-12-28 出行备忘与只读副本核对

[复测命令](DEVELOPMENT.md#出行备忘与副本核对)使用 `H:\tandem-linux\vm-login\debian13-20261228-001710-eL7EGW`。桌面来自 `c24054b`，内置 ACI 与独立仓库 `346afcb` 的文件树一致。包版本为 `4.1.0~preview21+vm20261227161720`。Windows 与 WSL 分别核对了以下摘要。

| 文件 | SHA-256 |
| --- | --- |
| tandem.qcow2 | `18262d4b76c3d8208e40b10bb3e82a51b626bd272910ba67f51c22f7c7ba912d` |
| tandem-desktop-vm.deb | `49ecb03c04ef770493e17ae76c18879d6d843b05860e0319ae233e621bbdb9f7` |

证据在 `H:\tandem-linux\vm-tests` 下。软件渲染版目录为 `review-login-20261228-001901-rhGFvvsV`，VirGL 版目录为 `review-login-gpu-20261228-002030-WigOafab`。均从 SDDM 启动，以临时账号密码登录，同一用户会话完成以下操作。

1. 在「图片」建立图片文字索引，输入「把差旅报销截图交给出行备忘」。核对方案应用编号、目录授权与保存页的应用名称。保存前没有任务记录。
2. 确认保存原清单后，逐项核对交通和住宿两张凭证。进入「核对应用」时，应用还未创建副本。确认创建后，初版两项与原清单一致，未生成手记、本机待办或 Markdown。
3. 首次点击「核对副本」后检查存储内容未变。用示例应用编辑首项为「补交住宿明细」，版本从 1 增至 2，数量仍为两项。再次核对，在 `review-11-differences.png` 可看到差异。关闭后复查原清单和应用副本，两边均与核对前一致。
4. 两次运行均已关闭客体、清除临时写入层并复查基盘摘要。测试限于受信任的本机示例和合成凭证，未接入外部企业报销系统。

## 2026-12-28 文件管理器与真实网络共享

[复测命令](DEVELOPMENT.md#网络共享)使用登录版基盘 `H:\tandem-linux\vm-login\debian13-20261227-235616-eMeerK`，文件管理器对应桌面 `bdd37a6`，包版本 `4.1.0~preview21+vm20261227155624`。采用 GVFS 1.57.2、FUSE 3.17.2、OpenSSH 10.0p1 及 Samba 4.22.11。Windows 和 WSL 分别核对以下摘要。

| 文件 | SHA-256 |
| --- | --- |
| tandem.qcow2 | `5e13fab4682facd105b84954507f0d69083df4b627b8bbb229dc5aca890b4d08` |
| tandem-desktop-vm.deb | `4f39d714209133d6b89bd0fbdd7016bdf8e9228284a45d500a6210fd5507d4e3` |

每次在新建写入层中登录。日志与屏幕截图位于 `H:\tandem-linux\vm-tests` 下列目录。

| 服务 | 软件渲染 | VirGL |
| --- | --- | --- |
| SMB 访客 | `smb-login-20261227-235747-vTgNjqRf` | `smb-login-gpu-20261227-235747-2wjaIfIL` |
| SFTP | `sftp-login-20261227-235922-KsfXTgmV` | `sftp-login-gpu-20261227-235922-zClJ3jwL` |
| USB 单卷与多分区 | `usb-multi-login-20261228-000046-hUBUhf8l` | `usb-multi-login-gpu-20261228-000046-U0OnVeT8` |

- SMB 服务器允许访客访问。GIO 默认会询问用户身份，文件窗口增加了显式访客入口。初测上传时，GVFS 上额外设置临时目录权限返回不支持。改用创建时指定权限后，上传和禁止覆盖的改名操作均通过。
- SFTP 通过预置的临时公钥与非默认端口连接。两种协议都由普通用户通过文件窗口打开，共享路径确认为 `fuse.gvfsd-fuse`。见 `share-01-address.png`、`share-01-opened.png`、`share-02-preview.png`。
- 从服务器下载 `README.TXT`，再上传至 `Upload`，服务端逐字节核对原文。本地改动后再次粘贴，远端文件未变，目录内没有临时文件。见 `share-06-uploaded.png` 和 `share-07-conflict.png`。
- 在界面确认卸载后，用 Ctrl+L 重新连接。在同一用户会话通过 GIO 卸载后，文件窗口自动返回个人文件。见 `share-09-unmounted.png` 至 `share-11-disconnected.png`。
- 两种渲染模式另跑同名换盘、占用、FAT16 到 exFAT 复制与重插。全部六轮通过锁定、解锁、注销、再次登录、清理与基盘校验。GPU 组还通过显示重连。

测试服务器只在无网卡客体内监听回环地址。未测试外部局域网、断网恢复、Windows 域账号、交互认证或物理 USB 设备。

## 2026-12-27 按版本启动登录镜像

在 Windows 使用 `.\login.ps1 gpu build debian13-20261227-232001-hvGilc start`，单独创建 `run-20261227-233431-cuXKrk`。这一构建早于独立摘要记录，已根据下节验收摘要重新核对基盘，并在 WSL 本机登记。

- Windows 查看器通道收到带账号和密码提示的 1440 × 900 登录帧。F1 通过会话路径定位到该构建号，未读取密码。检查确认 SDDM 与 Sway 使用 `/dev/dri/renderD128`，VirGL 报告 D3D12 与 GTX 1660 SUPER。
- 关闭独立测试虚拟机，再通过 WSL 的 `login.sh gpu build` 和同一构建号执行 `open`。原写入层和显卡检查均通过。最后只关闭此次测试会话，普通登录版、集成预览版、新版体验窗口仍在运行。
- WSL 普通用户运行 `python3 -IB tests/test-login-build.py` 和 `python3 -IB tests/test-sessions.py`，检查两种渲染模式的版本隔离、错误记录、基盘不符和只读状态报告。Windows 图形模块 14 项单测通过。指定版本的软件渲染入口仅做脚本和临时磁盘验证。

## 2026-12-27 文件管理器与 USB 移动卷

[复测命令](DEVELOPMENT.md#移动设备)使用 `H:\tandem-linux\vm-login\debian13-20261227-232001-hvGilc`，对应桌面 `e03cee7`，包版本 `4.1.0~preview21+vm20261227152010`。UDisks2 为 `2.10.1-12.1+deb13u2`。内核启动时使用 `noresume`，避免构建环境的交换盘信息被当作本机休眠设备。Windows 和 WSL 分别校验以下文件。另核对 97 个桌面和 SDK 文件、两个索引单元、10 个登录文件和三个 GPU 服务文件。

| 文件 | SHA-256 |
| --- | --- |
| tandem.qcow2 | `9081c29c28bde873e5c05fddcdc46337467ac0f1aa403ffcfa66712df74c5b62` |
| tandem-desktop-vm.deb | `1efce8546952c317787655bb321bd59ab54b9f2b022e0b581aae2b342e5c2543` |

证据在 `H:\tandem-linux\vm-tests` 下的 `usb-login-20261227-232529-uX6SW9W1` 和 `usb-login-gpu-20261227-232529-JpO1HURW`。两轮均使用临时写入层、真实 SDDM 登录和桌面普通用户权限。测试通过 QEMU 动态接入并移除 USB 存储，宿主只创建普通文件。挂载与卸载由桌面调用客体的 UDisks2，未连接实体磁盘。

- 打开文件窗口后插入第一卷，无需手动刷新。两个 FAT16 卷共用 `TANDEM_USB` 标签、USB 序列号和 `/dev/sda` 路径。确认框打开时将卷 ID 从 `5441-0001` 更换为 `5441-0002`，原按钮失效，点击未挂载。见 `usb-02-confirm.png` 和 `usb-03-replaced.png`。
- 重新选中并确认后进入 `/media/tandem/TANDEM_USB`，核实第二卷的文件并从文件窗口创建 `usbtest` 文件夹。另一普通进程占用该目录时，卸载失败并保留挂载，见 `usb-07-busy.png`。释放占用后重试成功，文件窗口返回个人文件。断开设备后复查 FAT 文件系统、卷标、两个原始文件和新增目录。
- 两版均继续通过主题调整、日期与时间、两种锁定、解锁、注销和再次登录。GPU 版还确认三次清屏、关闭和重新连接。两轮均确认关机、清理临时写入层和基盘摘要不变。

随后在同一基盘复测双分区。结果保存在 `usb-multi-login-20261227-233115-Arx3ixNv` 和 `usb-multi-login-gpu-20261227-233115-wcU75Jjj`。

- 文件窗口识别同一 USB 设备的 FAT16 与 exFAT 分区。普通用户分别确认挂载，用 Ctrl+C 和 Ctrl+V 复制 `README.TXT`，两份文件逐字节相同。见 `usb-10-partitions.png`、`usb-13-copied.png`。
- 卸载 FAT16 后，仍可在 exFAT 上创建 `exfattest`。卸载并重新插入，仅挂载 exFAT，22 字节原文和文件夹均保留。见 `usb-15-independent.png`、`usb-18-persisted.png`。断开后检查 MBR、两个卷标和文件系统均通过。
- 两组均继续通过锁定、解锁、注销、再次登录和关机清理，基盘摘要不变。GPU 组使用 VirGL 与 D3D12，显示为 GeForce GTX 1660 SUPER，查看器断开后能重新连接。

以上为 QEMU 虚拟 USB 存储验证。物理 U 盘、SMB 和 SFTP 另需测试。核对状态与执行外部命令之间仍有时间间隔。

## 2026-12-27 GPU 开机登录版

[启动与复验](DEVELOPMENT.md#独立登录版)使用 `H:\tandem-linux\vm-login\debian13-20261227-230730-KkofoU`，桌面包 `4.1.0~preview21+vm20261227150741`。Windows 与 WSL 均核对了基盘和安装包。另比对 97 个桌面与 SDK 文件、两个索引单元、10 个登录文件和三个 GPU 显示服务文件。

| 文件 | SHA-256 |
| --- | --- |
| tandem.qcow2 | `706bb9dee1f85e413bf9d6fe1ad83c50c01c00986c010f8f9c1bc76d9a5d9987` |
| tandem-desktop-vm.deb | `bb3617e97a788ecb33d0b238555f7c584db144668ea4d0d5bc910c0734be95c7` |

登录页与用户桌面分别在两个 Wayland 会话内运行。两次登录前后，Sway、SDDM Qt 6 登录进程和 tandem-os 桌面进程都打开了 `/dev/dri/renderD128`。Qt 的 OpenGL 探测结果为 `virgl (D3D12 (NVIDIA GeForce GTX 1660 SUPER))`，使用 Mesa 25.0.7。这验证了本机图形渲染路径。视频编码、传输、窗口缩放仍有开销，未测物理屏幕帧率或模型推理加速。

测试记录位于 `H:\tandem-linux\vm-tests`。每轮先核对基盘，创建临时写入层，结束后确认虚拟机关机、写入层清理和基盘摘要不变。GPU 测试通过查看器实际使用的二进制视频流取图，鼠标键盘也经同一查看器进程发送。

- `login-gpu-20261227-230953-jSOte40y` 通过登录、明暗切换、Caps Lock 提示、手动和 logind 两种锁定、错误密码重试、解锁、注销及二次登录。连接收到 189 次更新，跨会话清屏三次。关闭后采集进程退出，重新连接回到同一桌面，见 `16-reconnected.png`。
- `login-gpu-20261227-231112-4mXR0UTm` 另等到旧用户的 systemd 服务管理器完全退出，再次登录成功。连接收到 228 次更新和三次清屏。两次实测均确认采集进程只以当前会话账户运行，未持有额外的有效权限。更新次数包含局部补丁，不能用于推算帧率。
- `login-20261227-230953-CI8Knx5y` 通过同一基盘的软件渲染回归，使用 QMP 取图。
- Windows 另以 `.\login.ps1 gpu start` 无窗口启动，从本机查看器通道读到 1440 × 900 的 SDDM 登录表单。F1 帮助匹配新会话的基盘，未读取密码。通过 `.\login.ps1 gpu check` 后正常关机，保留独立写入层。

修正前曾遇到注销后新会话已启动，查看器没有画面的情况。日志显示服务切换账户时无权结束自己的普通用户子进程。修订版让系统服务负责清理子进程，普通用户无法写显示或管理端口。读取局部更新时改用无预读的完整帧读取，避免小更新滞留。

## 2026-12-27 独立开机登录版

[启动和构建方法](DEVELOPMENT.md#独立登录版)。两个镜像分别位于 `H:\tandem-linux\vm-login` 下。使用 SDDM `0.21.0+git20250502.4fe234b-2`、Qt 6、Wayland 和系统 PAM。QEMU 配置为 4 个虚拟 CPU、3 GiB 内存、KVM 和 virtio-vga。登录页和桌面均使用软件渲染。

| 目录及桌面包版本 | tandem.qcow2 SHA-256 | tandem-desktop-vm.deb SHA-256 |
| --- | --- | --- |
| `debian13-20261227-223908-RI5HGC`，`4.1.0~preview21+vm20261227143916` | `07d4c1a14363a6614daab1db96432b05009d3f19bb940b33321f82e003299c9c` | `6054055b72cdf6f4c69f9e66b2f93acc257bbb216f30c4d5f0ae0a6f669660a2` |
| `debian13-20261227-225115-oPz7nE`，`4.1.0~preview21+vm20261227145124` | `a401362e6be18a692de3672e98717ad5c4ab9e53694f70fe1cf32777b212e52d` | `1735d141a5b41c849943cf7eda3038e47bd358171775bd1a88375ba9e05ff0b5` |

首次打开的窗口使用第一行镜像。已测试无窗口启动、登录前检查、正常关机、恢复原盘和 Windows 查看器接入。登录前即可读取 1440 × 900 画面，F1 按该会话的基盘定位本机密码帮助。后续构建没有替换这个会话，也没有改动另外两版的用户磁盘。第二行对应桌面提交 `c0cec43`，已在 Windows 和 WSL 核对镜像和安装包，另对照了 97 个桌面和 SDK 文件、两个索引单元和 10 个登录相关文件。

以下测试位于 `H:\tandem-linux\vm-tests`。每次从独立写入层启动，只在临时客体内设置测试密码。测试结束确认虚拟机关机、临时写入层删除、基盘 SHA-256 未变。

- `login-20261227-224035-o8dijGSq` 验证首版登录、锁定、注销和再次登录。补测时发现 Wayland 登录页的大小写状态没有更新，桌面锁屏的提示正常。
- `login-20261227-225239-GL1yLZKA` 验证修订版。登录前只有 SDDM 的 Wayland 座席，没有用户桌面或索引进程。明暗外观切换成功。若键盘后端未上报状态变化，按 Caps Lock 会显示「请注意大小写」，再按一次恢复。见 `a-greeter.png`、`a-appearance.png` 和 `a-caps.png`。
- 两次登录均检查用户座席、Fcitx 5、PipeWire、NetworkManager 与用户索引服务。未验证外网连通性或物理音频输出。快捷键与 logind 锁定后均验证密码解锁并保留原会话。锁屏输入检查包括掩码、退格、清空、大写提示和输错重试。注销后回到登录页，重新登录创建新会话并保留深色外观，见 `b-greeter.png` 和 `15-returned.png`。
- `lock-20261227-224638-my50wTZW` 在原自动登录预览版复验锁定与解锁，两种方式都通过。

## 2026-12-27 按画面查找照片

[双模型预览版](DEVELOPMENT.md#后台索引与中文语义检索)在 `H:\tandem-linux\vm-preview\debian13-20261227-222559-dqhDA2`，版本 `4.1.0~preview21+vm20261227142657`，对应桌面提交 `b18c0d0`。WSL 与 Windows 均已核对镜像及安装包，另核对了 97 个桌面及 SDK 文件、两个 systemd 用户单元与图文模型目录。模型、运行库和服务设置放在基盘内。此次为本机测试，未发布权重。

| 文件 | SHA-256 |
| --- | --- |
| tandem.qcow2 | `6280249be749178a0c9b9a918fec9c02b3beafe468ad33f3f068358e42d98129` |
| tandem-desktop-vm.deb | `f004c458c92c169afd39d94bd1973a66a46657b2bc950792ef70914c4e9aaec7` |
| [Chinese-CLIP 原始量化图](https://huggingface.co/Xenova/chinese-clip-vit-base-patch16/blob/f26904860903e70e050b8f48255e5f48401816e9/onnx/model_quantized.onnx) | `a2c2849329eafb24100acec5a9421a39f8cb445296444c5c98855b69e5e7a751` |
| image/text.onnx | `f8d1a136215f8d36c38d944f48f4f7a7a195e9e9a00609c5b64ffe9d90cab072` |
| image/vision.onnx | `d8d6eb8144cc51ea5c0189c1077e33e86e0447c5d27e019ff3b5bf9fae3851ad` |

联合模型拆分后，对 3、12、52 个词元的输入分别比较两路 512 维向量，六组最大绝对误差均为 0。另校验词表中的汉字编号，避免 Unicode 分行改变词元编号。构建的 ONNX 探测日志仍有算子重复注册信息，三路实际编码均通过。编码器在 CPU 上运行。

以下目录位于 `H:\tandem-linux\vm-tests`。每轮使用独立写入层，未操作已打开的体验窗口。

- `index-20261227-222838-FXSSVeUX` 使用 [scikit-image 0.25.2](https://pypi.org/project/scikit-image/0.25.2/) 中的七张实拍照片与基盘三张合成截图。只向临时客体复制编号文件，未在索引目录放置原名和问题。确认目录前没有缓存数据库，重启索引后读到十条视觉向量、零条 OCR 向量，图片正文均为空。七条固定描述和七个补充短词分别全部首位命中，两条无关查询都未返回图片。详见 `photos.json`。首轮草地描述被相似度下限过滤，调整文字端的图像描述格式后重测。该组用于回归，不能据此推断大相册准确率。
- 同轮用 **Ctrl+K** 检查结果 `02.png` 的缩略图，见 `05a-semantic-search.png`。任务中心标出「画面可能相关」，初始选中数为零，按空格后允许预览，见 `06a-unselected.png` 和 `07-results.png`。清除确认期间断线重连，旧确认失效。再次清除后没有结果，原图摘要未变。
- `index-20261227-222838-OkfOuXKR` 开启图片文字，三条截图和六条文稿改写全部首位命中。重启恢复、服务断开、授权撤销和原文件校验通过。
- `lock-20261227-223008-ett2oG8A` 验证密码框、掩码、退格、清空、大小写提示、输错重试、深色外观、手动锁定及 logind 锁定。两次验证均回到原会话。
- `goal-image-20261227-223004-0aBsz1FX` 在 VirGL、D3D12 和 NVIDIA GeForce GTX 1660 SUPER 渲染的桌面输入「把差旅报销截图保存为 Markdown 清单」，复核目标应用、读取范围、两张凭证和写入路径后保存。文件内容与批准的两项一致，未写入待办数据库。

## 2026-12-27 后台索引与中文语义检索

[带文本模型的镜像](DEVELOPMENT.md#后台索引与中文语义检索)位于 `H:\tandem-linux\vm-preview\debian13-20261227-215722-fGNhnz`。桌面版本为 `4.1.0~preview21+vm20261227135730`。Windows、WSL 分别校验磁盘和安装包，另核对 97 个桌面及 SDK 文件、两份 systemd 用户单元。测试用独立写入层，默认关闭网卡。

| 文件 | SHA-256 |
| --- | --- |
| tandem.qcow2 | `5485a13753c23f1445f216e9abbcfc896a9751178c38ef27b1455f9e5cc6067a` |
| tandem-desktop-vm.deb | `c28149a22072054d317c82d60c29d9a7b431da3a2866d1761fd2552b39a59176` |
| semantic/text/model.onnx | `15b717c382bcb518ba457b93ea6850ede7f4f1cd8937454aa06972366cd19bcc` |

验收输出放在 `H:\tandem-linux\vm-tests`。索引测试目录为 `index-20261227-215848-6G9fBb1c`，锁屏测试目录为 `lock-20261227-215859-NEediILy`。

- 首次启动时 `tandem-indexd.socket` 仅允许客体用户读写。桌面连接服务，服务独立持有索引锁。确认「图片」目录之前没有缓存数据库。确认后识别三张合成截图，重启索引进程后检查到相同的授权和三条文字向量，桌面进程保持不变。
- 在临时虚拟机中，用三条改写问题查询三张截图，三次首项均为目标图片，命中原因均为「图片文字语义」。在同一授权范围临时生成六份文稿，等待自动检测和索引，六条改写问题的首项均为相应文稿。文件删除后对应向量也被移除。具体问法见 `semantic.json`。样本很少，仅作回归验证。
- 用 **Ctrl+K** 搜「几时开会商量技术开发安排」，`05a-semantic-search.png` 显示 `会议通知.png`。第一次点击「清除索引」后中断服务与套接字，重连后需要再次发起清除。完成两步确认后，缓存和授权均移除，三张原图摘要不变。再次搜索见 `11-search-after-clear.png`。
- 在同版基盘上，手动锁屏、密码框输入和重试、系统锁定、深色外观及两次解锁回原会话均通过。试验用临时密码不写入截图或日志。
- `services-wslg-20261227-220028-6iYGzcYe` 显示实际渲染器为 virgl、D3D12 和 NVIDIA GeForce GTX 1660 SUPER。通过 WSLg 发送数字静音时检出该进程的播放流，无麦克风采集。
- `goal-image-20261227-220006-qJBSIfRq` 通过本机助手查找报销截图，按指定应用审批并保存两条未完成项。已校验 Markdown 文件的内容及摘要，默认待办数据库未创建。

上一轮候选盘 `debian13-20261227-214818-KsLuv4` 的 `handoff-image-20261227-215319-P2ahakZ4` 验证了取消待办写入、正常关机再开机、找回原回执、单独批准一次创建、重新打开和归档。原始手记、清单和样图保持不变。最终镜像又调整了全局搜索等待和断线状态，重测了语义搜索和指定 Markdown 的流程。

ONNX Runtime 构建检查输出了重复注册算子的诊断，留存于成品目录的 `semantic-probe.log`。受限用户实际生成的向量为 512 维，归一化与上述检索结果均已核对。本版未安装图文模型，未验证普通实拍照片的内容搜索。

## 2026-12-27 音频、网络和电源服务

[系统服务预览版](DEVELOPMENT.md#系统服务)基盘位于 `H:\tandem-linux\vm-preview\debian13-20261227-213107-Iz2qgh`。桌面版本为 `4.1.0~preview21+vm20261227133116`。Windows 端复核了两个产物的摘要，并比对了 97 个桌面 QML、工具和 SDK 文件。

| 文件 | SHA-256 |
| --- | --- |
| tandem.qcow2 | `cd425cc02dc49c1f602ab28fb7aab2250dd9e8c8417361c691ead1b0ae71c475` |
| tandem-desktop-vm.deb | `83f35b883a9d45cf3e601970e84778f73a9fb095661b74e033ced144fda95e77` |

下表的目录在 `H:\tandem-linux\vm-tests`。每项从同一个基盘独立启动，均保留原先正在使用的桌面。

| 验收目录 | 实测结果 |
| --- | --- |
| `services-none-20261227-213846-xkRvY95c` | 无网卡、无默认路由。设置未显示有线网络。控制中心将音量从 61% 调至 38%，静音后取消，能跟随外部调节到 72%。 |
| `services-isolated-20261227-213846-UVIbPUf5` | NetworkManager 通过 DHCP 为 enp0s1 取得 10.0.2.15/24，设置显示链路已连接。无 IPv4 或 IPv6 默认路由。 |
| `services-wslg-20261227-213729-3gDSG2jY` | Wayland 渲染器为 virgl、D3D12、NVIDIA GeForce GTX 1660 SUPER。HDA 输出自动连接 WSLg。发送 4 秒数字静音，按 QEMU 进程号查到活动播放流，无录音流。没有在宿主扬声器上试听。 |
| `lock-20261227-213542-vtsm6wQf` | 亮色手动锁屏和深色 logind 锁屏均回到原会话。密码框、掩码、退格、清空、大写提示和错误重试通过。 |
| `goal-image-20261227-213525-ZmEce2j7` | 指定 Markdown 应用，复核报销图片和清单后确认写入两项。校验了文件内容，没有写入默认待办库。 |

前两项通过 PipeWire、WirePlumber 和虚拟 HDA 将 997 Hz 测试信号送到临时 WAV。隔离网卡模式下，50% 音量、静音、85% 音量对应的最大 100 毫秒 RMS 分别为 7980.3、0.0、9789.0。保留了 `pcm.tsv`、截图和摘要，测试音未送到宿主扬声器。RealtimeKit 正常响应。控制中心和设置界面见 `02-slider.png`、`05-devices.png`、`06-audio-power.png`。

BlueZ 和 wpa_supplicant 已启动。虚拟机没有无线网卡、蓝牙适配器和电池，UPower 返回未使用电池供电。时区为 `Asia/Shanghai`，网络校时已启用，离线时未同步。实体设备的无线联网、蓝牙配对、电池充放电和联网同步尚待验证。

## 2026-12-27 锁屏、系统时间与 Windows 查看器

[集成预览版](DEVELOPMENT.md#锁屏与系统时间)使用 `H:\tandem-linux\vm-preview\debian13-20261227-210428-Cvxowu\tandem.qcow2`，桌面版本 `4.1.0~preview21+vm20261227130435`。锁屏基于 [Debian 13 的 swaylock 源码](https://packages.debian.org/source/trixie/swaylock)编译，使用系统 PAM。打包时同时检查绘图源码、构建脚本、程序、许可证和动态库。

| 文件 | SHA-256 |
| --- | --- |
| tandem.qcow2 | `bdfae9f89e6f35fba8b86224d2d7b582a664d91915ab2087873efe3732606961` |
| tandem-desktop-vm.deb | `bfc2598ef5dd0039e1c9448ce18eb00b807cd7a70eb4f83bbb98bd51442c75a4` |

以下目录位于 `H:\tandem-linux\vm-tests`。

| 测试目录 | 已验证内容 |
| --- | --- |
| `lock-20261227-210927-jbMNn4pb` | KVM，`tests/lab-lock.sh`。Ctrl+Alt+L 锁定，输入圆点、退格、Esc、大小写提示、验证中和错误重试。通过正常验证解锁后，原有桌面和合成器进程保持不变。通过设置切换深色外观，查看系统时间，再由 logind 请求锁定并重新解锁。见 `01-lock.png`、`08-retry.png`、`12-date.png`、`13-logind-lock.png`、`14-logind-unlocked.png` |
| `display-20261227-210933-4E7utfpa` | KVM 和 VirGL，经 D3D12 使用 GTX 1660 SUPER。独立 Windows 隐藏 Tk 窗口通过正常显示通道核对 JPEG 合成和实际绘制结果。见 `02-gpu-lock.png`、`03-gpu-entry.png`、`04-gpu-reset.png` |

一次性测试密码仅在临时写入层生效。两台测试机均已关机，第一台清理了临时盘并重新核对基盘 SHA-256，第二台写入层通过磁盘检查。系统总线返回 `Timezone=Asia/Shanghai`，`CanNTP`、`NTP` 和 `NTPSynchronized` 均为假，和设置页一致。已通过 logind 触发与空闲锁定共用的入口，未测试等待五分钟、实际睡眠唤醒、联网校时或物理多屏。

在 Windows 隐藏窗口用 `graphics/test_pacing.py` 重放 `goal-image-20261227-204713-HXkYzE90/10-markdown-review.png`。下表为连续绘制起点的间隔中位数，单位是毫秒，每种条件采集 30 个间隔。测量包含 Tk 调度和绘制，不含虚拟机响应、传输、解码或显示器扫描。

| 尺寸与刷新范围 | 固定等待 | 扣除绘制耗时 |
| --- | ---: | ---: |
| 1440 × 900 整屏 | 31.23 | 11.62 |
| 1080 × 675 整屏 | 31.11 | 13.86 |
| 1440 × 900 局部 | 15.49 | 15.41 |
| 1080 × 675 局部 | 15.60 | 15.51 |

另对比本地输入队列与版本 `a62aae8`。单独按键的合批等待中位数从 3.49 毫秒降至 0.01 毫秒以内。纯指针移动仍保留一次短等待，本次从 3.34 毫秒变为 3.32 毫秒。此数据不含客体对输入的处理。

## 2026-12-27 在助手中指定清单应用

[集成预览版](DEVELOPMENT.md#先看方案)使用 `H:\tandem-linux\vm-preview\debian13-20261227-204609-I9ioiK\tandem.qcow2`，桌面版本 `4.1.0~preview21+vm20261227124619`。Windows 校验了镜像、安装包和工作区内 97 份 QML、脚本及 Python SDK 文件。两个独立写入层均以 KVM 启动，客体报告 `virgl (D3D12 (NVIDIA GeForce GTX 1660 SUPER))`。测试正常关机，写入层通过磁盘检查。

| 文件 | SHA-256 |
| --- | --- |
| tandem.qcow2 | `11696fb041c7a8f9d5fe43d2d916d7e574357bbf8fbe77b7d6c5fa675bf1e332` |
| tandem-desktop-vm.deb | `37f4e8cc2c38d3f2ca228df53e52dc9d87c662990056271146e1a3b9f88af1ce` |

在助手输入「把差旅报销截图保存为 Markdown 清单」。测试用 OCR 核对了方案、读取授权和保存预览上的目标。只允许检索 `/home/tandem/Pictures`。保存本地清单后，检查回执里的应用编号 `org.tandem.Markdown` 和应用绑定摘要。核对页显示输出路径和交通、住宿两项，确认前没有 Markdown 文件。确认后将客体文件与根据已批准清单独立生成的内容逐字节比较。整个过程没有创建手记或默认待办数据库。

证据位于 `H:\tandem-linux\vm-tests` 下的两个目录。

| 测试目录 | 证据 |
| --- | --- |
| `goal-image-20261227-204713-HXkYzE90` | `04-goal-plan.png`、`04-read-approval.png`、`06-save-review.png`、`07-saved.png`、`10-markdown-review.png`、`11-markdown-created.png`、`checklist.md` |
| `handoff-image-20261227-204914-feV29JmP` | 原本机待办流程取消、冷启动、继续上次任务、创建一份副本、重开并归档。回执不变，版本由 1 变为 2，原手记、清单和图片保持不变 |

客体输出 `/home/tandem/Documents/Tandem/049b56bf-76f4-42bb-ae59-8f98d736e451.md`，SHA-256 为 `2f5460acc870aac8fbbef9a863365ae9fe2ef71a57b46899cf3598f18ed18058`。

另在 WSL 的隔离 Wayland 桌面用临时注册目录验证开发者示例「出行备忘」。浅色和深色主题均能按名称找到 `net.example.Travel`、核对后写入两项、重启桌面后按同一回执恢复并归档副本。该应用未预装到上述镜像。第三方应用仍需管理员安装可信软件包，支持范围限于 `tandem.checklist.v1`。

## 2026-12-27 从桌面选择清单应用

[集成预览版](DEVELOPMENT.md#先看方案)使用 `H:\tandem-linux\vm-preview\debian13-20261227-203558-doLNw1\tandem.qcow2`，桌面版本 `4.1.0~preview21+vm20261227123609`。Windows 复核 96 份 QML、工具和 SDK 文件与工作区相符。镜像内的 Debian 13、KVM 和 VirGL 使用 GTX 1660 SUPER，桌面分辨率 1440 × 900。

| 文件 | SHA-256 |
| --- | --- |
| tandem.qcow2 | `7b27bfeb1ceb90b3449b810a77541e02e2a4238808a148a89f7ef63d8177f573` |
| tandem-desktop-vm.deb | `0b137065ae723950ae6ba434ee6c257658dbddbbe6a5cf65c5d4fa2c39d78a38` |

在独立的 `goal-image` 写入层输入「把差旅报销截图加入本机待办」，复核计划、授权图片目录、检查交通和住宿两项并保存一份清单。到待办核对页后改选 Markdown，确认前检查没有生成文件。确认后按原清单编号、标题和未完成项独立构造预期内容，与客体内的 Markdown 逐字节比对。本机待办始终为零行，未创建手记。证据根目录为 `H:\tandem-linux\vm-tests`。

| 测试目录 | 证据 |
| --- | --- |
| `goal-image-20261227-203058-HMVl2Utt` | 首次完整执行，见 `09-app-chooser.png`、`10-markdown-review.png`、`11-markdown-created.png`、`checklist.md` |
| `handoff-image-20261227-203254-KfTSM9IA` | 原待办流程取消、冷启动、「继续上次任务」、只创建一份副本、重新打开并归档。回执相同，版本由 1 变为 2，原手记、清单和示例图片不变 |

以上两个写入层使用 `debian13-20261227-202934-YZEwb5`，基盘摘要 `3ef2056341b67406aec6d602a2e0679abf73c846f1b61f07b6ff37495c95239f`。最终版的桌面文件清单与此版相比仅 `qml/InboxSheet.qml` 不同，修改了路径字号与换行方式。

最终版复测见 `goal-image-20261227-203706-cnJwhkkt`。复核页在一行内完整显示文件名和扩展名，确认后生成 `60331c05-cac5-4424-94d2-ca499bbed177.md`，摘要为 `2f5460acc870aac8fbbef9a863365ae9fe2ef71a57b46899cf3598f18ed18058`，与上一轮的内容相同。测试正常关机，写入层通过磁盘检查。

最早的试验发现，检测到用户改动后若立即恢复原文，客体文件时间戳可能未变化。修复后应用在已有私有回执里记住已观察到的接管状态。客体运行了 11 项 Markdown 测试，覆盖同一时刻的修改与还原、并发创建、归档目标被占用及中断恢复。WSL 另用私有 ACI 管理器和临时目录验证第三方包登记、错误声明、升级后拒绝旧确认、重启读回与撤销。未将第三方示例预装进镜像。

### 查看器负载

在 Windows 上运行 `.\gpu.ps1 load`，一次空闲采样见到六个已知的 QEMU 会话。集成预览版约占单个逻辑核心的 3%，常驻内存 1150 MiB。WSL 已用交换空间 1376 MiB，采样期内换入与换出速度均为零。NVIDIA 报告整卡占用 1%。这些值不能代表交互高峰。

以首次完整执行的 `10-markdown-review.png` 作为输入运行 `python -B graphics/test_paint.py --benchmark`，Windows 隐藏窗口比较同一份画面的更新开销。下表是复用图像的中位数，仅计算查看器绘制，不含客体渲染、图像传输、解码、桌面合成和显示器刷新。

| 窗口尺寸 | 整幅更新 | 160 × 64 局部更新 |
| --- | ---: | ---: |
| 1440 × 900 | 11.28 毫秒 | 0.80 毫秒 |
| 1080 × 675 | 17.55 毫秒 | 1.79 毫秒 |

## 2026-12-27 先看方案

使用[两组复验命令](DEVELOPMENT.md#先看方案)从 `H:\tandem-linux\vm-preview\debian13-20261227-200942-TNBt97\tandem.qcow2` 创建独立写入层。桌面包为 `4.1.0~preview21+vm20261227120952`。Windows 和 WSL 核对基盘的 SHA-256 为 `c5f7eccb16d204ba8379f1c649da0fb55644e8a35aa95835bc64fe58f1ea7305`，桌面包的 SHA-256 为 `07b81e6062c5d7c7c9bda20981a99fb40be0539ef89bdb852461124e6ec41c81`。92 份 QML、脚本和 SDK 文件与工作区匹配。客体直接启动镜像里的桌面，使用 2560 MiB 内存、KVM 和 GTX 1660 SUPER 的 VirGL 渲染器。

在本机助手中输入「把差旅报销截图加入本机待办」。测试从输入框读回原句，按 Enter 后截图，检查方案页和后续页面的按钮位置才逐次点击。允许查找前用 OCR 核对可见目录是 Pictures。任务全程使用合成凭证，证据位于 `H:\tandem-linux\vm-tests\goal-image-20261227-201113-OX2xh4l2`，客体中两个规划文件的摘要见 `lab.log`。

| 阶段 | 手记 | 清单 | 独立待办记录 | 截图 |
| --- | ---: | ---: | ---: | --- |
| 输入前、显示方案 | 0 | 0 | 0 | `assistant-prompt.png`、`04-goal-plan.png` |
| 允许检索前、确认保存前 | 0 | 0 | 0 | `04-read-approval.png`、`06-save-review.png` |
| 保存、核对未完成项 | 0 | 1 | 0 | `07-saved.png`、`08-inbox-review.png` |
| 确认创建 | 0 | 1 | 1 | `09-created.png` |

逐项比对 7 个阶段的记录。清单保存后内容摘要未变，待办与清单使用同一任务编号。独立应用收到标题和交通、住宿两项，没有附上绝对路径或识别原文。三张原图在显示方案、确认待办前和操作后的摘要均与起始状态一致。测试机已关机，写入层通过 `qemu-img check` 与 SHA-256 复核。

桌面源码为 `tandem-os` 的 `1ea3284`。另在私有 Wayland 会话运行浅色内置索引和深色独立索引两套测试，常规流程合计 44 条 PASS，专门的跨应用流程合计 6 条 PASS。验证了四种选图结果、编辑或返回时撤下方案、同名替换后禁止使用旧选区、连续点击无法在下一页授予读取权限，以及当前清单直接复核。这里的规划能力限于助手支持的本机操作，未验证任意第三方应用组合。

原有的手记加清单指令也在同一基盘通过。证据目录为 `H:\tandem-linux\vm-tests\handoff-image-20261227-201304-YtIPobyd`。11 个阶段和两次开机标识均已核对。取消并冷启动后，待办仍为空，原手记和清单的摘要未变。确认创建并再次打开时仍只有一条记录。撤销后同一编号为 `undone`、版本 2，三张原图、手记和清单均保留。临时机正常关机，写入层和摘要检查通过。未替换原有交互会话。

## 2026-12-27 输入时的局部刷新

[启动说明](DEVELOPMENT.md#试用局部刷新)使用的基盘是 `H:\tandem-linux\vm-preview\debian13-20261227-195309-UUqdlZ\tandem.qcow2`，SHA-256 为 `4226ecd1f0ed79a7ca0b2b0c1083de2533aa38462a3819c632c22c9f69636bad`。桌面包版本为 `4.1.0~preview21+vm20261227115318`，SHA-256 为 `095a403716ae1aa889f922d488264aed9e5f15c7606d62ffb4040584b0a31a18`。Windows 和 WSL 摘要一致，90 个 QML、脚本和 SDK 文件与源码匹配。客体图形工具安装在系统目录内，单独试装桌面包只更新桌面应用。

从下节旧基盘和本节新基盘分别启动独立写入层，均使用 KVM、2560 MiB 内存和 GTX 1660 SUPER 的 VirGL 渲染。两次都使用新版 Windows 查看器的接收、合成与绘制代码，画面从 1440 × 900 缩放至 1080 × 675。先打开并关闭任务中心，再打开助手，逐字输入 `tandem`，最后按 Esc 关闭。每次绘制后检查 Tk 图像与同一份 JPEG 解码结果全幅缩放后逐像素一致。

| 虚拟机端 | 绘制次数 | 覆盖整屏 | 小于整屏三分之一 | 绘制中位数 | 证据子目录 |
| --- | ---: | ---: | ---: | ---: | --- |
| 直接采用 Wayland 报告范围 | 17 | 16 | 1 | 13.23 毫秒 | `display-20261227-195119-cUYR3MPF` |
| 先比对像素 | 17 | 1 | 14 | 1.09 毫秒 | `display-20261227-195415-nlsQssOT` |

证据位于 `H:\tandem-linux\vm-tests` 下的对应子目录。每份 `measurements.json` 记录接收线程合并后实际用于绘制的矩形和毫秒数。计时包含 Tk 图像更新，不含按键、客体渲染、传输、解码、Windows 合成和显示器扫描。合并后的面积不代表网络或管道字节数。单轮操作只能说明这一段的开销，不能据此推断整机加速比或游戏帧率。两台测试机均正常关机并通过 `qemu-img check`。

另按[离线复验说明](graphics/README.md)在 Linux 逐帧核对 1244 个编码前的像素缓冲区，在 Windows 运行 5 个传输测试和 Tk 像素检查。使用同一份 1440 × 900 的任务中心截图，交替运行三种绘制方法。窗口为 1080 × 675 时，160 × 64 区域变化的 30 次中位数从整幅粘贴的 13.75 毫秒降至局部刷新的 1.51 毫秒。完整画面更新的两组中位数为 13.66 和 13.81 毫秒。

同一新版基盘也通过下节的跨应用复验。完整记录放在 `H:\tandem-linux\vm-tests\handoff-image-20261227-195508-CmPbrSGU`。核对了两次不同的开机标识、11 份阶段记录、三张图片及最终写入层的摘要。确认前没有待办记录，创建、重开和归档使用同一编号。独立测试机已关机。

## 2026-12-27 从报销图片到本机待办

按[复验命令](DEVELOPMENT.md#从报销图片到本机待办)在 2560 MiB 的独立虚拟机中直接启动桌面包 `4.1.0~preview21+vm20261227113728`。基盘为 `H:\tandem-linux\vm-preview\debian13-20261227-193716-5tK0AG\tandem.qcow2`，SHA-256 为 `fcfb9cb2cd21ee51a6be37e55fc1f17d7cac492e18ca73e47c7b520f79151277`。同目录的 `tandem-desktop-vm.deb` 的 SHA-256 为 `06cdcb3355ac1edadcd8130097aa74d050dfda04ec813d72cc5171f5e7a8f19c`。Windows 和 WSL 的核验结果一致，另比对了工作区中的 90 个 QML、脚本及 SDK 文件。

证据保存在 `H:\tandem-linux\vm-tests\handoff-image-20261227-193841-t1D8IS3W`。下表汇总了 11 个阶段的 JSON 记录。待办表按记录计数，一条记录含交通、住宿两项，未包含会议通知。

| 阶段 | 手记 | 清单 | 待办记录 | 截图 |
| --- | ---: | ---: | --- | --- |
| 读取审批、保存前复核 | 0 | 0 | 0 | `04-read-approval.png`、`06-save-review.png` |
| 保存、首次核对待办、取消 | 1 | 1 | 0 | `07-saved.png`、`08-inbox-review.png`、`09-cancelled.png` |
| 冷启动、继续上次任务、再次核对 | 1 | 1 | 0 | `10-recovered.png`、`11-inbox-again.png` |
| 确认创建、重新打开 | 1 | 1 | 1，`created`，版本 1 | `12-created.png`、`13-reopened.png` |
| 撤销待办 | 1 | 1 | 1，`undone`，版本 2 | `14-archived.png` |

两次启动标识不同。保存后，手记与清单的内容摘要、回执摘要均保持一致。再次打开时沿用原待办编号。撤销只归档待办，三张原图的摘要未变。渲染器为 `virgl (D3D12 (NVIDIA GeForce GTX 1660 SUPER))`。测试机正常关机，写入层通过 `qemu-img check`。此次验证的是最近保存的结果，未覆盖未保存草稿或断电恢复。没有升级现有交互会话。

## 2026-12-27 试装、回退和切回新版

按[离线升级复验方法](UPDATES.md#独立复验)运行 `tests/lab-upgrade.sh`，使用下文文件助手版基盘和集成预览版桌面包。测试目录为 `H:\tandem-linux\vm-tests\upgrade-20261227-192126-pvf9wEEj`。该轮启动器、安装程序和实验脚本的 SHA-256 在运行前后保持一致。测试只使用独立的 2560 MiB 虚拟机和合成数据。未升级已有的交互会话。

| 实际启动的会话 | 已安装版本后缀 | 文稿中的测试文件 | 记录前缀 |
| --- | --- | --- | --- |
| 原会话 | `vm20261227104928` | 升级前文件 | `original` |
| 选用通过冷启动检查的副本 | `vm20261227110331` | 升级前文件、在此新建的升级后文件 | `upgraded` |
| 回退至原会话 | `vm20261227104928` | 升级前文件 | `rollback` |
| 切回新版 | `vm20261227110331` | 两份文件均保留 | `forward` |

四次启动的 `.boot-id` 互不相同。各阶段记录 `.version`、`.samples`、`.markers` 和桌面截图 `.png`。三张示例图的摘要和文件名始终一致。回退前后另一份盘的摘要未改变。两份盘均通过 `qemu-img check`，Windows 与 WSL 核对最终 SHA-256 一致。日志确认 KVM、Wayland、Qt 窗口和 GTX 1660 SUPER 的 VirGL 渲染器。测试机正常关机。

运行中试装、运行中回退和错误包摘要均被拒绝。另用临时重打的测试包在 `postinst` 退出 41，`dpkg` 报错后原盘摘要和启动选择保持不变。成功试装另建副本，原版本启动编号为 `5605867b-9f2b-4d3e-9159-8a0efcbc4de6`，更新后冷启动编号为 `2a0c88d5-7a1c-4509-ab4b-c975e636a5db`。见 `install-failure.log`、`stage.log` 和 `staged.history.json`。

另用 `tests/check-upgrade-disks.py` 在关机状态读取三个写入层中的 ext4 文件。逐项比对各自参考包的 336 个普通文件，全部匹配。原盘和新版盘均为已安装状态。失败副本已解包新版文件，包状态是 `half-configured`，保留了预期的失败脚本。详见 `disk-check.log`。此项只验证本地桌面包及会话切换，不覆盖基础系统升级、主机断电或物理磁盘故障。

另有 9 组宿主测试和 11 组客体接口测试覆盖目录锁、记录切换前后中断、拒绝替换过的基盘或目标盘、损坏当前盘时选回原盘、传输异常、版本顺序和包完整性。中断测试使用小型 QCOW2 文件和模拟异常。

## 2026-12-27 跨目录移动与冷启动撤销

使用[集成预览版复验命令](DEVELOPMENT.md#集成预览版)，独立测试机内存为 2560 MiB。基础盘为 `H:\tandem-linux\vm-preview\debian13-20261227-190259-tBHRBg\tandem.qcow2`，SHA-256 为 `92238e055beddff3a1238203a409fbaeabb821113b4f683bffed64c466578273`。安装包 SHA-256 为 `d482aa8cb3a4d61d286f7408ed32d300d03ff38f968a916d1cdfc8ed56f04bef`。两者均通过 Windows 和 WSL 的摘要检查。另有 90 个 QML、JS、助手和 SDK 文件与工作区逐项匹配。原生编译输入与构建时的清单一致。

证据位于 `H:\tandem-linux\vm-tests\move-image-20261227-190609-XYMpBzRE`。虚拟机直接启动镜像内的 `4.1.0~preview21+vm20261227110331` 桌面包，未做增量安装。`dpkg --verify` 通过。两次启动均报告 NVIDIA GeForce GTX 1660 SUPER 的 VirGL 渲染器。以下数字来自测试机内的文件列表和事务历史。

| 阶段 | 图片 | 文稿 | 待撤销批次 | 截图 |
| --- | ---: | ---: | ---: | --- |
| 点选交通与住宿凭证，助手预览 | 3 | 0 | 0 | `03-selected.png`、`05-preview.png` |
| 用户确认移动 | 1 | 2 | 1 | `06-pictures.png`、`06-documents.png` |
| 冷启动后提出撤销，再次复核 | 1 | 2 | 1 | `07-recovered.png`、`09-undo-review.png` |
| 用户确认移回 | 3 | 0 | 0 | `10-restored.png`、`11-documents.png`、`12-pictures.png` |

两次开机标识不同。移动后、重启后、撤销审批前的文件和日志摘要一致。三张图的文件名、设备号、inode、大小、修改时间和内容摘要保持不变，未选择的会议通知的状态变更时间也未变化。每次检查都比对了两个目录的全部成员，包括隐藏文件。独立测试机正常关机，写入层通过 `qemu-img check`。

另在临时用户目录和私有 Wayland 桌面验证双栏移动、目的地变化撤权、移动与改名的逆序撤销、重名冲突、进程中断和旧历史读取。尚不支持跨文件系统复制后删除。文件逐个提交，不能保证整批一次成功。遇到结果不明的中断时保留现场。

### 集成预览版的 Windows 交互测试

在同一基盘上创建写入层 `run-20261227-191225-3gwt2m`。桌面日志和 Qt 探针均显示 `virgl (D3D12 (NVIDIA GeForce GTX 1660 SUPER))`。先在 Windows 运行 `python.exe -B graphics/check-display.py --preview --cycles 6`，再用 `.\gpu.ps1 preview view` 接入，已核对窗口中的完整桌面。

| 1440 × 900 任务中心 | 六次延迟（毫秒） | 中位数（毫秒，取整） |
| --- | --- | ---: |
| Ctrl+Shift+J 打开 | 211、62、37、36、39、38 | 38 |
| Esc 关闭 | 35、37、33、30、46、30 | 34 |

计时从发送按键到 Windows 解码出画面中央首次明显变化为止，不含 Tk 绘制、桌面合成与显示器扫描。首次打开有明显延迟。该样本不衡量持续帧率或本地模型的推理速度。复测时请使用空闲且尚未接入查看器的预览会话，脚本会发送按键。

## 2026-12-27 文件助手完整镜像

按[文件助手复验方法](DEVELOPMENT.md#文件助手版)从 `H:\tandem-linux\vm-rename\debian13-20261227-184916-D0AKNl\tandem.qcow2` 启动。基础盘 SHA-256 为 `6db9d1364e18296d446bc1d19e046499c5ab3fa8e0fb3b317f2b4c65b23fd47f`，Debian 包 SHA-256 为 `77cab975a3065356bcdd910b0cdcb30a29538c5448362c84220d86a7f1477e46`。Windows 与 WSL 的结果一致。另有 90 个 QML、JS、助手和 SDK 文件与工作区逐项匹配。

证据目录为 `H:\tandem-linux\vm-tests\rename-image-20261227-185046-X6N8PwwL`。测试创建独立写入层，未安装增量包。原装桌面包 `4.1.0~preview21+vm20261227104928` 通过 `dpkg --verify`。两次启动时 Qt 报告的渲染器都是 `virgl (D3D12 (NVIDIA GeForce GTX 1660 SUPER))`。

| 阶段 | 检查结果 | 证据文件 |
| --- | --- | --- |
| 选区和预览 | 在 Pictures 中选择交通凭证、住宿凭证，保留未选的会议通知。助手收到完整的中文加前缀请求。文件名和时间未变，历史为空 | `03-selected.png`、`04-rename-prompt.png`、`05-preview.png`、`files-preview.json` |
| 确认改名 | 仅这两张凭证增加前缀「差旅-」，旧名消失，产生一笔待撤销记录 | `06-applied.png`、`files-applied.json` |
| 冷启动 | 启动编号变化。关机前、重启后和撤销复核时，文件及历史一致 | `boot-id-before`、`boot-id-after`、`files-recovered.json`、`files-undo-review.json` |
| 再次确认 | 三张图恢复原名，inode、大小、修改时间和内容摘要与最初一致。会议通知的状态变更时间也未变化。待撤销记录归零 | `09-undo-review.png`、`10-restored.png`、`files-restored.json` |

测试机正常关机，写入层通过 `qemu-img check`。另在临时家目录验证冲突、权限变化、强制中断和恢复。文件逐个提交，异常中断可能只完成一部分。无法核实结果时保留现场供人工检查。此测试未覆盖物理机器断电、网络文件系统或跨目录移动。

## 2026-12-27 本机待办完整镜像

测试盘为 `H:\tandem-linux\vm-inbox\debian13-20261227-182615-CVDrOH\tandem.qcow2`，SHA-256 为 `2540431c4e633add681f0351c2bf43ed4cdd9b2ddf4983ef1eaba08b7fd75456`。使用 [成品复验命令](DEVELOPMENT.md) 启动新写入层，未执行应用升级或替换文件。证据位于 `H:\tandem-linux\vm-tests\inbox-image-20261227-182740-57eEVUlU`。

- `verified-image.txt` 与 `overlay.json` 记录校验结果和实际使用的基盘。客体自带的 `4.1.0~preview21+vm20261227102625` 桌面包通过 `dpkg --verify`。Qt 探针报告 NVIDIA GeForce GTX 1660 SUPER 的 VirGL 上下文。
- `lab.log` 记录 Python 与 Rust 互调、工作流与七组 Inbox 检查。覆盖首次初始化中断、两个并发首次启动、重复提交、用户接管、归档，以及既有空文件和无关数据保护。
- 按 Ctrl+Shift+K，选择“手记和清单”并分析。任务中心等待用户确认只读范围后才检索差旅报销截图。复核 OCR 结果并保存手记和清单的过程见 `assistant-prompt.png`、`04-approval.png`、`06-review.png` 和 `07-saved.png`。
- 在清单中打开“本机待办”时，SQLite 表中有 0 条记录。单独确认后写入 1 条记录，内容仅含标题及 2 项待办，未包含原图绝对路径和示例 OCR 正文。见 `08-inbox-review.png`、`09-inbox-created.png`。
- 关机再启动后，`boot-id-before` 与 `boot-id-after` 不同，重新打开同一清单仍显示“已创建 2 项待办”。撤销后仅归档待办副本，原手记、清单均保留，三张示例图前后摘要一致。见 `12-inbox-status.png`、`13-inbox-undone.png` 和 `samples-*.sha256`。测试机已关机，写入层通过 `qemu-img check`。

### Windows 查看器与图形延迟

成品盘另起写入层 `run-20261227-183107-FdfbyQ`。启动检查报告 KVM 已启用、用户 Wayland 会话处于活动状态、桌面分辨率 1440 × 900，渲染器为 `virgl (D3D12 (NVIDIA GeForce GTX 1660 SUPER))`。Qwen3 仍使用 CPU。下面三项测试各自独立，不能直接相加。

- 查看器连接前运行 `python -B graphics/check-display.py --inbox --cycles 5`。从发送 Ctrl+Shift+J 和 Esc 到 Windows 解码出中央区域的第一次变化，打开依次用时 232、41、39、44、44 毫秒，关闭用时 39、36、39、42、46 毫秒，中位数为 44、39 毫秒。
- [离线像素复验](graphics/README.md)中，600 个分散补丁每 10 个取一次结果，像素与逐个解码一致。用同一张画面在隐藏窗口比较 30 次，1440 × 900 整帧更新中位数由 14.8 降至 9.01 毫秒，160 × 64 局部更新由 13.58 降至 0.50 毫秒，1080 × 675 缩放更新由 18.47 降至 14.03 毫秒。
- 最后用隐藏的 Windows 查看器在原尺寸下复测热启动，包括输入队列、传输、JPEG 解码、合并和 Tk 图像更新。5 次打开中位数 71 毫秒，关闭 58 毫秒。未计入 Windows 桌面合成和显示器扫描，不能据此推算持续帧率。

## 2026-12-27 助手与本机待办隔离测试

以下测试从手记与清单候选版创建新的写入层，分别在独立 GPU 会话中完成。每个目录都位于 `H:\tandem-linux\vm-tests`。原始镜像、交互窗口和原有会话指针均未变更。[开发说明](DEVELOPMENT.md) 列出了复验命令。

| 目录 | 检查内容 |
| --- | --- |
| `baseline-20261227-181344-NDBHYFlA` | Ctrl+Shift+K 打开本机助手，在客体内输入和回读完整中文请求，未提交 |
| `baseline-20261227-181441-xZo4R0mf` | 以已确认的原版 TaskButton.qml 生成增量包，验证升级、重启桌面服务和精确输入 |
| `assistant-20261227-181617-htV4HeRB` | 72 个界面文件通过摘要校验。点击助手中的「手记和清单」和「分析」后，屏幕 OCR 读到 `/home/tandem/Pictures`。等待期间没有任务记录或原图变化。点击「允许本次查找」后生成配对手记与清单，冷启动后撤销两项。Qwen3 自检通过 |
| `inbox-20261227-182155-ZLwe9cx4` | Debian 13 重编的原生桌面、索引程序、界面、待办适配器和 Python SDK 共 80 个文件通过摘要校验。原有工作流和 `check_inbox.py` 通过。查看清单时独立应用尚无写入，点「确认创建 2 项」后 SQLite 中唯一记录含两项。重启后再次打开同一清单，撤销归档了待办副本，原手记、清单和图片均保留 |

增量包的文件差异保存在各自的 `patch.sha256`。查看 `assistant-prompt.png`、`04-approval.png`、`08-inbox-review.png`、`09-inbox-created.png`、`12-inbox-status.png` 和 `13-inbox-undone.png` 可核对助手与待办的两次确认。SQLite 检查只读合成测试记录，验证其内容仅含标题和条目，并检查其中不含本机绝对路径和示例 OCR 正文。

## 2026-12-27 手记与清单候选版

成品位于 `H:\tandem-linux\vm-dev\debian13-20261227-180509-Boqizu`。桌面包版本为 `4.1.0~preview21+vm20261227100529`，包含任务中心、Python 工作流 SDK 和离线助手。镜像内另装有本机 Qwen3、Fcitx5 拼音和图形辅助程序。

| 文件 | SHA-256 |
| --- | --- |
| `tandem.qcow2` | `05fbfbabe2472f0b66c5123a23b54cba8e1c02b8ffe39a1e7175fe3cfee5d817` |
| `tandem-desktop-vm.deb` | `a3bcda11d22dfddc694fb2f176d8142fac19e17d8263d1122e031eb9886ada06` |

磁盘通过 `qemu-img check`，WSL 和 Windows 分别验证了上述文件。构建时比较完整 `qml` 目录，成品清单中该目录的 71 项摘要均与工作区源码一致。复验命令为 `TANDEM_TEST_INPUT=1 bash gpu.sh task-test`，见 [开发说明](DEVELOPMENT.md)。

本轮测试写入层位于 `run-20261227-180704-cJfDKJ`。其中 `qt-renderer.log` 记录了桌面进程自身报告的 `virgl (D3D12 (NVIDIA GeForce GTX 1660 SUPER))`，与独立 Qt 探针一致。

同一镜像的干净写入层 `run-20261227-180935-2Qf7kW` 用于 Windows 交互。在 1440 × 900 的桌面上执行 `python -B graphics/check-display.py --cycles 5`。五次打开任务中心分别为 271、68、70、64、69 毫秒，关闭分别为 48、53、53、59、57 毫秒，中位数为 69、53 毫秒。测试计时到 Windows 解码出中央画面的首次明显变化为止，未包括最后的窗口绘制。首次打开有可感知的停顿。随后通过 `.\gpu.ps1 view` 打开开发版窗口并核验实际显示。参见[图形通道与计时方法](graphics/README.md)。

- `task-test.log` 记录了 Python 与 Rust 服务互调，以及测试工作流中的授权写入、超时、进程退出后恢复、重放拦截和逆序撤销。工作流测试使用临时数据。
- `06-review.png` 展示两张凭证的文字摘录和待创建的清单。交通凭证首行仍多识别了一个等号。`07-list.png` 和 `08-note.png` 分别记录许愿画室的两项清单和手记。二者共用同一任务标识。
- `09-recovered.png` 和 `10-undone.png` 记录完整关机、重新引导后的恢复和撤销。脚本确认启动标识改变、清单已归档、手记已移入废纸篓且三张原图摘要不变。本轮未在两个产物上做人工编辑。
- 冷启动后，Qwen3 本机隔离推理和 A2UI 生成均通过。随后 `pinyin-test.log`、`pinyin-candidates.png` 和 `pinyin-committed.png` 记录 GPU 会话中输入 `wenjian` 后选择「文件」、精确核对上屏文字并切回英文的过程。

## 2026-12-27 GPU 与拼音开发验证

使用同一份验证盘 `H:\tandem-linux\vm-dev\debian13-20261227-175200-NcKTew\tandem.qcow2` 创建两个独立写入层。该盘沿用前一版桌面，包含本机拼音和图形工具，省略 Qwen3 权重。SHA-256 为 `121c8cbd002d3dac874dec28f6cc83a3a7694a660afa38ceb9de2b39721ba334`。构建与复验方式见 [开发说明](DEVELOPMENT.md)。

| 检查 | 结果 | 记录位置 |
| --- | --- | --- |
| GPU 桌面 | SDL offscreen + KVM。桌面 Qt 场景图和单独的 Qt 5 探针均报告 `virgl (D3D12 (NVIDIA GeForce GTX 1660 SUPER))`，OpenGL 4.2。普通用户能写显示端口，Guest Agent 端口仍只允许 root | `run-20261227-175317-hAN8jl/session-start.txt`、`gl-probe.log`、`desktop-VQAhILFr.png` |
| Windows 双向传输 | `graphics/check-display.py` 成功接收首帧、打开任务中心和返回桌面。两次从发送按键到接收第一帧变化的本机样本为 36 ms、78 ms。这两次采样不代表平均延迟，也没有计入屏幕呈现时间 | 工作区 `.lab/gpu-review.png` |
| CPU 回归与中文输入 | 未附加显示通道时，Qt 探针报告 llvmpipe。搜索框内 Ctrl+空格切至拼音，输入 `wenjian`，空格提交，在客体内精确校验「文件」，再切回英文 | `run-20261227-175416-05FGdt/pinyin-test.log`、`pinyin-candidates.png`、`pinyin-committed.png` |

## 2026-12-27 离线模型版

成品位于 `H:\tandem-linux\vm\debian13-20261227-173459-G4mFi9`，桌面包版本为 `4.1.0~preview21+vm20261227093520`。磁盘 `tandem.qcow2` 的 SHA-256 为 `8e4277cd73faa00756d037836a532721e897bd3afbda118be513be656f479675`，已通过 `qemu-img check` 和 Windows、WSL 两端摘要校验。

- `run-20261227-173910-l6fcvI/task-test.log` 记录了 KVM 可用、普通用户会话、Python 和 Rust SDK 双向调用与拒绝、超时、取消等检查。任务中心从三张图中选出两张报销凭证，草稿展示两段中文摘录，保存后手记显示两个原图链接和「核对原图 0/2」。重启后撤销成功，三张原图校验值未变。此轮未勾选核对清单。
- `06-review.png` 和 `08-note.png` 中第一张凭证的 OCR 摘录开头多出一个等号。用户可以在保存前对照原图修改。当前测试检查流程与文件完整性，不保证识别文字逐字准确。
- 冷启动后以普通用户执行 `/opt/tandem/tools/local-assistant --studio --check`，本机隔离推理和 A2UI 生成均通过。另一独立会话 `run-20261227-173830-Elma8J` 也通过该检查。该目录下 `desktop-1798364351154451652.png`、`desktop-1798364372428025435.png` 分别展示本机助手和许愿画室的 Qwen3 入口。未给模型授予桌面操作权限。

## 复验方法

在 `tandem-distro` 目录执行 `.\vm.ps1 task-test`。脚本先创建全新的写入层。测试要求未授权索引、1440 × 900 分辨率和默认的三张合成图卡。测试期间保持虚拟机窗口关闭。若需要检查交互过程，请查看写入层目录的截图。

1. 通过 logind 验证普通用户的本地 Wayland 会话，通过 Sway IPC 核实 Qt 桌面窗口可见。记录内核启动标识和原图校验值。
2. 通过 QEMU 模拟键盘鼠标打开任务中心，取消默认提示的个人目录，改为只授权 `/home/tandem/Pictures` 并启用图片文字。选择内置的差旅报销例句。支持独立清单的版本选择「手记和核对清单」。
3. 检查 `04-approval.png`、`05-results.png` 和 `06-review.png`。三张图中应有两张报销凭证进入草稿。人工核对摘录中的文字和原图，特别留意混排、多行和低置信度的 OCR。
4. 确认保存后检查仅有一个任务和一条可撤销手记回执。若创建了独立清单，还要核对它与手记共用任务标识，且有两个复选项。完整关机，使用同一写入层再次启动，检查内核启动标识变化及任务回执恢复。
5. 撤销后确认存在一条撤销记录、没有活动回执，配对的清单已归档，三张源图校验值与启动前一致。脚本写入 `task-test.log`、启动标识、图片摘要和 10 张截图，配对时额外保存 `07-list.png`，并在退出时关机。

## 额外实测

以下项目使用各自的写入层，以便保持每份基础镜像原样。检查文件位于本机 `H:\tandem-linux\vm` 下。

| 检查 | 观察结果 | 记录位置 |
| --- | --- | --- |
| 正常重启和跨应用定位 | 手记显示两张原图引用，点击第二项后文件窗口选中住宿凭证。关机再启动后撤销成功，图片未改变 | `debian13-20261227-171527-5esEOv/run-20261227-171615-fqTvQz` |
| 模拟断电 | 保存第二份手记后，用 QMP 退出测试虚机，未执行客体关机。重新引导后 boot ID 改变，三张文件哈希、两项任务、一次撤销和一个有效回执均保留 | 同目录 `power-before.txt` 和 `power-after.txt` |
| 应用包升级 | 旧版桌面载荷先按同版本注册为 Debian 包，再用 dpkg 从 `4.1.0~preview21+vm20261227091527` 升级到 `4.1.0~preview21+vm20261227092434`。升级后普通用户桌面启动，原图哈希与任务回执数量不变 | 同目录 `upgrade-v1.txt`、`upgrade-v2.txt`、`after-upgrade.txt` |
| GTK 窗口 | 以普通 WSL 用户运行 QEMU。独立 Wayland 会话观察到可见的 QEMU GTK 窗口，KVM 已启用，客体桌面适应了动态分辨率 | `debian13-20261227-172426-7ZV6xh/run-20261227-172538-4NnSEO` |
| 较长中文 OCR | 两张报销图都能进入手记，多行内容和括号内文字出现错字。后续短句样本只用于演示。该组记录保留用于回归 | `debian13-20261227-172426-7ZV6xh/run-20261227-172654-mVjJ3z` |

## Windows 可见窗口

在独立写入层 `run-20261227-174136-ZZL46n` 启动图形虚拟机时，WSLg 连接中断。将客体输出调整到 1440 × 900 后，用 [Windows 查看器](viewer.pyw) 连接同一台虚拟机。在 Windows 上确认标题为「Tandem OS · Debian 13 | QEMU」的前台窗口显示完整桌面、任务中心、助手与 Dock。68 份 QML 和 JavaScript 资源的 SHA-256 与桌面工作区一致。

## 适用范围

模拟断电覆盖提交完成后的非正常关机。进程写入中断、宿主突然掉电、磁盘控制器缓存丢失仍需单独验证。包升级仅更新虚拟机内的桌面载荷。SDDM、实体显卡、物理显示器、实体锁屏解锁、电源管理和无线设备没有由本轮测试验收。GTK 测试使用 WSL 内的独立 Wayland 显示环境，未在用户正在使用的 Windows 桌面弹出窗口。
