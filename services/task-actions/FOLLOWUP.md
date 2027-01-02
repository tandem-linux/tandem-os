# 从第三方副本另存跟进清单

桌面宿主在前台核对副本，用户选择要另存的项目。桌面宿主为新清单生成独立的 `task` 和 `revision`，用设置了 `XDG_RUNTIME_DIR` 的会话启动 `tandem-tasks --followup`。两项引用都使用标准小写带连字符的 UUIDv4。禁止复用原任务的编号。

同目录的 `aci-manager --uds-only` 只准入当前调度器的路径和摘要。唯一的提供方 `org.tandem.Lists` 复用原有的全局 v1 动作 `get_status` 和 `create`。调度器核对登记代次、读写属性和参数契约后移除套接字入口。此模式不能调用撤销、图片索引、手记、日历或第三方应用。

## 调用顺序

遵循[管道约定](README.md#管道约定)。每条命令只包含 `op`、`task` 和 `revision`。以下的 `状态/数量` 对应 `status` 和 `count`。跟进模式的数量必须为 0，选择内容、标题、来源、应用绑定和写入许可均留在桌面宿主。

| 命令 | 回调桌面宿主的顺序 | 正常结果 |
| --- | --- | --- |
| `preview_followup` | `lists.get_status` 回答 `missing/0` | `ok/0` |
| `create_followup` | `lists.get_status` 再次回答 `missing/0` → `lists.create` 回答 `created/0` → `lists.get_status` 复核为 `created/0` | `created/0` |

预览仅确认新编号可用。桌面宿主须向用户展示完整标题和所选项目，取得单独确认后再发送创建命令。写回调中还须核对前台会话、同一份预览和当前存储，消费一次性许可后才能写入。每条管道至多预览一次并创建一次。

## 失败与恢复

- 预览和写前检查遇到已有、已修改或已撤销的清单时返回 `stale/0`。重复预览、替换编号、改换操作或重复创建也会失去写入资格。普通任务和日历命令均不适用。
- 桌面宿主可在写前回答 `denied/0`、`stale/0`、`cancelled/0` 或 `failed/0`。关闭面板、失焦或锁屏时撤销许可并关闭管道。关闭管道不会撤回已保存的清单。
- 创建回调报告 `unknown/0` 时只复查状态。只有复核为 `created/0` 才算成功。复查矛盾、创建期间断线或未收到结果时，应按结果不明处理，禁止自动重试或换编号重建。
- 重启后通过任务中心的无参数模式查询 `list_status`。只有清单依然为 `created` 且用户单独确认，才能调用 `undo_list`。原清单和第三方副本独立保留。

## 复验

准备好工程的离线依赖后，在 Linux 仓库根目录运行以下命令。脚本为每次会话创建私有目录，核对真实管理器的注册和调用日志，模拟桌面宿主的确认、拒绝、接管、断线与重启，不访问实际清单。

~~~sh
export CARGO_TARGET_DIR="$(mktemp -d)"
cargo build --locked --offline -j 2 --manifest-path services/aci/Cargo.toml -p aci-manager
cargo build --locked --offline -j 2 --manifest-path services/task-actions/Cargo.toml
cargo test --locked --offline -j 2 --manifest-path services/task-actions/Cargo.toml
python3 -IB services/task-actions/test.py "$CARGO_TARGET_DIR/debug"
~~~
