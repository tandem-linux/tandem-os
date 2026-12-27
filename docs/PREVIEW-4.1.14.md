# tandem OS 4.1 预览十四 · 听清请求再申请连接

## 试用

在 Wayland 桌面启用[本机助手](AGENT.md)，打开手记和文件。在文件中选好两张本机图片，按 Ctrl+Shift+K，依次试下面三句。

| 输入 | 可以看到什么 |
| --- | --- |
| 常用应用推荐 | 不支持这条指令。没有接入提示，也不加载模型。 |
| 现在都开了哪些窗口？ | 确认只读接入后，底部短暂列出自有窗口、当前焦点和布局。不会列出文件路径、照片和其他程序。 |
| 用选中的照片建个相册，再把文件和手记并排显示 | 先核对助手进程，再核对预览。确认后文件在左、手记在右，并出现临时相册。点撤销，同时移除相册并恢复两窗。 |

## 变更

- [输入校验](../apps/desktop/tools/local_plan.py)原来只要出现「应用」「布局」或「窗口」，模型返回查询时就可能进入申请连接的步骤。现在四类请求都需要整句匹配。应用名、左右位置、选区限定和后续动作都要符合要求。允许再说一遍受支持的布局，但不能把相反方向、额外动作或取消要求截掉。
- [离线推理](../apps/desktop/tools/intent.mjs)在沙盒内处理少量同义表达。真实动作仍必须由模型判定。回答不符合原句时停止，程序不会改选其他动作。输入不匹配时不启动推理，仍会先启动独立的 Python 宿主执行校验。
- [查看结果](../apps/desktop/LocalAgent.cpp)仅从允许的应用和布局枚举构造，当前窗口在前。查询完成后断开。组合任务会在允许接入前写明左右顺序。用户仍需再次核对预览才会应用变更。
- [推理进程](../apps/desktop/InferenceProcess.h)在 Qt 5 子进程执行解释器前注册 Linux 父进程死亡通知，再与派生前记录的桌面进程号核对。父进程已退出或无法注册时，子进程直接退出。保护范围是本机助手和画室。沙盒内进程继续使用 bubblewrap 的父进程退出保护。该机制不处理外部服务，也不保证整机掉电后能够恢复。

## 怎样读这些测试结果

1. 预览十三的独立对照覆盖 51 句合成输入。27 条有效请求中有 10 条被拒绝。24 条不支持的句子中有 11 条被当成查看窗口，例如「常用应用推荐」「查看窗口并帮我录屏」。测试没有连接实际桌面。错判可能引起多余的授权提示，不代表模型已经访问窗口或完成录屏。
2. [固定样例](../apps/desktop/tests/local-requests.py)共 110 句，其中 42 条实际运行离线模型，68 条在加载模型前被拒绝。测试还会逐一假设模型给出四种可执行答案，检查仅原句许可的动作能够通过。另对 58 条正向输入各追加十种冲突或越界指令，580 条全部被两处校验拒绝。这部分没有加载模型。
3. [额外口语](../apps/desktop/tests/local-paraphrases.py)由未查看代码和已有例句的另一个助手生成。首轮 16 条有效输入只接受 1 条。补充自有窗口的位置查询、左右位置复述和先说相册再限定选区的说法后，重跑同一组，识别出 14 条。12 条不受支持的输入两次都拒绝。该组已经用于修正规则，不能据此估计真实用户成功率。
4. 两条误拒仍保留。「拿当前选中的照片弄个临时相册，别加别的」在输入校验停止。「把选中的照片做成临时相册，再左右分屏，左边文件，右边手记」进入模型后没有得到匹配的组合答案。遇到这种情况可以直接使用助手面板的「分屏和相册」示例，确认输入后再点分析。

## 故障回测

[助手测试](../apps/desktop/tests/local-stale.py)在模型读取请求前后设置暂停点。推理中使用等待脚本代替模型入口，宿主、沙盒和 Node 都是真实进程。在隔离测试里仅强制退出 Qt 桌面，检查已核对的进程身份、退出状态和同一把推理锁。旧版桌面退出后，原来的 Python、两个 bwrap 和 Node 在三秒观察期结束时都还在，锁却已经释放。没有证据显示旧请求会自行执行。新版检查启动阶段和推理阶段的全部受测进程退出、锁释放和没有重新发起接入。

[画室测试](../apps/desktop/tests/studio-faults.py)检查 Python 启动以及真实 Qwen3 产生首帧后的中断。使用一次性测试目录中的等待点，凭内核发送者凭据和进程关系核对目标。只向测试桌面发送结束信号。观察到整条推理链退出也不构成跨进程原子性保证，极短时间内仍可能出现旧进程尚在退出而锁已释放的情况。

## 复验

需要 Debian 13 Wayland、Qt 5.15、Python 3.11 或更新版本、MCP SDK、bubblewrap、独立的 Node 环境和经校验的 Qwen3 权重。桌面测试还需要无头 Sway、D-Bus、grim 和项目的构建依赖。录制另需 ffmpeg。配置步骤见[本机助手](AGENT.md)和[测试环境](AGENT-ACCEPTANCE.md)。使用已打包版本时把 TANDEM_DESKTOP_DIR 和 ACI_BIN_DIR 都设为解开后的程序目录。测试使用合成图片和独立输入设备，勿将工具连接到个人桌面。

~~~sh
python3 -IB apps/desktop/tests/local-requests.py --policy-only
python3 -IB apps/desktop/tests/local-requests.py
python3 -IB apps/desktop/tests/local-paraphrases.py
python3 -IB apps/desktop/tests/local-isolation.py
python3 -IB apps/desktop/tests/local-deadline.py
python3 -IB apps/desktop/tests/host-options.py
export TANDEM_MCP_SANDBOX=1
TANDEM_LOCAL_PARENT=1 bash apps/desktop/tests/window-actions.sh local-stale
TANDEM_STUDIO_PARENT=1 bash apps/desktop/tests/window-actions.sh studio-faults
bash apps/desktop/tests/window-actions.sh lock-shortcut
TANDEM_TEST_DIALOG=1 TANDEM_TEST_THEME=light bash apps/desktop/tests/window-actions.sh local
TANDEM_TEST_DIALOG=1 TANDEM_TEST_THEME=dark bash apps/desktop/tests/window-actions.sh local
~~~

[实录脚本](../apps/desktop/tests/live-agent.py)用私有键盘逐字输入上述三句，记录应用任务、MCP 动作目录和执行结果。设置 LOCAL_MOVIE 为新的绝对 MP4 文件路径即可录制。强退与锁屏使用测试环境，不能代替真实登录、物理设备或 GPU 验收。

[升级回退](../platform/session/UPGRADE-CHECK.md) · [可复现构建](RELEASE-CHECKS.md) · [路线图](ROADMAP.md)

## 并行负载的限制

编译包复测、模型样例和录屏并行时，独立样例进程有一次推理超时。同一轮录屏中的查询也在模型还未返回时触发 25 秒超时，宿主报告停止。没有重新发出该请求。后来在新建的私有桌面中分别录制了浅色和深色，超时配置未变。桌面的互斥锁只覆盖同一登录运行目录。独立测试进程、其他登录和构建任务仍会争用 CPU。无头软件渲染录屏无法证明实体 GPU 的性能。

[跨仓核对](RELEASE-CHECKS.md)已运行独立 ACI 与 Shortcuts 的核心调用，完整图形界面的 [Wayland 依赖](SHORTCUTS-WAYLAND.md)仍未通过。
