# 许愿网关

Go 1.22 及以上版本，零第三方 Go 依赖。默认仅消费 systemd 用户套接字传入的一个 Unix stream 监听 FD，检查 LISTEN_PID、LISTEN_FDS 和对端 UID。客户端配置 `TANDEM_WISH_URL=unix` 后走 `$XDG_RUNTIME_DIR/tandem/wishes.sock`。客户端处于离线模式时直接使用自身规则。

无模型配置时使用 Node.js 18+ 执行编译到二进制中的固定本地规则。提示词通过标准输入传入，子进程不继承宿主环境。模型模式读取网关服务的 `TANDEM_MODEL_URL`、`TANDEM_MODEL_NAME` 和可选的 `TANDEM_MODEL_API_KEY`。URL 是完整的 chat/completions 接口，限 HTTPS 或本机 HTTP，禁止重定向。此模式会发送提示词、窗口组件、字段、窗口标识和可选的宿主标题。选择受信任的提供方后再启用。密钥留在网关侧，不写入仓库、命令行和桌面配置。

同 UID 检查只隔离不同账户，同一账户下可访问该套接字的程序均能调用网关。不要把套接字挂载进非可信沙盒。网关只接受受限的界面生成操作，不提供系统动作授权。

## 协议与资源

- `GET /api/engine` 返回 local 或 model，以及 stream 标志。
- `POST /api/wishes` 接受 JSON。请求最多 256 KiB，提示词最多 800 个 Unicode 码点，组件最多 160 个。
- 响应按 application/x-ndjson 逐行发送。仅允许目标窗口匹配的 surfaceUpdate、beginRendering、dataModelUpdate。先验证操作和组件类别，Qt 客户端还会检查组件字段、绑定和树结构。成功以 done 结束。流中断时返回 error，客户端撤回未提交的更新。
- 最大 16 个客户端连接，最多 4 个生成任务。模型超时 45 秒，本地生成超时 6 秒。单行 128 KiB，界面输出总计最多 1 MiB。无逐请求日志。套接字模式在所有连接关闭后空闲约 90 秒自行退出。
- 开发时可显式传 `--listen 127.0.0.1:3000` 使用 TCP。此模式无 UID 检查，只用于受信任的本机开发环境，勿传入生产密钥。

## 从本目录复验

```sh
go test -buildvcs=false ./...
go vet -buildvcs=false ./...
../../build.sh --gateway
python3 check-activation.py ../../apps/desktop/tandem-wish-gateway --wait-idle
```

最后一项需要 Linux、systemd-socket-activate、Python 3 与 Node.js。它在临时目录用本地样本测试激活、关闭、FD 和空闲写入。省略 `--wait-idle` 可跳过约 90 秒的空闲退出等待。单元测试用伪造的上游流测试错误处理，不需要联网。
