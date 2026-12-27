# 搜索、复核、手记和清单

Qt 桌面按需启动 `tandem-tasks`。本页介绍无参数模式。日历提醒使用 [`--calendar` 模式](CALENDAR.md)，音量调整使用 [`--audio` 模式](AUDIO.md)，从第三方副本另存跟进清单使用 [`--followup` 模式](FOLLOWUP.md)。启动后不能切换模式。

无参数模式用 Rust ACI SDK 在单独的 `aci-manager --uds-only` 中注册四个提供方，发现八个动作并锁定注册代次。每次调用都经管理器调度到提供方，提供方再通过继承的管道向 Qt 请求实际操作。四个提供方与调用方在同一个 Rust 进程内。用户授权、搜索与选区、手记和清单的实际数据、对象版本及持久回执都由 Qt 持有。

| 提供方 | 动作 | 桌面负责的操作 |
| --- | --- | --- |
| org.tandem.Index | `search` | 用本次授权和本机查询检索，返回状态和数量 |
| org.tandem.Review | `show` | 在当前任务中显示可修改的选择列表 |
| org.tandem.Notes | `create_draft`、`get_status`、`undo` | 核对一次性许可和对象版本，保存、核实或撤销手记 |
| org.tandem.Lists | `create`、`get_status`、`undo` | 核对一次性许可和对象版本，保存、核实或撤销清单 |

每个进程都使用私有运行目录。管理器仅允许当前可执行文件的路径和摘要，完成发现后移除套接字入口，保留已连接的流。进程结束时回收管理器。没有远端监听、MCP 工具或窗口会话的额外权限。此设计信任本机账户，进程被强制终止时可能留下运行目录。

## 管道约定

Qt 在本地 Wayland 会话提供 `XDG_RUNTIME_DIR`，以无参数方式启动与 `aci-manager` 同目录的 `tandem-tasks`。每行一个 JSON 对象，输入含换行最多 1024 字节，只允许任务与版本引用、动作、序号、状态、数量。任务和版本引用为 1 到 96 个英文字母、数字、下划线或短横线。示例中的箭头标明传输方向。

~~~text
← {"type":"ready"}
→ {"op":"search","task":"t1","revision":"r1"}
← {"type":"call","seq":1,"action":"index.search","task":"t1","revision":"r1"}
→ {"seq":1,"status":"ok","count":3}
← {"type":"call","seq":2,"action":"review.show","task":"t1","revision":"r1"}
→ {"seq":2,"status":"ok"}
← {"type":"result","op":"search","task":"t1","revision":"r1","status":"ok","count":3}
~~~

一次只提交一个命令。每次 `call` 需在 12 秒内回复相同序号，整个命令上限为 32 秒，每次回调的时间合计也受此限制。用户复核在两条命令之间进行，无需保持一次调用在途。协议中不传正文、路径或授权令牌。

## 复核和写入

检索无结果时直接返回 `empty`。非空时自动请求复核，也可以发 `review` 重新显示本次选区。用户可以在 Qt 修改选区。重新检索使用新的任务与版本引用。用户确认后，Qt 固定本次选择、目标类型和版本，才发送创建命令。每次收到写回调，Qt 仍需核对这次许可和对象的最新状态。用户编辑或接管时回答 `changed`，拒绝时回答 `denied` 或 `cancelled`。

| 命令 | 操作及再次核对的顺序 |
| --- | --- |
| `create` | `notes.create_draft` → `notes.get_status` |
| `create_list` | `lists.create` → `lists.get_status` |
| `create_both` | 先创建并核对手记，只有手记状态为 `created` 才创建并核对清单 |
| `status` / `list_status` | 分别查询手记或清单，使用原任务与版本引用，支持新连接 |
| `resume_list` | 先查清单，只有清单为 `missing` 且再次核对手记为 `created` 才补建清单，然后核对清单 |
| `undo` / `undo_list` | 分别撤销手记或清单，再查询对应对象核实结果 |
| `undo_both` | 按创建的逆序撤销，两个对象各自核对，详见下文 |
| `cancel` | 丢弃当前任务的内存状态。结束连接或取消不会撤销已确认的更改 |

对写回调的 `created`、`undone`、`ok` 或 `unknown` 应答，工具都会再读对应状态。检查时的 `ok`、`empty` 和与预期相反的写入结果会被视为 `unknown`。合并命令在首个未满足继续条件的步骤停止，返回值及 `count` 反映该步或最后一次核验，不能按总数推断两个对象是否都已存在。

## 重启恢复和逆序撤销

每条管道仅跟踪一个任务和最近核对的对象。任务或版本不匹配、尚未复核的创建、未核实对象的撤销可能返回 `stale`，不会执行写入。进行中的调用可由 Qt 回答 `cancelled` 或关闭管道。处理写命令时若管道中断，进程会尽可能报告 `unknown` 并退出。收不到结果时同样要先核实，禁止自动重放写操作。

- 只创建了清单时，重启后先发 `list_status`。只有查到 `created` 且用户确认，才发 `undo_list`。单独撤销手记时对应使用 `status` 和 `undo`。
- 合并创建的第二项失败时，保留已创建的手记。先分别查询对象。如需补建，在用户重新确认后，用同一任务与版本先发 `status` 核实手记为 `created`，再发 `resume_list`。已有、已撤销、已修改或结果不明的清单都不会被覆盖。该命令不会再创建手记。
- 合并撤销前先用 `status` 核实手记为 `created`，取得用户明确许可后再发 `undo_both`。工具重复核对清单与手记均为 `created`，再执行 `lists.undo`。确认清单为 `undone` 后，重新核对手记仍为 `created`，才执行 `notes.undo` 并核实手记为 `undone`。
- 如果开始撤销前其中一个对象已撤销，合并撤销返回 `changed`。如果清单已撤销而手记被用户接管，流程立即停止，保留用户编辑。需要继续处理剩余对象时，单独核实并再次征得用户许可。两个对象的变更可能只完成一项。

## 复验

Linux 下从仓库根目录执行。需要 Rust 稳定版、Python 3 和常规桌面构建依赖。单独测调度器时可以将最后一行的目录换成只含 `tandem-tasks` 和 `aci-manager` 的构建目录。

~~~sh
./build.sh --agent
cargo test --locked --release --manifest-path services/task-actions/Cargo.toml
python3 -B services/task-actions/test.py apps/desktop
~~~

只测试 ACI 调度也可以直接在 Linux 上构建两个二进制。以下命令从仓库根目录运行，使用同一个输出目录。

~~~sh
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/services/task-actions/target}"
cargo build --locked --release -j 2 --manifest-path services/aci/Cargo.toml -p aci-manager
cargo build --locked --release -j 2 --manifest-path services/task-actions/Cargo.toml
cargo test --locked --release -j 2 --manifest-path services/task-actions/Cargo.toml
python3 -B services/task-actions/test.py "$CARGO_TARGET_DIR/release"
~~~

脚本分别启动三种模式的真实私有管理器、客户端和提供方。每个正常结束的会话都核对准入名单、实际注册、UDS 调用记录、调用方和动作顺序。测试覆盖单手记、单清单、合并创建、第二项失败、重启补建、用户接管、逆序撤销、写入中断、[日历提醒](CALENDAR.md#复验)和[跟进清单](FOLLOWUP.md#复验)。重启时使用新的控制器和管理器，由模拟的 Qt 端回答已存对象状态。实际 UI、授权和磁盘存储仍需桌面联调。
