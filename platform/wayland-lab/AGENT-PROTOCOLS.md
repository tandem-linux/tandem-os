# Rust 窗管与 Agent 协议核对

**身份仍待确认。** 目前线索是 GitHub 上的 Rust 窗管，能向 Agent 提供接口。OTTO、Plance／Plancy 的拼写不确定。已核实的几个项目分别符合其中一部分。没有足够依据把它们认定为同一项目，也没有证据将窗管接口称为 ACP。以下依据公开源码与协议定义整理，不依赖第三方生成的摘要。

## 候选窗管

| 项目 | 实际接口 | 对 tandem 的意义和边界 |
| --- | --- | --- |
| [niri](https://github.com/niri-wm/niri) | [v26.04 的 niri-ipc](https://github.com/niri-wm/niri/blob/v26.04/niri-ipc/src/lib.rs) 使用 NIRI_SOCKET。Unix 流套接字传逐行 JSON，支持 FocusedWindow、Windows 和 EventStream。动作与读取共用接口 | 适合做只读焦点验证。窗口对象可能带标题和 PID，多次请求之间状态会变化。只允许本机可信适配器持有套接字。禁止把原响应或 IPC 能力转交模型 |
| [Pinnacle](https://github.com/pinnacle-comp/pinnacle) | Rust / Smithay。通过 [PINNACLE_GRPC_SOCKET](https://github.com/pinnacle-comp/pinnacle/blob/main/api/rust/src/lib.rs) 访问 [WindowService](https://github.com/pinnacle-comp/pinnacle/blob/main/api/protobuf/pinnacle/window/v1/window.proto)，可单独查询 GetFocused、GetLayoutMode、GetAppId | 更利于按字段取数，可避开 GetTitle。应用标识不能证明归属，分次查询也没有原子快照保证。服务还提供写操作，必须隔离连接 |
| [COSMIC](https://github.com/pop-os/cosmic-comp) | 独立的 Wayland [顶层窗口信息](https://github.com/pop-os/cosmic-protocols/blob/main/unstable/cosmic-toplevel-info-unstable-v1.xml)和[窗口管理协议](https://github.com/pop-os/cosmic-protocols/blob/main/unstable/cosmic-toplevel-management-unstable-v1.xml) | 只读实验可仅绑定信息协议，另行按协议版本解析顶层窗口事件。信息接口仍可能含其他应用的元数据，须在可信代码内过滤 |

三者都可以研究如何读取桌面状态。上表列的是窗管接口，尚未核实其中哪一个直接提供用户所指的 Agent 协议。

## 另几个容易混淆的项目

- [computer-use-linux 的 Rust 清单](https://github.com/agent-sh/computer-use-linux/blob/main/Cargo.toml)明确描述 MCP、CLI 和多窗管适配。[agent-workspace-linux](https://github.com/agent-sh/agent-workspace-linux) 则提供可通过 MCP 访问的独立桌面。两者与「托管 Agent 工作区」的场景接近。其桌面能力范围大于 tandem 当前授权范围，本实验未安装或调用它们。
- [Plonk](https://github.com/ostapondo/Plonk) 具有窗口管理和 MCP，名称接近 Plance。上游注明 Swift 6 和 macOS，与 Rust / Wayland 线索不符。

## 为什么优先验证 niri

除协议明确外，v26.04 官方文档支持[背景模糊](https://github.com/niri-wm/niri/blob/v26.04/docs/wiki/Window-Effects.md)与[裁剪、圆角和阴影规则](https://github.com/niri-wm/niri/blob/v26.04/docs/wiki/Configuration:-Window-Rules.md)。合成器可对半透明窗口应用背景模糊，窗口也可通过 ext-background-effect 请求区域。这样 B 标题栏可以在自己的进程里绘制，后景由合成器处理。[独立玻璃实验](GLASS-NIRI.md) 已用两个 Qt 进程验证静态侧栏的模糊。常规焦点实验仍使用实色窗口。测试其他合成器时保持[关闭 xwayland-satellite](https://github.com/niri-wm/niri/blob/v26.04/docs/wiki/Configuration:-Miscellaneous.md#xwayland-satellite)。

## 已实现的只读探针

[niri-focus](niri-focus/src/lib.rs) 是独立的 Rust 库。输入是可信宿主预先建立的一条专用套接字和一个本机授权查询回调。探针不读取 NIRI_SOCKET、不提供命令行参数、不接收模型传入的窗口标识，也没有注册到 MCP。

1. 宿主需持有自己启动的存活子进程、可信的窗口绑定、当前工作区和授权版本。锁屏、失活、无授权或无法确认时返回 None。第一次检查失败时不向对端写入数据。
2. 单次查询请求是 JSON 字符串 `"FocusedWindow"` 加换行。响应最多 16 KiB，读写超时 500 毫秒。窗口必须属于实验应用 org.tandem.LabOwn，且进程、窗口、工作区均匹配，处于焦点。返回前再检查一次授权版本。
3. 仅输出 `focused_tiled`、`focused_floating` 或 `unavailable`。其他应用、未知 PID、权限变化、截断、超时及对端报错均返回同一不可用状态。对端数据可能包含其他应用标题，原始数据只在本机内存中短暂读取，探针不输出或记录原文。

独立的 [持续观察器](niri-focus/src/lease.rs) 另用一条 EventStream 连接，任何新事件都会使旧授权失效。该接口无法按应用过滤，只在私有合成器测试。

这是为第 07 项准备的协议试验，尚不授予任何窗口控制权。私有 niri 会话已验证可信对端、子进程和顶层窗口的绑定。日常宿主仍需验证登录状态、会话撤权和跨版本兼容性。PID 与 app_id 本身不足以授权。当前主桌面的多个应用共用同一个 Qt 场景，窗管通常只看见一个外层窗口，内部应用焦点仍要以 [Qt 和 ACI 的自有窗口上下文](../../docs/AGENT.md) 为准。

## 离线复验

需要 Rust edition 2024 工具链，并已缓存 Cargo.lock 列出的依赖。使用匿名 Unix socketpair 和合成回复，无需安装 niri、登录图形会话或接入模型。测试环境需允许本地套接字设置超时。

~~~sh
cd platform/wayland-lab/niri-focus
cargo fmt --check
cargo test --locked --offline
cargo clippy --locked --offline --all-targets -- -D warnings
~~~

预览十八通过格式检查、严格 Clippy、[7 项单次查询测试](niri-focus/src/tests.rs)、[10 项持续观察测试](niri-focus/src/lease/tests.rs)和 [1 项入口校验](niri-focus/tests/real.rs)。这些是离线检查，覆盖授权、焦点、工作区、身份、错误回复和超时。需要真实合成器的用例在普通 cargo test 中跳过，由[私有双平铺实验](REORDER.md)和[单窗实验](NIRI.md)显式调用。Pinnacle、COSMIC 和用户提到的原项目尚未接入。

使用真实 Sway 窗口验证同一组观察结果的方法见 [独立窗口焦点适配](FOCUS.md)。

使用实际 niri v26.04 的运行记录和复验方法见 [隔离窗口实验](NIRI.md)。
