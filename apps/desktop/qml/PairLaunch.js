// Preparing the windows is separate from pairing and layout approval.
function request(text, hasNotes) {
    if (!text || text.length > 160 || /[\r\n]/.test(text)) return null
    var value = text.replace(/ /g, "")
    var album = "把文件和手记左右分屏，用选中的照片做一个临时相册"
    if (/^(?:请)?(?:帮我)?打开文件和手记[，,]?左右分屏[。！!]?$/.test(value))
        return {photos:false}
    if (/^(?:请)?(?:帮我)?打开文件和手记[，,]?左右分屏[，,]用选中的照片做一个临时相册[。！!]?$/.test(value) ||
        (!hasNotes && value === album))
        return {photos:true}
    return null
}

function stable(frame, desk) {
    return frame && frame.space === desk.spaceIndex && !frame.closing && !frame.moving &&
        !frame.parked && !frame.grouped && frame.layoutMode === "free" &&
        (frame.minimized ? !frame.visible : frame.visible && frame.t === 0) &&
        frame.content && frame.content.ready && !frame.content.dialogOpen
}

function available(desk, files) {
    if (!desk.canPreparePair || desk.frames.length !== (files ? 1 : 0)) return false
    if (!files) return !desk.active
    return files === desk.frames[0] && stable(files, desk) &&
        (files.minimized ? !desk.active : desk.active === files) &&
        files.content.tabs.length <= 1 && files.content.acceptsLocation(true)
}

function preview(text, desk, now) {
    var action = request(text, !!desk.lookup("notes"))
    if (!action) return null
    var files = desk.lookup("files")
    if (desk.frames.length > (files ? 1 : 0))
        return {error:"请先处理其他窗口或编辑。若已打开文件和手记，可直接说“把文件和手记并排显示”。"}
    if (!available(desk, files))
        return {error:"暂不能准备分屏。请先完成窗口操作，保留一个普通文件窗口，再试一次。"}
    var count = action.photos && desk.requestPhotos ? JSON.parse(desk.requestPhotos).length : 0
    if (action.photos && (!files || files.minimized || count < 1 || count > 4))
        return {error:"请先在「文件」中选中 1 至 4 张照片，再打开助手。"}
    var detail = !files ? "打开「文件」和「手记」" :
        files.minimized ? "恢复「文件」，打开「手记」" : "保留「文件」，打开「手记」"
    var target = "文件在左，手记在右" + (count ? "，用选中的 "+count+" 张照片建临时相册" : "")
    return {
        kind:"prepare-pair", text:text, action:action, files:files, focus:desk.active,
        serial:desk.serial, space:desk.spaceIndex, width:desk.width, height:desk.height,
        revision:desk.library.revision, windows:desk.requestWindowEpoch,
        selection:action.photos ? desk.requestPhotos : "", epoch:desk.requestPhotoEpoch,
        expires:now + 30000,
        plan:{question:"先准备这两个窗口？",
              choices:[{id:"open-pair", label:"打开并继续", detail:detail,
                        steps:["单独授权","确认"+target]}],
              notice:"请在 30 秒内确认。取消或撤销后续分屏时，已打开的窗口会保留。"}
    }
}

function current(p, desk) {
    return !p.invalid && available(desk, p.files) && p.focus === desk.active &&
        p.serial === desk.serial && p.space === desk.spaceIndex &&
        p.width === desk.width && p.height === desk.height && p.revision === desk.library.revision &&
        p.windows === desk.requestWindowEpoch && (!p.action.photos ||
        (p.epoch === desk.requestPhotoEpoch && p.selection === desk.requestPhotos))
}

// Recheck original file versions on the click even if QML hasn't observed
// the replacement. The paths never leave this process or enter the prompt.
function photosMatch(p, desk, ops) {
    return !p.action.photos || (p.selection === desk.requestPhotos &&
        JSON.parse(p.selection).every(function(ref){ return ops.photoIdentity(ref.path) === ref.id }))
}

function confirm(p, desk, ops, now) {
    if (now >= p.expires || !current(p, desk) || !photosMatch(p, desk, ops)) return false
    // Synchronous, no queued calls. The ordinary planner takes its own fresh
    // snapshot only after the two frames are visible in their free layouts.
    var notes = desk.presentFrame("notes")
    if (!stable(notes, desk) || notes.minimized || !desk.canPreparePair) return false
    var files = p.files
    if (files) {
        if (files.minimized) files.restore(true)
        desk.focusWindow(files, false)
    } else files = desk.presentFrame("files")
    return desk.canPreparePair && desk.frames.length === 2 && desk.spaceIndex === p.space &&
        desk.active === files && stable(files, desk) && !files.minimized && stable(notes, desk) &&
        !notes.minimized && !!desk.requestWindows && photosMatch(p, desk, ops)
}
