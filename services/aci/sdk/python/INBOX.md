# 本机待办示例

[inbox.py](inbox.py) 提供一个可独立运行的 SQLite 待办应用。公开入口为 `APP`、`MANIFEST` 和异步函数 `serve(directory)`。它只连接当前 `XDG_RUNTIME_DIR` 中的 ACI Unix 套接字，不启动管理器、不创建授权、不访问系统手记或画室。独立控制台支持查看和手工接管，ACI 只开放下面三个全局 v1 动作。

## 复验

用 Linux、Python 3.11 以上及其标准库 sqlite3 模块。在 ACI 源码根目录执行以下命令。已构建管理器时可直接运行第二行，参数为包含 `aci-manager` 的目录。

~~~bash
cargo build --locked --release -p aci-manager
python3 -IB sdk/python/check_inbox.py "${CARGO_TARGET_DIR:-target}/release"
~~~

[check_inbox.py](check_inbox.py) 在临时目录创建独立的 HOME、配置、状态和运行目录，启动真实的 `aci-manager --uds-only`。临时策略只准入提供方和测试客户端各自的专用可执行文件副本，并核对摘要。退出时删除测试配置及所有合成数据。

已验证并发提交去重、不同内容复用 ID 时拒绝、独立进程编辑、错误回执和版本、撤销归档、提供方重启及旧登记代次被拒绝。中断测试让一个调用进程在发出请求后暂停读取回复，另一连接确认数据已提交后终止调用进程，再由新连接只读核对。测试也拒绝共享目录、符号链接和已有的不相关数据文件。

## 接入自己的本机会话

仅使用受信任的独立测试管理器。宿主为 `org.example.Inbox` 单独批准专用提供方，并为可信客户端单独配置所需的读写权限。管理器按 Linux 可执行文件身份核验。不要把共享的 Python 解释器加入白名单。测试中复制解释器仅用于短期私有环境，复制品的哈希不能证明脚本身份。实际部署需要受控应用包或专属宿主。查看 `Session.search_apps`、`list_actions` 和 `describe_action` 的真实可见结果后再允许操作。注册成功本身不代表应用已经获得准入。

以下命令从仓库根目录执行。假设 `$INBOX_PYTHON` 是测试管理器明确准入的专用解释器绝对路径，已设置该会话的 `XDG_RUNTIME_DIR`。使用新建的专用目录，保留其路径供下一次启动使用。

~~~bash
directory=$(mktemp -d "$HOME/aci-inbox.XXXXXXXX")
printf '%s\n' "$directory"
"$INBOX_PYTHON" -IB sdk/python/inbox.py serve "$directory"
~~~

`serve` 连接管理器后，若末级目录缺失，会在已有父目录下新建。数据目录必须是绝对路径、归当前用户所有、权限 0700，不能经过符号链接。文件 `inbox.sqlite3` 权限 0600。只初始化新文件，不把其他库转为待办库。连接关闭后提供方退出。下次用原目录重新启动，登记代次会改变，宿主必须重新发现并核对应用。

## 用户查看和接管

在另一个终端设置相同的 `directory`，用控制台查看当前待办。每行输出一个 JSON 对象，含标题和项目，保留在本地终端即可。只在明确请求时显示正文，不输出撤销回执。

~~~bash
python3 -IB sdk/python/inbox.py list "$directory"
python3 -IB sdk/python/inbox.py list "$directory" --all
~~~

`--all` 同时显示归档记录。将 `op_id` 和版本换成上一步实际列出的目标值。以下命令会完整替换目标的标题和项目。使用标准输入传正文，`--if-version` 可防止覆盖查看后发生的修改。

~~~bash
op_id=4f69c59a-0650-4f68-8841-cfef1b73bd8b
python3 -IB sdk/python/inbox.py edit "$directory" "$op_id" --if-version 1 <<'JSON'
{"title":"周末安排","items":["取票","带相机"]}
JSON
~~~

查看和编辑走本机 SQLite，不依赖 ACI 服务。它们不会新建缺失的库。每次手工编辑使版本递增，状态永久改为 `changed`，即使恢复原文也不能通过 ACI 撤销。已归档记录禁止编辑。

## ACI 契约

三个动作均为 `scope=global`、`version=1`。输入是封闭对象，所有列出的字段均必填。

| 动作 | 影响 | 输入 |
| --- | --- | --- |
| `create` | 写 | `op_id`、`title`、`items` |
| `get_status` | 读 | `op_id` |
| `undo` | 写 | `op_id`、`receipt`、`expected_version` |

`op_id` 为带连字符的 8-4-4-4-12 小写十六进制 UUID，由可信宿主在首次发出写请求前生成并保存。它与管理器的请求 ID 分开。标题为 1 至 72 个 Unicode 码点，数组包含 1 至 150 项，每项为 1 至 90 个码点的字符串。应用拒绝空白行、换行、控制符和双向排版控制字符。正文按原样保存，顺序和空格参与冲突检查。ACI v1 的类型声明不包含字符串长度和数组基数，应用自行检查这些限制。

成功响应固定为五个字段。例如一份新建的清单会返回以下结构。

~~~json
{"op_id":"4f69c59a-0650-4f68-8841-cfef1b73bd8b","status":"created","receipt":"6dc689aa1fbacf9cc9b5671f2ab9d803","version":1,"count":2}
~~~

- `missing` 表示当前查不到该操作，回执为空字符串，版本和数量均为 0。未创建的目标收到 `undo` 也返回该状态。
- `created` 表示未被接管，初始版本为 1。应用生成 32 位小写十六进制回执。相同操作和相同原始内容重复到达时只返回现状。不同内容复用同一 ID 时拒绝，错误详情为 `OperationConflict`。
- `changed` 表示已有手动修改，`undo` 持正确回执也只会返回当前状态。回执不匹配时拒绝，错误详情为 `ReceiptMismatch`。
- `undone` 表示已经归档，保留原回执和项目数量，版本递增。撤销需要创建时返回的回执及原版本。版本不一致时拒绝，错误详情为 `VersionMismatch`。重复提交相同的已完成撤销只返回归档状态。重放创建不能复活已归档项目。

写操作在同一个 SQLite 事务内核对记录并更新。宿主应先让用户确认发送目标和实际内容，写入后用原 `op_id` 读回状态，核对回执、版本及数量。撤销前再次核验并取得用户许可。发生中断时先查原操作，禁止自动重放。刚超时的操作可能还在提交，不能把一次 `missing` 当作未执行的证明。换代后不得复用旧审批。

数据库含明文标题和项目，依赖专用目录权限和可信的本机账户。具有此库访问权的同一用户可以手动编辑。回执用于核对操作，不能代替用户授权。测试未覆盖设备断电或磁盘故障。
