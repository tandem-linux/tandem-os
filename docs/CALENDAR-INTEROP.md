# 用 libical 读回日历文件

在 Linux amd64 上验证了[提醒导出](CALENDAR-FILES.md)与第三方日历库 libical 3.0.20 的互操作。测试通过配套的 `aci-manager` 和 `tools/calendar_file.py` 创建真实文件，调用 libical 解析并检查结构，另存一份后再次解析。两轮均校验事件数量、UID、摘要、时间和闹钟，最后确认原文件字节未变。

| 合成提醒 | 两次读回结果 |
| --- | --- |
| 2032 年 2 月 29 日 09:05 核对差旅报销 | 一条浮动本地时间事件，长中文、表情及转义标点完整，只有一个准点 DISPLAY 闹钟，闹钟说明与摘要相同 |
| 2031 年 12 月 31 日年末盘点 | 一条全天 DATE 事件，没有额外的时间或闹钟 |

本次使用 Ubuntu 26.04 已签名的 resolute 主仓库索引。核对 InRelease 签名与 Packages 摘要后，仅在临时目录解包 `libical3t64_3.0.20-2build1_amd64.deb`。该包的 SHA-256 为 `99be1a4b6133a9b785ab618454fd86924e039bc78612eb2c72c33e7392f5f1c2`。解析时使用 Bubblewrap 独立网络命名空间，仅有回环接口。没有使用桌面、日历账户或用户目录。

## 复验

在已构建 `apps/desktop/aci-manager` 的源码树根目录运行以下命令。示例假设当前系统可通过 `libical.so.3` 加载该库，已安装 Bubblewrap 并支持非特权用户命名空间。可用下方命令中的临时目录检查测试输入，完成后自行清理。

```bash
set -eu
umask 077
stage=$(mktemp -d /tmp/tandem-ical-check-XXXXXXXX)
mkdir -p "$stage/case/tests" "$stage/case/tools" "$stage/case/sdk"
cp apps/desktop/aci-manager "$stage/case/"
cp apps/desktop/tools/{calendar_file,private_aci,checklist_apps}.py "$stage/case/tools/"
cp apps/desktop/tests/test_calendar_interop.py "$stage/case/tests/"
cp -r services/aci/sdk/python "$stage/case/sdk/"

lib=()
if [[ -n ${ICAL_LIB_DIR:-} ]]; then
    lib=(--ro-bind "$ICAL_LIB_DIR" /opt/libical --setenv TANDEM_LIBICAL /opt/libical/libical.so.3)
fi
bwrap --unshare-all --die-with-parent --new-session --clearenv \
    --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/lib /lib --symlink usr/lib64 /lib64 \
    --tmpfs /tmp --dev /dev --proc /proc --ro-bind "$stage/case" /case "${lib[@]}" \
    --setenv PATH /usr/bin:/bin --setenv LANG C.UTF-8 --setenv HOME /tmp/home \
    --setenv TZ Asia/Shanghai --setenv XDG_RUNTIME_DIR /tmp/run --chdir /case \
    /bin/bash -eu -c 'umask 077; mkdir /tmp/home /tmp/run; python3 -IB tests/test_calendar_interop.py -v'
```

若使用单独解包的已验证库，先设置 `ICAL_LIB_DIR` 为包含 `libical.so.3` 及其链接目标的绝对目录。示例使用合并式 `/usr` 的 Ubuntu amd64 环境，库依赖由该系统提供。正常结果为两项通过。此次验证覆盖 libical 的解析和再导出，未验证 Thunderbird 或 GNOME Calendar 的界面、账户同步或实际到时通知。
