# 搜索、复核和手记草稿

`tandem-tasks` 由 Qt 桌面按需启动。它用 Rust ACI SDK 在单独的 `aci-manager --uds-only` 中注册三个提供方，发现动作并锁定注册代次。每次调用都经管理器调度到提供方，提供方再通过继承的管道向 Qt 请求实际操作。三个提供方与调用方在同一个 Rust 进程内，用户授权、实际搜索、图片选择和手记存储由 Qt 持有。

| 提供方 | 动作 | 桌面负责的操作 |
| --- | --- | --- |
| org.tandem.Index | `search` | 用本次授权和本机查询检索，返回状态和数量 |
| org.tandem.Review | `show` | 在当前任务中显示可修改的选择列表 |
| org.tandem.Notes | `create_draft`、`get_status`、`undo` | 核对一次性许可和对象版本，保存、核实或撤销手记 |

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

一次只提交一个命令。每次 `call` 需在 12 秒内回复相同序号，用户复核在两条命令之间进行，无需保持一次调用在途。

- 检索无结果时直接返回 `empty`。非空时自动请求复核，用户可在 Qt 修改选区。重新检索使用新的引用。
- 本机确认后才发送 `create`。保存和撤销成功后，工具会再次请求 `notes.get_status`。重复提交已创建的任务只查询状态。更改后的手记返回 `changed`，保留用户编辑。
- 断线或结果不明时，以原任务 ID 发 `status` 核对手记，不能自动重放写操作。新连接只有查到 `created` 才可申请 `undo`，桌面需重新检查用户意愿和对象状态。
- 命令之间可以发 `cancel` 丢弃当前复核。进行中的调用可由 Qt 回答 `cancelled` 或关闭管道。结束连接不会撤销已经确认的更改。

## 复验

Linux 下从仓库根目录执行。需要 Rust 稳定版、Python 3 和常规桌面构建依赖。单独测调度器时可以将最后一行的目录换成只含 `tandem-tasks` 和 `aci-manager` 的构建目录。

~~~sh
./build.sh --agent
cargo test --locked --release --manifest-path services/task-actions/Cargo.toml
python3 -B services/task-actions/test.py apps/desktop
~~~

脚本使用真实管理器、客户端和三个提供方，检查管理器的调用记录。脚本模拟 Qt 应答，桌面操作需要另做联调。
