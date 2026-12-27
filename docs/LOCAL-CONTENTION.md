# 本机许愿画室与助手的推理互斥回测

同一私有登录环境中，画室生成清单时触发 Ctrl+Shift+K，助手应当立刻提示忙碌。被拒绝的指令不得自动排队、启动助手或进入配对。取消画室后，只有一次新的提交才能启动助手。

## 复验

仅需 Qt 5 Core、Network 和 C++ 开发工具时，可先运行 `apps/desktop/tests/inference-lease.sh`。这个测试使用合成工作进程，验证 16 个进程同时争取同一个名额、进程被强制结束、9 种异常文件或目录、取消、启动失败与连续 24 次重试。下面的同桌面回测另需真实模型。

准备 [本机助手运行时](AGENT.md) 和已构建的原生桌面。以普通用户在仓库根目录执行，将环境变量指向已经核验过的本机环境。

~~~sh
cd apps/desktop
export TANDEM_AGENT_PYTHON="$HOME/.local/share/tandem-agent/bin/python"
export TANDEM_AGENT_NODE=/usr/bin/node
export TANDEM_AGENT_MODEL_DIR="$HOME/.local/share/tandem-qwen3"
TANDEM_TEST_THEME=light tests/window-actions.sh local-contention
TANDEM_TEST_THEME=dark tests/window-actions.sh local-contention
~~~

测试需要可用的非特权 Linux 命名空间、bubblewrap、pidfd、inotify、Unix 数据报凭据和可执行的临时目录。使用私有 Sway、独立 D-Bus、模拟登录状态与一次性主目录。键鼠只连接已核验的 HEADLESS-1 输出。不会访问日常桌面、登录授权或用户文件。

## 判定依据

1. 在同一个正常启动的 Qt 桌面里，从画室选择旅行清单示例。等待真实模型输出首个组件，再由独立文件描述符对该运行目录的 `tandem-inference.lock` 尝试非阻塞独占锁，确认名额已被占用。
2. 按 Ctrl+Shift+K，选择“查看窗口”并点击“分析”。核对助手面板可见、没有进入忙碌状态且显示“本机模型正在使用中，请稍后重试”。同时验证画室进程仍存活，没有启动助手解释器，未产生配对或新的临时授权目录。
3. 关闭助手面板，从画室点击停止。等待模型 pidfd 确认进程已经退出，并核对推理锁可重新取得。等待一秒后再次检查，确保旧请求没有自动重发。
4. 手动重新提交查看窗口请求。等待真实 Qwen3 识别为 status，本机配对按钮完成等待并可用。应仅出现一个助手进程和一个临时授权目录。此时分类已经结束，推理锁必须可用。点击取消，核对宿主退出、授权目录清理和界面回到可用状态，全程不点击允许。

## 实测结果

浅色、深色各运行一次，均在同一私有 Qt 桌面内完成画室与助手的真实 Qwen3 推理。两轮各自得到以下结果。

| 阶段 | 助手累计启动次数 | 授权目录累计创建次数 | 观察结果 |
| --- | ---: | ---: | --- |
| 画室生成时提交助手请求 | 0 | 0 | 当场提示模型忙碌 |
| 取消画室并等待一秒 | 0 | 0 | Node 已退出，锁可用，未重发 |
| 手动重新提交 | 1 | 1 | 进入查看窗口配对，锁可用 |
| 取消配对 | 1 | 1 | 助手退出，授权目录已清理，未授权 |

## 测试边界

为了在焦点仍位于画室时稳定发起第二条请求，脚本只在一次性副本中将首个 surfaceUpdate 写入 Qt 前的等待延长至多 24 秒。Node 通过测试用的标准错误通道写入固定标记。测试读取内核传递的进程凭据，核验 Node 可执行文件及沙盒内适配器身份。测试不生成或替换任何模型结果。

临时助手面板只增加观察属性。解释器入口只记录助手启动次数和进程号，再执行原解释器。运行目录通过 inotify 观察，即便授权目录很快被清理也能发现。测试未开启 Qt 检查模式，未向模型提供 MCP 凭据。该用例覆盖同一桌面、同一运行目录内的画室与助手，不能替代跨登录会话、任意排队时长或硬件性能验收。

## 预览十五的跨会话检查

前面的用例检验 Qt 在同一 XDG_RUNTIME_DIR 内的快速拒绝。下列测试另行检验模型文件上的非阻塞锁，需使用自己的测试权重，并停止其他对这份权重的推理。先按 [AGENT.md](AGENT.md) 配置三个 TANDEM_AGENT 环境变量，再从主仓执行。

~~~sh
python3 -IB apps/desktop/tests/local-startup.py
TANDEM_TEST_LAUNCHER_BUSY=1 python3 -IB apps/desktop/tests/local-model-lease.py
TANDEM_LOCAL_PARENT=1 bash apps/desktop/tests/window-actions.sh local-stale
TANDEM_STUDIO_PARENT=1 bash apps/desktop/tests/window-actions.sh studio-faults
TANDEM_STUDIO_BUSY=1 bash apps/desktop/tests/window-actions.sh studio-faults
TANDEM_TEST_MODEL_BUSY=1 bash apps/desktop/tests/window-actions.sh local
~~~

- [宿主测试](../apps/desktop/tests/local-startup.py)用临时分类模块配合 SDK 导入检测，覆盖拒绝、模型占用、仅分类、输入关闭、错误启动指令和正确启动指令。仅最后一种走到导入。另传入 `--baseline /path/to/old/opt/tandem` 可用真实脚本交替比较七对不支持的请求。
- [进程竞态](../apps/desktop/tests/local-model-lease.py)先用小样本验证 16 个独立打开的只读描述符中恰有一个持锁。随后使用真实权重、Node、Bubblewrap 和测试用脚本，验证不同运行目录下互斥、沙盒只读挂载、文件描述符不传给 Node、取消后可重试。可选的启动器检查要求已安装指定版本的 Python MCP SDK。
- [助手退出](../apps/desktop/tests/local-stale.py)和[画室退出](../apps/desktop/tests/studio-faults.py)分别测解释器起步阶段和沙盒已启动阶段。后者在终止测试桌面前必须证明两把锁都被持有，退出后再由测试进程重取。只向已核对身份的测试桌面发送终止信号。
- [桌面实录](../apps/desktop/tests/live-agent.py)用另一个只读打开的文件描述符模拟共享模型被占用。测试统计宿主启动次数，不记录请求正文。拒绝不支持的请求产生一次宿主启动，受占用的请求产生第二次，释放后仍为两次。手动重试后才出现第三次启动。随后实际运行分类、查询、分屏、相册与撤销。
- 这些测试在一个账号的多个临时目录里运行。独立登录管理器、另一真实账号、网络文件系统和任意长时间的排队均未验收。文件锁无法约束主动忽略它的程序。
