# tandem OS 4.0 · 验收边界

这一版重点验证进程拆分、重连和真实桌面对接。环境为 Linux x86_64 的隔离临时用户目录，图形测试使用独立的 Sway / Wayland 会话和 Qt 软件渲染。本页为实测记录，文件描述符数量和耗时会随机器变化。

| 检查项 | 本次结果 |
| --- | --- |
| 单元与本地通信 | systemd-analyze --user 校验两对单元，systemd-socket-activate 传入真实的监听描述符。没有修改正在使用的登录会话 |
| C++ 索引 | 75 次连接与查询前后打开的文件描述符均为 12 个。空闲 2 秒写入字节和写调用增量为 0。单写者、不同客户端的同名查询、范围校验、暂停、刷新、退出重启、缓存恢复和清除通过 |
| Go 网关 | Go 测试及 vet 通过。500 次状态查询和 6 次规则生成前后描述符均为 6 个。空闲 3 秒无写入，长测确认约 90 秒后退出 |
| 文管与搜索 | 临时目录真实复制、还原、权限、中文 OCR、拼音、图片相似度、目录监听和重新索引通过。浅色 QML 桌面连续 50 次预览，描述符 20 到 20。索引进程退出重启后桌面重连，重开桌面仍保留索引范围 |
| 流式生成 | 本机 SSE 测试源接 Go 网关再接 QML，生成、固定、展开、编辑、重新固定、重启后历史恢复通过。拒绝错窗口更新和截断流 |
| C++ 语义进程 | 使用微型 ONNX 算子图，真实 CPU 运行时。24 次重开、1000 次请求、取消与回退通过。工作进程描述符 4 到 4，空闲 3 秒没有 I/O 或 CPU tick 增量，约 45 秒后释放进程和管道 |
| 回归演练 | ACI 上下文原型回放和 Plymouth 临时目录安装检查通过 |

## 在源码中重跑

先按照根目录 README 构建并执行 ./scripts/check.sh。完整的图形测试和较慢的可选检查需单独运行。使用专用测试会话，逻辑分辨率建议 1440 × 810。保持测试窗口在前台。语义测试另需 libonnxruntime-dev。

~~~bash
python3 services/wish-gateway/check-activation.py apps/desktop/tandem-wish-gateway --wait-idle
cd apps/desktop
python3 -B tests/files.py light --service --stress
python3 -B tests/files.py dark --service
python3 -B tests/stream.py --go
TANDEM_TEST_IDLE=1 ./tests/semantic.sh
~~~

## 上机前还需检查

- 未在目标机器安装或启用登录服务。需要实际登录、重启、休眠恢复、用户管理器策略、日志限速及回滚演练。
- 未用生产密钥或外部模型，也没有随包提供训练权重。上述结果不代表模型生成质量、向量召回率、真实推理耗时或显卡性能。
- 同一 UID 内没有强制按应用隔离。ACI Manage、MCP 接入和 Bubblewrap 沙盒未作为生产服务交付。
- 这些计数是短期采样，不能代替长时稳定性测试。旧版桌面验收记录在 apps/desktop/ACCEPTANCE-3.md 和 ACCEPTANCE-2.md。
