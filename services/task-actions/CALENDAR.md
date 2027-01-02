# 本机日历提醒

桌面宿主在设置了 `XDG_RUNTIME_DIR` 的会话中启动 `tandem-tasks --calendar`。同目录的 `aci-manager --uds-only` 仅准入当前可执行文件及其摘要，只注册 `org.tandem.Calendar`。发现四个全局 v1 动作并核对契约与登记代次后，调度器移除套接字入口。无参数模式的四个提供方和日历不能在同一会话混用。

桌面宿主负责解析请求、显示预览、取得用户授权和读写日历。Rust 只接收任务和版本引用，不接收日期、时间、提醒正文或授权令牌。桌面宿主在写入回调中仍须核对当前前台会话、一次性许可和目标状态。

## 关联本机任务结果

「继续上次任务」在助手打开时记录最近的回执，提交预览时再核对。点回执的「稍后提醒」则固定该项。桌面宿主只在本机日历条目中增加 `link`，严格限定为 `taskId`、手记 `id` 和清单 `listId` 三个字符串。没有对应结果的字段为空，至少一项非空。它们与提醒自己的编号、版本、时间和正文一起参与本地改动检查。无关联提醒仍使用原格式。

显示提案和确认写入时重新核对应用存储与回执。标题作为提醒正文的一部分对用户可见。关联编号不交给 Rust 管理器。通知中心仅额外保留提醒自己的编号和版本。点击后先按这两项检查日历中的送达状态，随后在两个来源中核对完整组合。已移除、编号冲突、配对改变时停止，不选择其他同名结果。打开回执不会发起新查询，不传递原有授权。撤销只删除日历里的这一项。

## 调用顺序

| 命令 | 依次回调桌面宿主 | 条件和正常结果 |
| --- | --- | --- |
| `preview_reminder` | `calendar.preview_reminder` | 只读核对草稿，返回 `ok/1` |
| `create_reminder` | `calendar.create_reminder` → `calendar.get_status` | 同一任务和版本已预览，用户确认后创建，核实为 `created/1` |
| `reminder_status` | `calendar.get_status` | 可在新会话直接查询，返回 `created/1`、`changed/1`、`undone/0` 或 `missing/0` |
| `undo_reminder` | `calendar.undo_reminder` → `calendar.get_status` | 同一任务和版本最近核实为 `created/1`，用户单独确认撤销，核实为 `undone/0` |

表中 `状态/数量` 对应 `status` 和 `count`。以下示例中，`→` 表示桌面宿主写入调度器的标准输入，`←` 表示桌面宿主读取标准输出。桌面宿主收到第一条 `result` 后停下来等待用户确认，再发创建命令。

~~~text
← {"type":"ready"}
→ {"op":"preview_reminder","task":"t1","revision":"r1"}
← {"type":"call","seq":1,"action":"calendar.preview_reminder","task":"t1","revision":"r1"}
→ {"seq":1,"status":"ok","count":1}
← {"type":"result","op":"preview_reminder","task":"t1","revision":"r1","status":"ok","count":1}
→ {"op":"create_reminder","task":"t1","revision":"r1"}
← {"type":"call","seq":2,"action":"calendar.create_reminder","task":"t1","revision":"r1"}
→ {"seq":2,"status":"created","count":1}
← {"type":"call","seq":3,"action":"calendar.get_status","task":"t1","revision":"r1"}
→ {"seq":3,"status":"created","count":1}
← {"type":"result","op":"create_reminder","task":"t1","revision":"r1","status":"created","count":1}
~~~

每行一个 JSON 对象，输入含换行最多 1024 字节。`task` 和 `revision` 各为 1 至 96 个 ASCII 字母、数字、下划线或短横线。一次提交一个命令。桌面宿主须在 12 秒内按原 `seq` 回答每次回调，调度器对整个命令限时 32 秒。

## 取消与恢复

- 缺少预览、版本不符或重复提交写命令时返回 `stale/0`。桌面宿主可用 `denied/0` 拒绝写入，用 `changed/1` 表示用户已接管。接管后不得自动撤销。
- 关闭面板或失焦时，桌面宿主撤销许可并关闭管道。日历模式没有 `cancel` 命令。关闭连接无法撤回已落盘的操作。
- 写入结果与复查矛盾时返回 `unknown/0`。调度中断时进程尽可能报告结果后退出，预览失败为 `failed/0`，写入或状态查询中断为 `unknown/0`。没有收到结果时同样禁止重放写入。
- 重启后，桌面宿主用已保存的任务和版本引用发送 `reminder_status`。只有核实为 `created/1` 且用户再次确认，才能撤销。单次 `missing/0` 不能证明中断的写入从未执行。

## 复验

按 [Linux 构建步骤](README.md#复验) 将 `aci-manager` 与 `tandem-tasks` 放到同一目录。从仓库根目录运行 `python3 -B services/task-actions/test.py "$CARGO_TARGET_DIR/release"`。脚本用临时运行目录启动真实管理器，检查两种模式的准入名单和注册记录、读写属性、回调顺序、错误版本、用户接管、重启撤销和断线。桌面端由脚本模拟，测试不读写实际日历。
