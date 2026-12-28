# Tandem Live 试用光盘

目标是给一台空白的 x86-64 虚拟机启动 Debian 13、SDDM 和 Qt 6 桌面。只接入只读光驱，无硬盘、无网卡。每次开机都需要在本机设置临时密码，关机后文件、密码和设置随内存写入层一起消失。需要保存的内容请留在其他环境中处理。

## 怎么试用

1. 从可信渠道取得 ISO 和独立的 SHA-256。先核对摘要，再把 ISO 作为唯一光盘接入一台新虚拟机。使用 4 GiB 内存、2 个虚拟 CPU、virtio-vga 和 USB 或 PS/2 键盘。固件可选传统 BIOS 或关闭 Secure Boot 的 x86-64 UEFI。
2. 启动菜单自动进入 Tandem Live。看到 `TANDEM LIVE` 后，在英文美式键盘布局下输入一次性密码两次。输入不回显。建议使用随机生成的临时口令，勿复用其他账户密码。
3. 在图形登录页用同一密码登录 `tandem`。按 Ctrl+Alt+L 可锁屏。注销后本次开机设置的密码仍有效。关机后再开机需要重新设置。

此版本不含 Qwen、BGE 和 Chinese-CLIP 权重，相关能力受限。Debian 自带的 Tesseract 文字识别数据仍在。没有自动登录、持久化分区、安装程序、QEMU 客体代理或专用查看器端口。临时密码只保护本次会话。能修改启动参数、抓取内存或控制虚拟机的宿主仍需可信。切勿接入真实磁盘、外部网络或共享文件夹。本说明没有覆盖物理机、U 盘写入、Secure Boot 和硬盘安装。

## 单独构建

在专用 Linux 构建环境中从本仓库根运行。使用可保留 Unix 属主、设备节点、权限及扩展属性的本地文件系统。构建宿主需有 Bash、rsync、util-linux、dpkg、debootstrap、Debian 归档密钥和支持 zstd 的 squashfs-tools。约留 15 GiB 空闲空间。编译桌面包的额外空间另计。

仅接受**未启动过的专用 Debian 13 构建根**和自行构建、核对过来源的桌面包。不要提供宿主根、现有虚拟机、挂载的磁盘、用户备份或来源不明的 deb。构建以 root 执行可信包的安装脚本，路径和账户检查无法把任意输入转换成安全镜像。

```bash
# 在专用存储上选择一个新的私有目录。此处只创建构建根，不调用 image。
work=$(mktemp -d /var/tmp/tandem-live-XXXXXXXX)
sudo env TANDEM_BUILD_DIR="$work/source" TANDEM_VM_LOGIN=sddm TANDEM_PINYIN=1 \
    bash build.sh bootstrap
sudo bash live/prepare.sh "$work/source/root" "$work/prepared"

# deb、expected 分别指向可信的 tandem-desktop-vm.deb 和独立登记的 64 位摘要。
# 包须带有 tandem-lock。启用拼音时构建包与系统根都要设置 TANDEM_PINYIN=1。
# 使用和该包匹配的桌面源码，以取得对应的 SDDM 主题和会话入口。
sudo env TANDEM_SOURCE="$PWD/../tandem-os" \
    bash live/build.sh "$work/prepared" "$deb" "$expected" "$work/release"
(cd "$work/release" && sha256sum -c SHA256SUMS)
```

已有相同条件的构建根可跳过 bootstrap。准备脚本单独复制系统文件，排除工作树、宿主解析配置、原始 home 和机器标识。默认通过 APT 安装 Debian 官方软件包。也可将与该根的签名软件源索引一致、已验证的 deb 缓存目录作为第三个参数，此时只使用本地包。新建的 prepared 根可复用，后续封装始终从临时副本开始。

封装阶段不联网。它校验软件包和 Qt 6 运行时、执行离屏检查、生成 Live initramfs 和只读 SquashFS，再使用 GRUB 制作双引导光盘。生成后重新提取内核、initrd、文件系统并校验，检查两种 El Torito 引导项。输出目录包含 `tandem-live.iso`、`SHA256SUMS`、`input.sha256`、`packages.tsv` 和 `boot.txt`。摘要用于核对文件，发布前仍需独立验证来源和分发权利。

## 隔离验收

需要可访问 KVM 的普通用户、QEMU、SeaBIOS、OVMF、Python 3.11+ 与 Tesseract 英文识别数据。本用例要求桌面包随附定制的 `tandem-lock`。每次只运行一台 3 GiB 测试机。以下 `sha` 为前面已核对的 ISO 摘要，`work` 由当前用户拥有，权限为 0700。

```bash
iso="$work/release/tandem-live.iso"
python3 -IB tests/lab-live.py bios "$iso" "$sha" "$work" "$work/test-bios"
python3 -IB tests/lab-live.py uefi "$iso" "$sha" "$work" "$work/test-uefi" \
    --ovmf /usr/share/OVMF
```

测试只使用自己新建的 QEMU 进程和私有 QMP 套接字。UEFI 使用独立的临时变量文件。脚本从显示输出识别首次设密、图形登录、桌面、锁屏和解锁，随后通过 ACPI 请求关机，再次核对 ISO 摘要。输入由本次进程随机生成，测试不打印口令，不保留输入中的截图。失败只清理该进程及其临时目录。输出目录保留可复查的 PNG 和 QEMU 诊断日志。

启动时 `tandem-live-setup.service` 检查只读 ISO、overlay 根、tmpfs 写入层及无交换空间，再让系统 `passwd` 在本地虚拟终端设置密码。SDDM 依赖该步骤成功。如果没有进入图形登录，先检查引导参数、光驱类型及控制台错误。不要添加固定密码或绕过初始化。
