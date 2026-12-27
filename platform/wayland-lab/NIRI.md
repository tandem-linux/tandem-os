# 在隔离环境验证 niri 的焦点接口

这里只测试用户提到的 Rust 窗管能力是否适合 tandem。无法根据「OTTO」或「Plance」唯一确定上游项目。niri 是独立验证的候选。日常桌面保持原来的启动路径，程序包不附带 niri。

两个进程的明暗侧栏对照见 [niri 玻璃实测](GLASS-NIRI.md)。

## 依赖与来源

- 使用 [niri v26.04](https://github.com/niri-wm/niri/releases/tag/v26.04)，对应提交 8ed0da44d974c32c6877d2f4630c314da0717ecb。本次分别取得标签和该提交的源码，去掉顶层目录后逐文件核对内容、链接、类型和权限。标签源码归档的本地 SHA-256 为 `134c602d8e0d53413a52d6cd58f9ce7e79a07d03288ee0a51ba1abd5db1b1ad9`。自动归档没有单列的官方摘要。
- [官方依赖归档](https://github.com/niri-wm/niri/releases/expanded_assets/v26.04) niri-26.04-vendored-dependencies.tar.xz 的 SHA-256 为 `407c525cd78710e72455c48741756857ca47dc32910a42f82cd40992a34beed6`。核对 478 个外部依赖和目录内文件，使用 Cargo.lock 指定的 Smithay 版本。
- Debian 13 的开发包使用经归档公钥验签的 trixie InRelease、软件索引和包摘要，仅解到私有目录。构建时在无网络的独立命名空间中只读挂载系统工具、源码与依赖，输出写入临时目录。未执行系统安装或修改登录配置。采用 `cargo build --frozen --offline --no-default-features --package niri --bin niri --jobs 2`，开发模式，禁用调试信息。没有启用默认 D-Bus、systemd 和录屏集成。上游 Winit 的编译特性仍含 X11 代码，实验只运行 Wayland，外层禁用 Xwayland，内层禁用 xwayland-satellite。
- 复验需要普通账户、Bubblewrap 及可用的用户命名空间、Python 3.11+、Sway、Mesa、Qt 5.15、C++17 与支持 Rust 2024 edition 的 Cargo。先确保本机缓存含 niri-focus/Cargo.lock 中的 Rust 依赖。使用已安装的正式 niri 也可运行，只有上面列出的版本属于本轮范围。

## 复验方法

~~~sh
cd platform/wayland-lab
./check-niri.sh --outer
export NIRI_LAB_BINARY="$(command -v niri)"
./check-niri.sh
./check-niri.sh --expiry
./check-niri.sh --lock
~~~

首条专门检查无头 Sway 和带 B 版公共标题栏的 Qt 客户端。第二条额外在 Sway 内以普通应用运行嵌套 niri，无须启动或替换登录会话。可选 NIRI_LAB_LIBS 指向仅包含可信动态库的目录，SWAY_LAB_PREFIX 指向包含 bin/sway 的受信任运行树，TANDEM_QT_RUNTIME 指向本地 Qt 运行库。不要将家庭目录或工作区根目录用作这些选项。

[启动器](check-niri.sh) 在私有挂载、用户、网络和进程命名空间内创建空的 HOME 及运行目录。没有传入已有的显示套接字、X11 环境、桌面服务和真实设备。[测试宿主](niri-lab.py) 只启动本次实验的两个 Qt 客户端，只有 org.tandem.LabOwn 可以获得读取权限。另一个客户端只用来观察失焦情形。宿主通过 FocusedWindow 把受控子进程与具体窗口和工作区绑定。它将预先连接的 Unix 流及自己打开的 pidfd 交给 [Rust 测试入口](niri-focus/tests/real.rs)。入口检查套接字类型、进程号、有效 UID 和内核 pidfd，读取前后复验子进程仍然存在。输出只允许三个枚举值。真实会话的锁定状态、用户授权和撤权仍由日常桌面另行处理。

### 持续观察的边界

一次性查询与 [持续观察](niri-focus/src/lease.rs) 分开测试。后者用两条独立连接进行事件订阅和焦点复核。只接受初始快照里唯一的自有前台窗口。协商和初始数据合计上限 16 KiB、500 毫秒。此后任何事件、半条数据、EOF、Qt 通知、授权通道关闭或进程退出都会让授权永久失效。焦点返回也需要重新绑定。每次读取都会向合成器查询并核对身份、授权版本和布局，空闲时测试宿主通过 poll 主动结束过期或失效的授权。

niri 的事件流没有按应用过滤，也不能保证事件与查询完全同步，因此仅在隔离的合成器中启用。事件可触发撤权，不用于建立新的授权。没有向窗口发出移动、关闭或键鼠命令。真实登录还需要认证会话和授权来源。

--expiry 额外等待平铺窗口的 30 秒有效期。--lock 需要 swaylock，在一次性命名空间内为锁屏程序挂载只拒绝认证的私有 PAM 配置。只锁内部测试合成器，检查就绪后锁屏进程仍然存活。退出时直接销毁实验环境，不输入密码，不验证解锁。

## 本次复验

私有构建的 niri SHA-256 为 `235fd51e45d4fffc0fa1487e16d7c4e1dacc48977a17becab2dffea45a74d80e`。开发构建耗时约 147 秒，未安装到系统。与 Qt 桌面的连通性测试使用软件渲染，不能外推到正式会话或显卡性能。

| 操作 | 平铺窗口 | 浮动窗口 |
| --- | --- | --- |
| 绑定受控 Qt 子进程后读取 | focused_tiled | focused_floating |
| 窗口号、工作区号或合成器进程号不匹配 | unavailable | unavailable |
| 切换至未授权的 Qt 对照窗 | unavailable | unavailable |
| 关闭对照窗、重新核对并单次授权 | focused_tiled | focused_floating |
| 自有进程结束，旧 pidfd 仍开着 | unavailable | unavailable |
| 无中间读取，切窗再返回 | unavailable | unavailable |
| 主动撤权、授权通道断开 | unavailable | unavailable |
| 内层 swaylock 就绪，等待下一请求之前 | unavailable | unavailable |

两次实测分别在空闲 30.03 秒和 30.04 秒后观察器主动失效。两个模式的锁屏实验里，500 毫秒内均未收到 Qt 失焦字节，合成器观察器已撤销旧授权，重新查询也返回 unavailable。桌面还在锁屏入口先行撤权以覆盖主动锁屏后端缺失的情况。

首次联调中，Python 设置了 socket 超时，底层文件描述符带有 O_NONBLOCK。Rust 的同步读取在 niri 回应前就返回 WouldBlock。现在在专用单次连接上恢复阻塞读写并保留 500 毫秒期限。新增非阻塞交接与延迟回复回归，另加 4 项持续授权回归，共 11 项通过。未额外放宽身份、工作区或锁定要求。集成测试默认忽略，只有显式的私有启动器会传入已连接套接字与进程句柄。

## 预览十三的首次授权检查

[持续观察器](niri-focus/src/lease.rs)核对 WorkspacesChanged 与 WindowsChanged 的一致性。目标工作区必须存在、具有非空输出、处于活动状态并拥有唯一全局焦点，活动窗口号必须对应已绑定的窗口。重复编号、同一输出同时有两个活动工作区、其他工作区声称拥有目标窗口等矛盾都会拒绝。允许另一块屏幕存在独立的活跃但未聚焦工作区。首次快照之后的事件只会收回权限。没有把工作区数据投影给读取者。

离线执行 cargo test --locked --offline --manifest-path niri-focus/Cargo.toml --lib。15 项通过。多输出首帧和 WorkspaceActivated 往返由本地套接字样本验证。嵌套 niri 只支持一个真实合成输出，使用 ./check-niri.sh --lock 另测了平铺和浮动焦点、会话锁定、连续读取与撤权。
