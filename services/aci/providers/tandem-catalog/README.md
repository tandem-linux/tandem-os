# tandem OS 只读目录接入

应用标识 `org.tandem.Catalog`。唯一可调用的动作是 `list_functions`，使用全局范围、只读权限，参数为 `{}`。结果含 `status`、`count` 和 `functions`。

四条记录来自编译时的静态原型清单，均标记为 `callable: false`。记录中的 `effect` 和 `scope` 描述未来操作，不会授予权限。此提供方不读取用户文件、屏幕或活动选区，也不执行固定卡片、撤销等动作。

## 独立复验

在 ACI Rust 工作区根目录执行。测试使用私有临时目录、真实的 UDS 管理器、按需注册和 CLI 只读授权。无需图形界面、模型或现有用户配置。

~~~sh
cargo build --locked --release -p aci-manager -p aci-cli -p tandem-catalog
cargo test --locked -p tandem-catalog
python3 providers/tandem-catalog/smoke.py target/release
~~~

若已运行管理器并在策略中放行该程序、赋予 CLI 只读访问权，可在同一用户会话中手动验证。UDS 模式使用下列命令。使用 D-Bus 时省略第一行并确保没有设置 ACI_TRANSPORT。

~~~sh
export ACI_TRANSPORT=uds
target/release/tandem-catalog --aci-register
target/release/aci-cli list-actions org.tandem.Catalog
target/release/aci-cli invoke org.tandem.Catalog list_functions '{}'
~~~

## 同步原型

应用声明的权威来源是 tandem OS 仓库中的 `experiments/aci/app-functions.json`。修改后先复核可公开的名称和描述，再从 tandem OS 根目录同步并重跑测试。若条目变化，检查并更新单测与集成测试中的预期值。

~~~sh
cp experiments/aci/app-functions.json services/aci/providers/tandem-catalog/app-functions.json
~~~

此副本让 ACI 工作区可以单独构建。不要在清单里保存凭据、用户数据或运行时对象引用。
