# 本次音量调整

桌面宿主在设置了 `XDG_RUNTIME_DIR` 的本机会话启动 `tandem-tasks --audio`。同目录的 `aci-manager --uds-only` 只准入当前调度器及其摘要，只注册 `org.tandem.Audio`。调度器发现下面四个全局 v1 动作，核对登记代次、读写属性和参数契约，再移除套接字入口。

桌面宿主负责显示原设备、当前音量和目标音量，保管全部设备信息、实际数值和用户许可，执行调整并复核结果。Rust 和 ACI 只处理[管道约定](README.md#管道约定)中的任务引用和动作结果。每条命令含 `op`、`task` 和 `revision`，同一次调整的任务和版本保持不变。`count` 只表示本次调整是否有效，取值为 0 或 1。

| 桌面命令 | 调度器依次回调桌面宿主 | 正常结果 |
| --- | --- | --- |
| `preview_volume` | `audio.preview_volume` 只读核对草稿 | `ok/1` |
| `apply_volume` | `audio.apply_volume` 回答 `created/1`，再由 `audio.get_status` 复核 | `created/1` |
| `undo_volume` | `audio.undo_volume` 回答 `undone/0`，再由 `audio.get_status` 复核 | `undone/0` |

预览成功后，桌面宿主须等用户确认才能发送应用命令。只有应用和复核结果一致才允许单独确认撤销。每次写入前，桌面宿主都应检查前台状态、原设备和音量是否仍与预期一致，并消费一次性许可。每次回调用自己的 `seq` 回答，复核与写入在同一命令内完成。

- 同一管道最多预览、应用、撤销各一次。预览后插入其他命令、更换编号或重复提交都会使剩余步骤失效。
- 设备或音量被接管时返回 `changed/1`，版本失效或用户拒绝时返回 `stale/0` 或 `denied/0`。这些情况都应停止操作。
- 回答不确定、写入和复核矛盾或回调断线时按 `unknown/0` 处理。没有收到结果也不能重试写入。失焦、锁屏或取消时，桌面宿主撤销许可并关闭管道。关闭管道不会复原音量。
- 没有独立状态查询或跨进程撤销。调度器不保存历史编号。重启后桌面宿主必须重新读取当前设备状态，生成新编号并重新取得确认，不能重放原申请。

## 离线验证

在 Linux 仓库根目录使用已缓存的构建依赖和私有目标目录。测试脚本核对真实管理器的准入、注册和调用日志，模拟桌面宿主的拒绝、接管、断线和重启，不访问音频设备。

~~~sh
export CARGO_TARGET_DIR="$(mktemp -d)" CARGO_BUILD_JOBS=2 CARGO_NET_OFFLINE=true
cargo build --locked --manifest-path services/aci/Cargo.toml -p aci-manager
cargo build --locked --manifest-path services/task-actions/Cargo.toml
cargo test --locked --manifest-path services/task-actions/Cargo.toml
python3 -IB services/task-actions/test.py "$CARGO_TARGET_DIR/debug"
~~~
