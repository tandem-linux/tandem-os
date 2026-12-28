# tandem OS · GitHub 入库和日常维护

[tandem OS](https://github.com/tandem-linux/tandem-os) 的 `main` 分支包含桌面、后台服务、平台脚本和实验。[独立 ACI](https://github.com/tandem-linux/aci) 的 `main` 与桌面仓库的 `services/aci` 按 Git 树校验。按[检出说明](LOGIN-PREVIEW.md#从哪里开始)通过 HTTPS 克隆，核对版本后即可开发。下文的离线导入步骤仅供创建独立副本时参考。

## 仓库地图

~~~text
tandem-os/
├── apps/desktop/         C++、QML、资源、桌面测试和工具
├── services/
│   ├── aci/              Rust 调度器、协议、MCP 与只读验证
│   ├── indexd/           本地索引与搜索
│   └── wish-gateway/     许愿请求和流式传输
├── workers/semantic/     可选离线推理工具
├── platform/
│   ├── systemd/          用户级服务和套接字单元
│   ├── session/          Sway、SDDM、锁屏、Debian 打包
│   └── boot/             Plymouth 主题
├── experiments/aci/      调度和沙盒实验
├── tests/                跨模块测试
├── scripts/              统一检查及维护脚本
├── docs/                 源码地图与维护决策
├── .github/workflows/    GitHub Actions 配置
├── build.sh              根构建入口
└── run.sh                根启动入口
~~~

上表按职责列出主要路径。模块定位见 [MODULES.md](MODULES.md)。建议保持一套主线源码，Git 用来管理版本，无需按版本复制整个仓库。

## 第一步，任选一种方式取得本地仓库

以下命令面向 Linux 和 Bash。已在现成 Git 工作树里开发的人可先确认 `git status`、`git branch --show-current` 和 `git remote -v`，跳过重新初始化。以下示例都从下载目录开始，在尚未存在的 `tandem-os/` 下工作。若目录已存在，请另选空目录进行导入。

### 方式 A，用 Git bundle 保留提交历史（推荐）

~~~bash
git clone --branch main "$PWD/tandem-os.bundle" tandem-os
cd tandem-os
git status --short --branch
git log -1 --oneline
git remote -v
~~~

这次克隆的 `origin` 通常指向本地 bundle 文件。核实确实是该文件后，可把它改名为 `bundle-source`，给 GitHub 远端留出名称。此命令只适用于上面刚完成的本地克隆。

~~~bash
git remote rename origin bundle-source
~~~

### 方式 B，用源码 ZIP 新建历史

ZIP 不含 Git 历史。先解压并确认根目录存在 `.gitignore`、`.github/` 和 `build.sh`。如果通过图形文件管理器复制源码，记得保留隐藏文件。

~~~bash
unzip tandem-os-source.zip
cd tandem-os
git init -b main
git status --short
git add --all
git diff --cached --stat
git diff --cached --check
git diff --cached --summary
~~~

检查暂存列表，特别注意大文件、凭据和脚本执行位。若解压工具丢失执行位，优先改用方式 A，或在 Linux 上用支持 Unix 权限的工具重新解压。提交前先按团队规则配置本机 Git 作者身份。确认暂存内容无误后即可创建本地初始提交。

~~~bash
git commit -m "Import tandem OS native workspace"
~~~

## 第二步，本地检查

从仓库根目录执行。依赖和服务配置以根 README 为准。

~~~bash
./build.sh
./scripts/check.sh
git status --short
~~~

图形会话中可用 `./run.sh --windowed --fresh --offline` 检查桌面。临时配置和离线选项不会隔离用户文件，测试写操作只用专门的样本目录。构建后若新增了二进制、缓存或私有配置，先检查忽略规则，避免带入下一次提交。

## 第三步，连接 GitHub

在 GitHub 选择你有权限的个人或团队空间，创建空的私有仓库。首次导入时留空 README、许可和 .gitignore，避免远端产生另一条历史。复制页面给出的 SSH 或 HTTPS 克隆地址。不要把访问令牌写进 URL。以下操作只用于你确认过的空远端。

~~~bash
read -r -p "粘贴 GitHub 仓库克隆地址 " remote_url
git remote add origin "$remote_url"
git remote -v
git ls-remote origin
~~~

确认 `origin` 的所有者和仓库名正确。`git ls-remote origin` 执行成功且没有列出任何引用才符合空仓库预期。如果已有引用，请先获取并审查历史，选择在已有仓库中开分支合入。遇到权限失败先检查账号、组织授权和 SSH 或 HTTPS 凭据，不要使用强制推送。

正式上传时先查看预演结果，确认后再执行最后一行。

~~~bash
git push --dry-run origin main
git push -u origin main
~~~

这只上传 `main`，不会自动把本机所有分支和标签都推上去。首次推送后检查 GitHub 的默认分支、Actions 运行结果和访问成员。建议通过合并请求进入主分支，要求核心检查通过。

## 日常变更与发布

- **按任务开分支。** 例如用 `git switch -c fix/index-refresh` 修复索引刷新。一次提交聚焦一个行为变更。涉及通信协议时，客户端、服务端、版本兼容说明和失败用例一起审查。
- **跟踪源码与可复现输入。** 维护源文件、脚本、测试样本、必要资源、工作流和第三方说明。不要将整个工作区、构建目录、Qt 运行时、用户资料、索引数据库、模型权重、私有配置和测试录屏直接加入仓库。忽略规则不会移除已跟踪文件。若密钥进入历史，应先撤销并轮换密钥。
- **密钥按运行环境管理。** 开发机用独立的用户配置或凭据存储。CI 有需要时用受限 GitHub Actions Secrets，不向不受信任的合并请求提供生产凭据。禁止把完整请求正文、个人目录和访问令牌写入日志。
- **发行物单独上传。** 选定通过验证的提交，按版本创建标签并通过 GitHub Releases 分发 Debian 安装包、便携包、校验值、变更说明及录屏。同步列出系统依赖、升级和回退步骤。若分发 Qt 等第三方运行时，需要同时核对相关许可、归属声明及对应源码提供义务。
- **随附自有代码许可。** [桌面](../LICENSE)与 [ACI](../services/aci/LICENSE) 各自采用 [MITNC-1.0 固定版本](https://github.com/the-shop/mitnc/blob/8dea197056e82416279401cd7223d6ff8ad0f198/versions/MITNC-1.0/LICENSE)。只替换模板版权行。发布描述使用“源码可用”，标识为 `LicenseRef-MITNC-1.0`。分发时保留版权行与完整许可，衍生作品按第 1 条继续受第 2 条约束。
- **复核第三方权利。** 单独核实壁纸、图标、字体、模型和实验补丁中上游代码的来源及再分发条件，保留[第三方声明](../apps/desktop/THIRD_PARTY.md)。第三方组件的许可独立适用。
- **区分授权和访问控制。** 公开托管和独立使用者的工具选择适用许可第 2(c) 条。要限制实际读取，保持仓库私有，复核协作者、应用授权、自动化和其他副本的访问范围。
