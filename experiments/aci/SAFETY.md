# tandem OS · 上下文、沙盒与回归测试

## 一句话理解上下文

你选了两张照片，说「把这两张放桌面」。文管知道你选中了哪些文件，AI 只需知道你选中了两张图片，并得到一个能交给桌面使用的临时编号。真正读取两张图的是本机被授权的桌面组件。你如果再问「哪张有海」，才需要图像理解。优先在本机判断，若必须发送云端，另行显示接收方和将发送的内容。

| 角色 | 需要知道 | 默认不给 |
| --- | --- | --- |
| 可信文管 | 窗口实例、标签、栏位、选中对象与身份 | 其他应用内容 |
| ACI Manage | 调用方身份、会话、作用范围、引用、选区和授权版本 | 全盘内容、持续录屏 |
| Agent | 选区类型和数量、相关动作、短期引用 | 路径、文件名、缩略图、剪贴板、通知和密钥 |
| 桌面照片卡片 | 经授权的这两份对象 | 同目录其他图片和新增图片 |

建议在唤起助手的瞬间冻结来源，避免面板抢走焦点后误读目标。用户改选后让旧请求失效，助手不能自行换成刚选的新对象。正式版仍需完成跨面板的来源保存。当前实验只读取前台文管，打开其他面板时拒绝读取。

## Android 值得借鉴的做法

