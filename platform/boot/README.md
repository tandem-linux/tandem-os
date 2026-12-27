# tandem OS · Plymouth 启动画面

这是 Debian 13 的独立可选主题，适用于已经使用 Plymouth 24.004.60 的启动环境。桌面应用、构建和启动命令都不会安装或激活它。主题从 Plymouth 接管屏幕后开始显示，固件标志、引导菜单和登录界面各自由原有组件管理。

三条斜线依次淡入并向上归位，约 0.63 秒后停止运动。进度条只显示 Plymouth 的启动进度估计或离线更新百分比。没有进度事件时进度条保持原位。真实耗时取决于系统和设备。多个显示器共享居中画布，按其中最小的宽和高安排内容，热插拔时重新布局。

磁盘解锁使用 Plymouth 的密码回调，仅根据提示和圆点数量显示锁形图标与输入反馈，最多显示 32 个圆点。实际密码长度由系统管理。普通问题会显示回答。Plymouth 通过消息接口发来的最新提示或错误以浅琥珀色显示，不会覆盖解锁提示。内核日志和没有送到消息接口的错误请按 Esc 查看启动详情。

## 先做本地检查

从本目录执行。已包含运行时 PNG，安装无需图像处理工具。只在改过 SVG 后才需要用 Inkscape 和 ImageMagick 运行 `sh artwork/build.sh`。

```sh
python3 check.py
```

此命令仅在当前目录下的临时目录试装，检查主题路径、PNG 尺寸及校验和、拒绝覆盖同名主题的行为。也可传入已解包的 [Debian 13 Plymouth 源码](https://deb.debian.org/debian/pool/main/p/plymouth/plymouth_24.004.60.orig.tar.xz) 做解释器测试，需要 C 编译器。

```sh
python3 check.py /path/to/plymouth-24.004.60
```

测试使用上游解析器、解释器和数学脚本，模拟显示器、图形对象及回调。覆盖启动和更新比例、1920 × 1080 外接 320 × 200、解锁圆点与退格、错误信息保留和关闭、普通问答。未在实体机、真实加密卷或引导镜像上运行。首次实际启用请优先使用可恢复的虚拟机，验证文字可读、正常解锁、错误重试和 Esc 切换。

## 安装文件

只想生成可分发的目录树时，指定一个空的暂存根目录。无需管理员权限。

```sh
stage=$(mktemp -d)
sh install.sh "$stage"
```

在目标 Debian 13 系统上应先确认 Plymouth、script 插件和文字渲染插件已经可用。Debian 通常由 `plymouth` 和 `plymouth-themes` 包提供相应组件。多语言提示还取决于 initramfs 中的字体。以下安装命令只新增 `/usr/share/plymouth/themes/tandem`，遇到同名目录会退出。不会选择新主题，亦不会重建 initramfs。

```sh
sudo plymouth-set-default-theme
sudo sh install.sh /
sudo plymouth-set-default-theme --list
sudo plymouth-set-default-theme
```

首尾的当前主题名应相同。如果只想保留备用主题，到此即可。

## 可选启用

以下命令会改变目标机默认主题并更新引导镜像，仅供准备切换时手动执行。示例适用于 Debian 的 initramfs-tools。先确认有可用的旧内核或恢复介质、已备份原配置，并记下第一条命令输出的旧主题名称。若原主题文件缺失或 `/boot` 空间不足，请先处理，避免影响后续回滚。

```sh
sudo plymouth-set-default-theme
sudo plymouth-set-default-theme -R tandem
sudo plymouth-set-default-theme
sudo lsinitramfs "/boot/initrd.img-$(uname -r)" | grep -E 'themes/tandem/|plymouth/(script|label[^/]*)\.so'
```

检查实际要启动的内核对应的 initrd，确认主题、图形脚本插件和文字渲染插件已打包。若目标内核并非正在运行的版本，请使用对应的镜像路径。检查未通过时先回滚。常规图形启动需要内核命令行包含 `splash`，可在 GRUB 的一次性编辑中测试，通常与 `quiet` 一起使用。安装脚本不会改动 GRUB。

## 回滚和移除

如果启用后看不到解锁提示，先按 Esc 切到文本详情。也可在 GRUB 临时删掉 `quiet splash`、添加 `plymouth.enable=0` 后启动，或使用已知可用的旧内核恢复。

已经切换过默认主题时，把下例的 `旧主题名称` 换成之前记下的值，确认重建成功并恢复旧主题。只暂存或只装文件的用户跳过这一步。

```sh
sudo plymouth-set-default-theme -R 旧主题名称
sudo plymouth-set-default-theme
```

仅在确认当前默认主题已不是 tandem、且文件属于本次安装后，按文件名移除。若只做了暂存，移除临时目录即可，无需以下命令。

```sh
cd /usr/share/plymouth/themes/tandem &&
sudo rm -- tandem.script tandem.plymouth stroke.png lock.png dot.png track.png fill.png &&
cd .. && sudo rmdir -- tandem
```
