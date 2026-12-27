# 出行备忘 · 可核对的清单副本

[reviewable_inbox.py](reviewable_inbox.py) 是可选的本机应用示例。它使用现有 ACI v1 协议、Rust `aci-manager` 及 Python 标准库。清单契约 `tandem.checklist.v2` 保留[原有三个动作](INBOX.md)，增加 `read_copy@1`。用户可以检查自己改过的副本，即使项目数量没变。原来的本机待办和 Markdown 清单无需升级。

## 离线复验

在 Linux 上使用 Python 3.11 或更高版本，从 ACI 仓库根目录执行。第一条只做单元测试。第二条同时使用已经编译的管理器，参数为包含 `aci-manager` 的目录。

~~~sh
python3 -IB sdk/python/test_reviewable_inbox.py
python3 -IB sdk/python/test_reviewable_inbox.py "${CARGO_TARGET_DIR:-target}/release"
~~~

测试使用一次性目录及合成清单。集成测试只开放私有 Unix 套接字，分别授予读写和只读权限，验证应用登记、动作签名、拒绝写入、人工改字、旧版本拒读及改后可核对。测试专用的解释器副本仅在本次私有会话中获准。不要在常用管理器中准入共享解释器。

## 提供方布局

支持 v2 的桌面宿主可从 `/usr/lib/tandem/checklists/net.example.Travel/` 读取经管理员审核的应用包。以下示例仅在新临时目录准备包，便于检查内容。

~~~sh
stage=$(mktemp -d)
pkg="$stage/net.example.Travel"
mkdir "$pkg"
cp sdk/python/reviewable_inbox.py "$pkg/provider.py"
digest=$(sha256sum "$pkg/provider.py" | cut -d' ' -f1)
printf '{"id":"net.example.Travel","name":"出行备忘","profile":"tandem.checklist.v2","sha256":"%s"}\n' \
  "$digest" > "$pkg/app.json"
printf '%s\n' "$pkg"
~~~

系统包内仅有这两个文件。注册目录、包目录及文件应由 root 持有，禁止组或其他用户写入，不经过符号链接。宿主启动时把核验过的 `provider.py` 和宿主自带的 `inbox.py`、`tandem_aci.py` 放到同一私有目录，使用专用运行器调用 `-IB provider.py serve /绝对路径/应用私有目录`。脚本连接 `XDG_RUNTIME_DIR` 指定的现有管理器。也可按 [inbox.py 的控制台用法](INBOX.md) 将脚本名换成 `reviewable_inbox.py`，使用 `list` 和 `edit` 管理同一份专用数据。

使用独立的、归当前用户所有的 0700 目录。首次创建时才会按原应用逻辑初始化 0600 的 `inbox.sqlite3`。注册、探测、查询状态及读取副本均不会初始化数据库。应用包按登录用户身份运行，安装前需审核源码，不能依赖登记或文件摘要限制脚本访问用户数据。

## 只读核对

1. 在临时环境发现目标并核验 `APP`、`MANIFEST` 与应用包绑定。读写客户端可见 `create`、`get_status`、`undo`、`read_copy`，只读客户端仅可见 `get_status` 和 `read_copy`。检查实际可见动作的签名和登记代次。仅支持旧契约的应用不提供核对正文功能。
2. 用户确认查看指定应用内的一份副本后，用独立的只读会话获取该 `op_id` 的状态。回执与版本仅用于核对记录，持有它们不能代替用户授权。管理器的读取权限覆盖该会话可见的读取动作，限制在单份副本的责任由可信宿主承担。
3. `read_copy` 是全局只读动作，版本为 1。输入与 `undo` 完全相同，传入 `op_id`、`receipt` 和 `expected_version`，无需重发标题或条目。成功结果在原五个字段上增加 `title` 和 `items`。应用在同一个只读 SQLite 快照里核对记录、回执、版本、状态及内容格式，并检查未编辑副本的原始摘要。只返回 `created` 或 `changed`。缺失或归档时拒绝读取，回执或版本不符时也不返回正文。
4. 宿主再次查询状态，核对五个字段、项目数量、文本边界及前台上下文，再按纯文本展示。快照只代表读取时刻。切换应用、换代、取消或用户再次编辑后，应丢弃迟到结果，重新取得授权。不要记录正文、令牌或回执，也不要把核对结果发送给模型。人工编辑后仍受原应用的撤销保护，核对不会自动归档、覆盖或同步清单。

本示例复用 v1 的 SQLite 内部接口及规范化 JSON 格式。更新宿主自带的 SDK 后需重新执行上述测试。与原应用相同，数据库保存本地明文，不能用它证明拥有该目录写权限的人没有篡改记录。
