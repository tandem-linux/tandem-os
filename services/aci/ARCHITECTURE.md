# tandem 的 ACI 接入边界

## 验收条件

- 六个 Rust 包和现有非图形示例脱离 GPUI、快捷指令编辑器及私有配置独立构建，锁定依赖与原主分支一致。
- 保留原有 D-Bus、UDS 及 MCP 公开接口。私有会话中验证注册、发现、调用、断开恢复和默认拒绝。
- 用独立的只读提供方解释 tandem 的应用能力清单。明确标识尚未上线的能力，不触发文管或桌面的实际操作。
- 安装、测试和打包不写用户的真实策略、服务或凭据。保留旧应用与上游仓库。

## 接口

manager 统一管理策略与调用，sdk 封装应用协议，protocol 定义契约，uds 处理本机传输。
CLI 和 MCP 只使用 SDK。现有提供方保留为可选源码，默认不注册。

## 两条已经验证的路径

1. 只读能力目录。aci-cli 连接私有的 aci-manager，按需启动 tandem-catalog。它只发布 list_functions。四项原型操作都是声明，返回 callable=false。
2. 在线选区数量。测试程序在临时 HOME 下启动真实 tandem Qt 桌面与独立的 aci-manager。MCP 客户端依次使用 search_apps、list_actions、describe_action、call_action。常驻示例提供方通过私有的双向管道向测试驱动查询一次当前状态。驱动在本机查询 QML 自带的测试接口并检查前台窗口、模拟目录、覆盖层和选区。返回字节只可能是有效数量或不可用标记，后者不作为数量返回。没有缓存选区。

~~~text
MCP 客户端 → aci-mcp → aci-manager → tandem-selection-demo
                                             ↓ 请求选中数量
                               测试驱动 → Qt 文管的测试接口
                                             ↓
                                   仅返回数量或不可用
~~~

工具层没有外部模型。本例的 Python 驱动控制临时测试窗口，能在本机访问该测试窗口的快照。该接口不应在正式桌面上开放给 Agent。实际使用时需由文管在进程内提供受限结果，移除测试驱动和 --inspect。

## 进入正式桌面之前

- 复用同一会话的管理器。默认 D-Bus 服务名是 org.tandem.Aci1。显式 UDS 由管理器自行绑定 $XDG_RUNTIME_DIR/aci/manager.sock。同一用户会话内只保留一个管理器端点，不要重复拉起争夺总线名。当前实现没有接收 systemd 传入的监听描述符，不能照搬索引服务的 socket 单元。
- 注册来源和调用权限分开控制。上游限制提供方 ID 与可执行文件，支持验证文件摘要。客户端通过可执行文件或令牌取得读写权限。应用不能仅凭 Invocation 判断最终用户或 Agent 身份。入口必须独立校验会话和动作权限。
- 同 UID 的访问限制无法隔离同一账户中的不可信程序。上游按需命令仍以该用户权限执行。用户可写的策略文件和访问令牌须独立保护。需要针对一个选区、一个对象或一种动作授权时，在受信任边界引入短期引用、本机确认、过期撤销和版本验证。
- 原型 getSelection 的选区引用、previewPhotoCard、pinPhotoCard 和 undoPin 还没有成为可执行的系统动作。上游支持 read、write 及 global、instance。不能简单把 local-confirm、undo 等效果映射为通用写权限。
- system-window 和部分显示操作依赖 X11 工具，Wayland 下要通过合成器或自有窗口模型适配。system-files 允许指定路径，验证用户选择范围之前应保持禁用。测试只对合成样本运行，不给模型授权磁盘写入。
