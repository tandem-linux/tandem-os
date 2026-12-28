# 从手记选区整理清单

在带有[任务中心](TASKS.md)的 Wayland 桌面开启本机助手，打开一篇已保存的手记，选中正文中的几行，按 **Ctrl+Shift+K**。可以直接点「选区转清单」，也可以输入以下任一句，再点「分析」。

- 把手记选中的文字整理成清单
- 把手记选中的文字加入本机待办
- 把手记选中的文字交给 Markdown 清单
- 把手记选中的文字交给清单应用

最后一种会先列出实际可用的应用。也可指定已安装的[清单应用](CHECKLIST-APPS.md)名称或完整 ID。有同名应用时请用 ID。无需模型、图片索引或云端账号。

1. 选方案后点「允许读取选区」。只取当前手记的选中文字，去掉各行首尾空白和空行，保留顺序及重复项。每次接受 1 至 150 个非空行，每行至多 90 个 UTF-16 代码单元。不合要求时整批停止。标题取自第一项，预览中会显示完整清单。
2. 点「确认保存清单」后，许愿画室保存独立清单，任务中心显示对应回执。原手记保持不变。需要重新选择时，取消并回到手记操作。切换前台、修改选区或手记、锁屏、超时会结束本次核对。
3. 如已选择目标，从回执点「核对 Markdown」「核对本机待办」或「核对应用」，核对目标、标题和未完成项，再单独确认创建。保存本机清单不会自动创建应用副本。Markdown 文件可从结果页定位。

## 重新打开与撤销

重启后用「继续上次任务」或 **Ctrl+Shift+J** 的保存记录找到清单。记录保留本机结果和所选目标的核对提醒，不保留读取手记或写入应用的授权。指定的应用已更新或找不到时，先重新核对目标。手改清单后不恢复原先的交付提醒。

若确认后中断，请先查任务中心。若已出现回执，直接继续核对该结果。重新从手记发起会建立新任务。应用副本和本机清单分别撤销，修改过的内容会保留。如需同时撤销，先在应用核对页撤销副本，再在任务中心撤销本机清单。

## 实现与回归

`NotesEditor.qml` 在焦点交给助手前固定选区边界和资料库版本。`TaskGoal.js` 只接收选区可用性与应用目录。`NoteListReview.qml` 在获准后核对保存状态并准备逐行预览。`ListCommit.qml` 与副本跟进流程共用受限的 `tandem-tasks --followup` 会话，两个前台面板互斥。ACI 仅接收随机任务号、版本号和状态，保存前后用 `lists.get_status` 核验，只允许一次 `lists.create`。应用交付另走现有的 Inbox 会话。

在已用 `./build.sh --agent` 构建桌面及配套服务的 Linux 环境中运行以下测试。最后一条使用独立的无显示器 Sway、临时用户目录和模拟登录服务，在浅色和深色下验证真实手记选区、取消、睡眠失效、重启、Markdown 文件逐字节比对与分别撤销。

```sh
cd apps/desktop
node tests/task-goal.mjs
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software /usr/lib/qt6/bin/qmltestrunner -input tests/tst_NoteListReview.qml
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software /usr/lib/qt6/bin/qmltestrunner -input tests/tst_CopyFollowup.qml
TANDEM_TEST_NOTES_ONLY=1 bash tests/window-actions.sh tasks
```
