# RSS 与 Atom 订阅验收

桌面新闻卡片支持一个用户选择的订阅源。刷新期间仍可读上一批文章，可以改地址后点击订阅，也可以直接取消订阅。同一地址正在加载时不会重复发起请求。

## 复验

在采用合并式 `/usr` 目录的 Debian Linux 上准备 Qt 5.15 开发包、C++17、curl、bubblewrap 和可执行的 `/dev/shm`。运行测试需要可用的非特权用户命名空间。在仓库根目录执行以下命令。

~~~sh
cd apps/desktop
bash tests/rss.sh
~~~

脚本在一次性私有目录里编译实际的 `WidgetsBackend.h`。Qt 运行库可通过 `TANDEM_QT_RUNTIME` 指定。两次运行均使用 `bwrap --unshare-all`、空环境、私有临时目录和独立网络命名空间。第一次验证应用离线开关。第二次由 Qt 在私有回环的随机端口提供合成 RSS 与 Atom 响应，生产请求路径调用系统 curl。测试不加载个人配置，不读取剪贴板，不连接桌面或真实设备。

## 实测结果

| 场景 | 本次结果 |
| --- | --- |
| 开启 `--offline` 后订阅 HTTPS 地址 | 通过。未启动网络子进程 |
| RSS 标题含标签、文章为相对路径 | 通过。保留纯文本标题，按源地址补全链接 |
| Atom 交替链接与多级 `xml:base` | 通过。忽略 `rel=self`，使用解析后的文章链接 |
| 非网页协议、登录信息、令牌、控制字符或超长链接 | 通过。保留标题，文章链接置空 |
| 损坏的 XML 尾部、DTD、无关 HTML、HTTP 503、重定向、超出 1 MiB | 6 类均通过。保留该来源的有效内容和上次更新时间，不跟随重定向 |
| 14 篇文章或有效空频道 | 通过。最多展示前 12 篇，合法空频道清除旧内容 |
| 换源失败、在请求中途切换、重复提交及取消订阅 | 通过。无串源、无重复请求、迟到回调被丢弃，结束时 curl 全部已退出 |

## 存储与边界

原有设置保存用户填写的公开订阅地址。继续允许 HTTPS 与本机回环 HTTP，拒绝登录信息、片段和常见敏感参数名。这类检查无法识别所有嵌入在路径或自定义参数里的私密值，请只使用公开地址。文章标题和链接仅保存在当前进程内存中。关闭进程、换源或取消订阅都会丢弃这批内容。重新启动后需重新获取。

回环测试验证 Qt 后端、本机 HTTP 传输及异常恢复。默认订阅地址仍为空，下面的独立公网测试不会改变桌面设置。未验证真实浏览器打开文章或新闻面板上的鼠标操作。共享请求函数新增了可选的当前进程引用，仅 RSS 调用传入，用于取消本次下载。测试没有发起 Home Assistant 请求。

## 固定公开源的 HTTPS 实测

以下命令逐个选择公开源，在仓库根目录执行。每次运行建立独立的测试环境，不接受任意 URL。需要系统 CA 证书。如果使用 HTTPS 代理，还需 Python 3。各命令独立返回结果，未获取有效条目时以非零码结束。

~~~sh
cd apps/desktop
bash tests/public-feeds.sh --pyside
bash tests/public-feeds.sh --niri
bash tests/public-feeds.sh --debian
~~~

| 公开源 | Qt 实测 | 本次链接核对 |
| --- | --- | --- |
| [PySide6 在 PyPI 的 RSS](https://pypi.org/rss/project/PySide6/releases.xml) | 通过，12 条标题 | 12 条同源 HTTPS 链接，路径为 `/project/pyside6/` 下的版本页 |
| [niri 在 GitHub 的 Atom](https://github.com/niri-wm/niri/releases.atom) | 通过，10 条标题 | 10 条同源 HTTPS 链接，路径为 `/niri-wm/niri/releases/tag/` 下的发布页 |
| [Debian 官方新闻](https://www.debian.org/News/news.en.rdf) | 未通过，未取得正文 | 代理在建立 HTTPS 隧道时返回 CONNECT 403，尚无上游响应可供解析 |

测试编译实际的 `WidgetsBackend.h`，通过 `subscribe()` 连续提交同一来源两次，核对只产生一个系统 curl 子进程、刷新完成、列表有 1 至 12 个非空标题、非空链接为无凭据的 HTTPS 地址且至少一条匹配来源路径。随后取消订阅，检查列表清空及传输退出。条目数量会随源更新变化。PyPI 的订阅地址使用项目展示名，文章链接使用小写项目名，测试按实际小写规范核对。

测试程序运行在 `bwrap --unshare-all --share-net` 中，使用空环境、临时 HOME 和独立挂载。共享网络以访问选定的公开源，不挂载用户目录、宿主运行目录和登录总线。保留系统信任链及 DNS 配置，代理仅接受无凭据的主机与可选端口，并在临时目录生成仅含该代理的解析映射。未向测试程序提供宿主的主机名列表。不会跟随重定向、加载 curl 个人配置、打开文章、监控系统或输出文章正文。上述两项通过代表当前环境的 RSS 和 Atom 实际获取路径可用，不能用它们推断 Debian 新闻地址已经连通。

## 2026-12-28 Debian 新闻复验

在 Ubuntu WSL 中执行 `bash tests/public-feeds.sh --debian`，系统 curl 成功取得 [Debian 官方新闻](https://www.debian.org/News/news.en.rdf)。真实 Qt 解析器返回 7 个标题和 7 条同源 HTTPS 链接，只有一次网络传输，测试未打开链接，取消订阅后正常退出。上表的代理失败记录保留作历史对照。

## 从标题打开原文

Debian 13 的 SDDM 登录虚拟机在 VirGL 下使用无外网的独立测试层。通过控制中心添加新闻卡片，订阅一次性本机 RSS。在卡片中点击 MAPLE 后，Firefox ESR 在专用工作区打开解析出的 `/maple`，标题和页面颜色均符合预期。关闭后核对原窗口、工作区和全屏状态。这里验证的是内置卡片到[浏览器](../apps/desktop/SESSION.md#打开浏览器)的跳转，未访问 Debian 新闻原文。