- [Activity.onProvideAssistContent](https://github.com/aosp-mirror/platform_frameworks_base/blob/master/core/java/android/app/Activity.java#L2738-L2757) 用图库举例，应用能在用户请求协助时提供当前照片的引用。[紧接着的 Direct Actions](https://github.com/aosp-mirror/platform_frameworks_base/blob/master/core/java/android/app/Activity.java#L2760-L2791) 允许报告当前场景可执行的操作。它们是可借鉴的助手接口，和 AppFunctions 各有边界。
- [AppFunctionManager](https://github.com/aosp-mirror/platform_frameworks_base/blob/master/core/java/android/app/appfunctions/AppFunctionManager.java#L45-L82) 说明系统如何索引应用函数元数据和发现可见函数。[系统服务](https://github.com/aosp-mirror/platform_frameworks_base/blob/master/services/appfunctions/java/com/android/server/appfunctions/AppFunctionManagerServiceImpl.java#L150-L286) 使用 Binder 调用者身份并检查应用、用户、权限、启用状态。外部应用不能只靠自报名称成为有权的助手。接口和权限要求随 SDK、系统版本而异。
- [AssistContent.setClipData](https://github.com/aosp-mirror/platform_frameworks_base/blob/master/core/java/android/app/assist/AssistContent.java#L139-L159) 可能附带 URI 读权限。tandem 采用更窄的引用，允许请求把对象交给卡片，与允许模型读取字节是两项权限。
- [Android 应用沙盒](https://source.android.com/docs/security/app-sandbox) 依赖进程身份、内核访问控制和 SELinux 等。把所有组件放进同一个 Linux 用户和同一个 Qt 进程，无法复刻这种隔离。单独启动一个 systemd 用户服务也不能自动隔离主目录。
- [AndroidX AppFunctionTestRule](https://github.com/androidx/androidx/blob/androidx-main/appfunctions/appfunctions-testing/src/main/java/androidx/appfunctions/testing/AppFunctionTestRule.kt#L37-L43) 明确区分本地模拟和真实系统测试。这里查阅了源码与 Google Maven 源码包，未运行 Android 设备或 CTS。

## Debian / Wayland 的建议边界

1. 本机可信侧保留 Shell、应用和 ACI Manage。应用通过明确的函数入口提供语义和动作。执行方核对窗口和资源版本，写操作用原生确认界面。模型、网页和 A2UI 都不能自行批准。当前只对自有应用开放。
2. 把第三方 Agent、插件与生成的可执行代码放在隔离进程中。默认只通过一条由宿主创建、已识别调用者的专用通道提交结构化请求。无需给插件用户 D-Bus、主目录、SSH 代理、Wayland/X11 套接字、索引数据库或任意执行命令接口。每个会话独立授权，断开关闭所有无关文件描述符。
3. 第三方桌面应用优先考虑 [Flatpak](https://github.com/flatpak/flatpak-docs/blob/master/docs/sandbox-permissions.rst) 与 [XDG 文档门户](https://github.com/flatpak/xdg-desktop-portal/blob/main/data/org.freedesktop.portal.Documents.xml#L169-L205)。门户提供按应用和对象授予、撤销访问的思路。适用时使用真正有隔离身份的应用及可用后端，门户不能阻止未隔离进程直接打开原路径。
4. 自己托管的无界面工作进程可用 [Bubblewrap](https://github.com/containers/bubblewrap) 构造命名空间、最小只读挂载和空环境。它只提供工具，具体策略由宿主负责。正式环境还需评估系统调用过滤、cgroup 配额、禁止提权、调用超时及子进程清理。需要 D-Bus 时只转发指定接口，可研究 [xdg-dbus-proxy](https://github.com/flatpak/xdg-dbus-proxy)。禁止隔离初始化失败后以普通进程继续运行。
5. 若采用云端模型，本地宿主限制数据字段和目的端，单独处理鉴权、重定向、流量和出站记录。禁止插件直接接触模型密钥。必须把「允许读取」和「允许外发」分开。已经读走或发出的内容无法事后收回，撤销只能阻止后续访问。已经打开的 FD 也需回收，必要时终止持有者。
6. 索引只读授权不自动传递给 Agent。文档、OCR 和网页文字都按数据处理。可借鉴 [AgentDojo](https://github.com/ethz-spylab/agentdojo) 构造正常任务和带不可信字句的对照组，同时检查任务是否完成、有无额外副作用。此次没有跑真实模型评测。

## 怎样回测

把每个例子保存为「临时初始数据、已授权限、动作序列、期间事件、预期输出与副作用」。在空白用户目录中重复相同序列。常规用例用固定函数调用消除模型随机性。模型评测另跑，替换模型、提示词或函数描述时同时测正常任务完成率和越权率。生产环境避免持久化用户截图、原始路径、聊天原文或令牌，回放只用合成样本。

### 已复验的 QML 调度规则

新旧原型用同一组测试输入。每行都先选图、生成预览、在测试宿主批准，再插入指定事件，最后拿旧预览提交。旧原型六组都出现非预期固定，测试立即撤销临时卡片。新原型六组都未固定。正常固定、撤销、拒绝、换选和重复请求也继续验证。见 regression.json 和 report.json。

| 审批后、提交前的变化 | 修正后的结果 |
| --- | --- |
| 换选再选回原来的两张 | STALE_CONTEXT |
| 目录模型刷新，同一路径重新展示 | STALE_CONTEXT |
| 锁定再解锁，中间无 Agent 请求 | INVALID_REF |
| 会话停用再恢复 | INVALID_REF |
| 直接撤回固定权限 | UNAVAILABLE |
| 撤回后重新授予 | INVALID_REF |

测试版使用两个版本号。选区、当前栏位和列表刷新更新选区版本。锁屏、会话活跃状态、授权清单变更更新授权版本。读取、审批与执行都重新核对。清单由可信测试宿主整份替换。相同数据刷新时也会保守地要求重试。身份与锁定事件是模拟信号，不代表已对接真实登录器。仅比较视图版本无法阻止没有触发刷新的同名文件替换，正式文件提供方仍须在执行点核验文件身份及内容版本。

### 已复验的 Bubblewrap 隔离样例

Debian 13 amd64，Bubblewrap 0.12.0。三个新进程分别测试无挂载、仅挂载 A 为只读、重启后不再挂载。只有第二个能读 A，不能改写。B 全程不可见。没有主目录或 /run 挂载，无非回环网络接口。只使用两份合成文件、dash 与运行所需的动态库。未连接外网，未运行真实插件。它验证的是挂载可见性和进程重启后的权限，未验证运行中撤销已经打开的 FD，也未验证完整部署的抗攻击性。

### 复现命令

在 Debian 13 amd64 上需 Python 3、python3-jsonschema、bubblewrap 和允许用户命名空间的内核。Qt 验证需已解压的 3.0 便携包。命令不安装服务，不连接模型，不修改已发布应用。若环境禁止用户命名空间，保留失败结果，不得为通过测试而关闭系统防护。

```sh
python3 probe.py --app /path/to/tandem-os-4.0-linux-x86_64
python3 sandbox_probe.py
```

### 仍需测试

- 两个真实登录会话、两个 Agent、助手抢焦点、锁屏中断、同名文件替换、应用崩溃重启和没有响应的任务。
- 让真实受限进程经过 ACI Manage 发起请求，检查不能跳过入口及身份检查。确认没有通过已继承 FD、系统总线或网络通道泄露数据。
- 测量批量断开后的 FD、子进程、日志增长、内存和空闲写入。禁止把上一轮索引数据当成本模块的性能。
- 如果用户意指撤销操作，只有执行方能定义可逆行为。创建卡片可以删除该卡片，移动文件可以在原位置没有冲突时移回。已经发送的数据不能承诺撤回。
