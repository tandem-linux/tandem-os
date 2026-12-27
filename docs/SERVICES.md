# tandem OS 4.0 · 后台服务手册

面向 Debian 13 amd64。这里的 systemd 指每位登录用户自己的服务管理器。两组服务独立可选，安装包仅提供单元文件。应用安装到 /opt/tandem，单元文件安装到 /usr/lib/systemd/user。无需 root 运行桌面，系统不要求启用 linger。

| 工作 | 语言及入口 | 什么时候运行 |
| --- | --- | --- |
| 文件索引 | C++17、Qt Core、SQLite，services/indexd | 启用套接字后，桌面首次连接时启动。桌面退出后继续监视已授权的目录，暂停或清除在文管内完成。停止服务可释放进程 |
| 许愿网关 | Go，services/wish-gateway | 仅主动接入时按请求启动。无连接约 90 秒后退出。无外部模型时调用 Node.js 运行固定规则 |
| 向量编码 | C++17、ONNX Runtime，workers/semantic | 由索引器按需拉起，空闲约 45 秒退出。没有权重也能进行普通搜索 |
| 桌面与窗口 | C++、QML，apps/desktop | 窗口、菜单、通知、控件和授权提示依附图形会话。音量、网络等访问现有系统服务 |

## 安装和启用

**搜索与索引 R2**　桌面和独立索引服务需要成对升级。先退出旧桌面并停止旧索引服务，再启用同版程序。R2 使用本地协议 v2，旧版握手不会进入查询阶段。只更新便携包不会替换已安装的 systemd 单元。首次体验可在独立 Wayland 会话中运行 `TANDEM_INDEX_MODE=embedded ./run.sh --offline --fresh`。

服务的 revision 用于确认客户端依据的索引状态仍有效，服务重启会使未提交的请求过期。grantId 标识目录授权，有效的 R1 授权可以在重启后恢复。仅有路径的旧配置需由用户重新选择。两项标识只在桌面与索引进程间使用，不能代替登录身份或系统访问控制。

升级前关闭旧版桌面，尤其是还没有索引写入锁的 3.x。旧的桌面配置和索引会被沿用。需要时先备份个人配置与数据。只装便携包的用户可以直接启动，内置索引与本地许愿不依赖 systemd 单元。下列命令适用于完整 Debian 安装包。

~~~bash
sudo apt install ./tandem-os_4.0.0-1_amd64.deb
systemctl --user daemon-reload
# 只需要搜索时只执行第一条 enable
systemctl --user enable --now tandem-indexd.socket
systemctl --user enable --now tandem-wish-gateway.socket
systemctl --user list-sockets 'tandem-*'
TANDEM_WISH_URL=unix /opt/tandem/run.sh --windowed
~~~

1. 索引模式在桌面启动时选择。默认 auto，检测到 $XDG_RUNTIME_DIR/tandem/index.sock 时连接服务，否则使用内置模式。在文件应用的索引设置里选样本文件夹并确认范围，等待就绪，再用 Ctrl+K 搜索。启用套接字前如果已经运行了桌面，请先退出再重开。
2. TANDEM_INDEX_MODE=service 强制使用后台，断线后异步重连。TANDEM_INDEX_MODE=embedded 强制使用内置实现。两种方式共用同一实现与写入锁，切换回内置模式前先退出旧客户端并停掉索引服务。--fresh 使用内存索引，跳过用户索引服务。--inspect 默认使用内置索引。
3. 许愿网关通过 $XDG_RUNTIME_DIR/tandem/wishes.sock 接收请求。只启用套接字不会改变桌面的默认生成方式。启动桌面时明确设置 TANDEM_WISH_URL=unix 才会使用它，且要求安装 curl。--offline 会强制走桌面本地规则。初次验证可输入「做一个出行清单」，再输入「加一个倒计时」。有请求时查询服务状态。
4. 如果只是升级已经启用的包，请退出旧桌面，停止旧服务和套接字，再安装和重载，最后按需启动套接字，避免新旧进程混用。

## 配置与权限

服务从 systemd 用户管理器取得环境。改变桌面进程的临时变量不会回溯修改已启动服务的配置。默认配置目录为 ~/.config/tandem，若设置了 XDG_CONFIG_HOME 则使用对应的目录。可按需创建其中一份文件，权限设为 0600，目录设为 0700。文件内只用每行一个变量赋值，路径使用绝对路径。不要提交真实配置。

- indexd.env 可以设置 TANDEM_SEMANTIC_DIR，指向已按 SEMANTIC.md 准备好的可信模型目录。包内有 C++ 推理程序，运行还需 libonnxruntime1.21。模型权重单独管理。索引和桌面的配置、缓存目录必须一致。
- wish.env 可设置 TANDEM_MODEL_URL、TANDEM_MODEL_NAME 和可选的 TANDEM_MODEL_API_KEY。URL 是完整的 chat/completions 地址，仅限 HTTPS 或回环 HTTP。未指定上游时网关需要 Node.js 18 以上。密钥仅留在服务端。开启模型后，提示词、目标窗口标识、组件、字段及可选标题会离开桌面，请先确认提供方和数据范围。
- 变更配置后，对正在运行的对应服务执行 systemctl --user try-restart tandem-indexd.service 或 systemctl --user try-restart tandem-wish-gateway.service。未运行的服务会在下次激活时读取配置。

两个套接字默认权限为 0600，创建父目录时设为 0700，服务检查调用者 UID。默认不监听 TCP 端口。单元启用 NoNewPrivileges、失败重启、日志限速和资源上限。索引限制为 AF_UNIX，网关为模型调用保留网络能力。用户级 systemd 的部分隔离选项依赖主机内核和用户命名空间支持，需要在目标机复核。

**信任边界是系统账户。** 同一用户下的其他进程仍可能访问套接字和用户数据。不要把套接字或私有目录传给不可信程序。ACI 授权、按应用鉴权和 Agent 沙盒仍处于实验阶段。文管操作会修改真实文件，--offline 和 --fresh 都不能提供磁盘隔离。

## 检查与退回

~~~bash
systemctl --user status tandem-indexd.socket tandem-wish-gateway.socket
systemctl --user status tandem-indexd.service tandem-wish-gateway.service
journalctl --user -u tandem-indexd.service -u tandem-wish-gateway.service -n 30 --no-pager
~~~

无请求时看到 socket 为 active、service 为 inactive 属于正常现象。连接失败先看用户管理器、套接字权限和配置路径。写锁被占用时先查旧进程，避免手工删除锁文件。

退回内置模式或卸载前，先退出所有相关客户端，再按需要停用对应条目。以下命令同时停用两组。不会删除用户数据。

~~~bash
systemctl --user disable --now tandem-indexd.socket tandem-wish-gateway.socket
systemctl --user stop tandem-indexd.service tandem-wish-gateway.service
env -u TANDEM_WISH_URL /opt/tandem/run.sh --windowed
~~~

要删除索引数据，先在文件应用的索引设置里显式清除。卸载及登录会话回退另见 SESSION.md。使用源码目录时，上述应用文档位于 apps/desktop/。
