# MCP 关闭前的工具变化通知

这次独立实验在 22 个受控的关闭过程中捕获到了同一种无载荷通知。20 个未变更的对照连接在完成响应后直接到达 EOF。所有 42 个真实 `aci-mcp` 进程均正常退出。[预览十](PREVIEW-4.1.10.md) 的一次并发运行只记录了还有未读字节，原始内容未保存，无法确定那次消息的类型。

## 复验

在 Linux 上准备 Bubblewrap、/usr/bin/python3 3.11 或更新版本及可信的三个 Rust 构建产物。内核需允许新建用户、挂载、网络与 PID 命名空间。从主仓执行以下两组命令，构建目录可替换为自有 release 目录。

~~~sh
python3 -IB apps/desktop/tests/mcp-end.py --rounds 10
python3 -IB apps/desktop/tests/mcp-end.py --aci-bin services/aci/target/release --rounds 10
~~~

[测试脚本](../apps/desktop/tests/mcp-end.py) 默认执行一轮变更、一轮新连接对照和一次管理器退出。每增加一轮，只增加变更和对照各一次。测试创建独立的 Bubblewrap 环境，只读挂载必要的系统运行库、程序、脚本与三份二进制，清空环境变量，使用私有 tmpfs、HOME 和 Unix 域套接字。只启动自己的 `aci-manager --uds-only`、`aci-cli` 和 `aci-mcp`。沙盒创建失败就停止。无宿主显示、D-Bus 会话、外部网络、提供方或用户文件。策略仅给固定路径和 SHA-256 的测试桥接程序授予读取权。没有客户端令牌和写授权。

## 同步方式

1. stdio 客户端用 MCP 2025-06-18 完成初始化，验证 `tools.listChanged`，发送 `notifications/initialized`。初始只能发现空列表，`search_apps` 返回 `AccessDenied`。
2. 在同一连接内用私有策略和 `aci-cli reload` 依次授予读取、撤销、再授予读取。每次先消费一条真实变化通知，再检查 `tools/list` 和 `search_apps`。工具数按 0 → 4 → 0 → 4 变化。授权时四个工具均标为只读，查询返回空应用集合。撤权时再次拒绝调用。
3. 最后一次撤权时保持 stdout 未读，用 `select` 等待可读，然后关闭 stdin，逐字节保存剩余帧，读到真实 EOF 并等待进程退出。另起新连接确认默认策略依然拒绝读取，关闭后必须没有尾部。每组额外在有读权时结束私有管理器，按相同方式核验桥接进程退出。
4. stdout 读取有长度与时间上限。必须收到预定条数且每行以 LF 结束。只接受 JSON-RPC 2.0 的 `notifications/tools/list_changed`，允许省略 params 或使用空对象。16 种负例覆盖多余帧、请求编号、结果、错误、重复字段、未知字段、非空参数、null、缺少换行、额外字节与无效 JSON 等情形。任何超时、异常帧或非零桥接退出码都会失败。

## 本次采样

| 二进制目录 | aci-mcp SHA-256 前 12 位 | 撤权后 1 帧 | 新连接 0 帧 | 管理器退出后 1 帧 |
| --- | --- | --- | --- | --- |
| apps/desktop | a16a20af04db | 10/10 | 10/10 | 1/1 |
| services/aci/target/release | 177964d884b2 | 10/10 | 10/10 | 1/1 |

22 次非空尾部都为下面这行 UTF-8，末尾含一个 LF，共 62 字节。SHA-256 为 `994a90bec56d72e666de3121c4b8b88c1c90c3232b05a1047dbd257c90c84526`。测试输出逐次记录转义前的字节数、可还原的原文、哈希和退出码。

~~~json
{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}
~~~

这里主动等到 stdout 可读再关输入，验证已排队的真实通知与 EOF 的先后顺序。结果不能推算桌面突然退出时的通知概率，也不保证所有变更都能在任意时序送达。实验未经过 Qt 登录桌面、窗口提供方、转发代理或用户批准流程。完整宿主退出另见 [进程退出回测](AGENT-REAL-EXIT.md)。[服务端源码](../services/aci/crates/aci-mcp/src/main.rs) 为较新的订阅式 MCP 协议提供另一条路径，本次只验证上述协议版本。
