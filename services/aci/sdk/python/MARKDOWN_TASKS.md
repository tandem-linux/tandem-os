# Markdown 清单

应用 `org.tandem.Markdown` 在本机保存可直接编辑的 UTF-8 清单。它与 [本机待办](INBOX.md) 使用相同的三个全局 v1 动作和回执格式。宿主应在创建前展示应用名称、实际标题和全部未完成项，单独取得用户确认。撤销也要先核对状态和回执，再取得确认。

在 Linux 和 Python 3.11 以上环境中，从 `sdk/python` 目录运行。第一行只用临时数据做离线测试。第二行连接当前 `XDG_RUNTIME_DIR` 下已运行的 ACI 管理器。需要宿主单独准入受信任的提供方及客户端，避免为通用 Python 解释器开放权限。

~~~bash
python3 -IB test_markdown_tasks.py -v
python3 -IB markdown_tasks.py serve "$HOME/Documents/Tandem"
~~~

目录参数必须是独立的绝对路径，不能经过符号链接。启动及首次 `get_status` 不创建目录或文件。`create` 才创建缺失目录，专用目录须归当前用户所有、权限为 0700。不要将其他应用的数据目录传给此命令。

- `create(op_id, title, items)` 在目录中生成 `<op_id>.md`，权限为 0600。标题最多 72 字，1 至 150 项，每项最多 90 字。标题和项目按单行纯文本处理，转义 Markdown 和 HTML 特殊字符。重复提交同一操作只核对现状，内容不同会拒绝。
- `get_status(op_id)` 返回操作编号、状态、回执、版本和原始项目数。用户可直接编辑、勾选或移走文件。检测到修改、替换或丢失时返回 `changed`，不会重新生成文件。状态核对不会改写 Markdown。检测到接管或归档完成时，应用在已有的私有回执中记下最终状态，以后恢复原文也不会重新允许撤销。
- `undo(op_id, receipt, expected_version)` 只将核验通过的原文件移到 `archive/<op_id>.md`。已有同名目标时拒绝覆盖。归档成功返回 `undone`，保留原回执和文件。

保留隐藏目录 `.state`，其中的 SQLite 数据库保存回执和文件核对信息。应用使用目录锁串行处理请求，在发布或归档前提交操作记录，再通过 Linux `renameat2(RENAME_NOREPLACE)` 移动文件。需要支持该操作的同一本地文件系统。中断可能留下未发布的暂存文件。重新连接后先用原 `op_id` 核对，别自动重发写请求。请勿在归档期间同时编辑文件，普通编辑器不会使用应用的目录锁。
