# Qwen3 本地推理与 Debian 13 离线组件

带模型的镜像用 CPU 运行 Qwen3-0.6B Q4_K_M，支持助手的意图识别和许愿画室生成清单。任务中心查图、复核、保存和撤销手记可独立使用。镜像中的模型目录为 `/opt/tandem-ai`，系统桌面从 `/etc/tandem-ai.env` 读取配置。使用时无需联网或提供密钥。

## 启动和验证

在带模型的镜像中按 **Ctrl+Shift+K**，试着输入「看看当前窗口」。桌面授权和操作确认由本机界面处理。想单独测试模型，在 [虚拟机](../README.md) 启动完成后，从 `tandem-distro` 目录运行以下 PowerShell 命令。

~~~powershell
.\vm.ps1 exec /opt/tandem/tools/local-assistant --studio --check
~~~

也可按 **Super+Enter**，直接在镜像终端中用普通账户执行下面的命令。桌面会话已经配置本地生成入口，启动器的 `--studio` 参数会再次设置该变量，所以自检时只为当前命令取消继承。

~~~bash
env -u TANDEM_WISH_URL /opt/tandem/tools/local-assistant --studio --check
~~~

自检分别核对窗口查看意图和「落日之旅」清单生成的结束帧。成功时会打印两行。

~~~text
PASS Qwen3 · 本机隔离推理，未连接桌面
PASS Qwen3 · 本机 A2UI 生成
~~~

自检不获取实际窗口内容，也不执行桌面操作。若提示模型忙，先等正在执行的请求完成再重试。若提示缺少组件，检查镜像构建时是否同时指定了 Agent 目录和模型目录。

## 使用现有离线包

本机已经有解包目录 `$HOME/tandem-qwen-test/debian13`，可直接用作 `TANDEM_AI_DIR`。另有一份离线包在 `H:\tandem-linux\models`，大小 499,634,080 字节。只使用来源可信并通过完整性核对的包。在 WSL 普通用户的 Bash 中执行下列命令，可在 Linux 文件系统中创建独立副本。

~~~bash
cache=/mnt/h/tandem-linux/models
archive=tandem-qwen3-linux-x64.tar.gz
(cd "$cache" && sha256sum --strict -c "$archive.sha256") || exit 1
dir=$(mktemp -d "$HOME/tandem-ai.XXXXXXXX")
tar -xzf "$cache/$archive" -C "$dir"
export TANDEM_AI_DIR="$dir/debian13"
(cd "$TANDEM_AI_DIR" && sha256sum --strict --quiet -c SHA256SUMS)
~~~

本次归档的 SHA-256 为 `0a885daf55bd4978763b3684c10410ee051d92ca0742fd72f8245fed09e95485`。归档包含权重、来源说明、许可证、Node.js 24.22.3、node-llama-cpp 3.22.5 的 x64 CPU 运行环境和 CPython 3.13 的离线 wheel 包。权重文件共 396,705,472 字节，其 SHA-256 为 `ac2d97712095a558e31573f62f466a3f9d93990898b0ec79d7c974c1780d524a`。

## 从固定版本重建

如需从原始依赖重建，使用 Linux amd64 普通账户、Python 3.11 以上版本、GNU tar、xz、curl 和系统 CA 证书。在 `tandem-distro` 目录执行。源码目录应为受信任的 `tandem-os` 检出版本，脚本会运行其中的 `workers/wish-model/prepare.py`。

~~~bash
dir=$(mktemp -d "$HOME/tandem-ai.XXXXXXXX")
export TANDEM_AI_DIR="$dir/debian13"
python3 -IB model/build.py --source ../tandem-os \
  --cache /mnt/h/tandem-linux/models --output "$TANDEM_AI_DIR"
~~~

默认使用缓存，缺文件会退出。首次准备缓存时可加 `--download`，只从 Node.js、npm 和 PyPI 的公开地址取缺失的文件。已有文件摘要不符会停止。构建过程检查原仓库锁定的模型各分片、整体权重和 npm 包完整性，用 `npm ci --offline --ignore-scripts` 组装运行环境。[requirements.lock](requirements.lock) 固定 MCP 1.29.0 和相关 Python 依赖的版本及 SHA-256。离线包面向 Debian 13 amd64 的 Python 3.13，其他平台需要重新选择匹配的 wheel。

## 放进镜像

按 [构建文档](../BUILD-AGENT.md) 生成附加组件目录 `$out`，并准备好 Debian 构建环境。在保留上述变量的终端执行下列命令。

~~~bash
sudo env TANDEM_EXTRAS="${out:?missing Agent directory}" \
  TANDEM_AI_DIR="${TANDEM_AI_DIR:?missing model directory}" bash build.sh image
~~~

[install.sh](install.sh) 由构建器在新挂载的镜像根目录上调用。它在复制前后核对文件摘要，并在 Debian 内创建独立的 `agent` 虚拟环境，通过 `pip --no-index --require-hashes` 离线安装，然后运行 `pip check`，以普通账户 `tandem` 验证 Python 3.13 和 MCP 1.29.0。构建镜像所用的 Debian 基础环境需要预先准备。要省略模型，可在构建时取消 `TANDEM_AI_DIR`。单独升级桌面 deb 包不会替换模型。

## 验证范围

本次 WSL 实测通过了上述两项助手自检。使用私有 Go 网关回放，清单的「牛奶、苹果、面包、鸡蛋」四项按序通过核对。若有已经构建了桌面和 Go 网关的源码树，可在 `tandem-os` 根目录用下列命令复验。

~~~bash
PATH="$TANDEM_AI_DIR/node/bin:$PATH" python3 -IB workers/wish-model/replay.py \
  --runtime "$TANDEM_AI_DIR/tandem-qwen3" --theme light --check
~~~

独立调用隔离的意图分类器得到以下结果。

| 输入 | 意图 | 单次耗时 |
| --- | --- | --- |
| 看看当前窗口 | `status` | 10.904 秒 |
| 把文件和手记并排显示 | `split` | 17.755 秒 |
| 把选中的照片做成相册 | `album` | 15.736 秒，单独重试 |

相册指令首次与其他高负载构建任务并行，触发了 25 秒分类超时。表内数据仅反映本机的几次运行。Debian 13.8 镜像构建中已验证离线安装和普通账户导入，客户机的独立测试见 [虚拟机验收记录](../ACCEPTANCE.md)。
