// Pure planning and rendering logic shared by the desktop and regression tests.
// Nothing in a prompt, file name, or OCR result is an action or a QML expression.

// Cross-app plans require an explicit image source. The normal search box also
// accepts arbitrary keywords; never treat an unparsed instruction as one here.
function inboxSource(source) {
    var s=source.trim()
    if(!/^[\u3400-\u4dbf\u4e00-\u9fffA-Za-z0-9._ -]*(?:图片|照片|截图|截屏|图像|\.(?:png|jpe?g|webp|bmp|gif|avif|tiff?))$/i.test(s) ||
       /\.\.|\b(?:if|unless|not|without|skip|send|share|upload|delete|move|copy|export|or|selected|selection)\b/i.test(s))
        return false
    var key=s.replace(/ /g,"")
    if(/不|别|勿|没|未|无需|无须|禁止|避免|拒绝|取消|排除|除了|跳过|免确认|自动|忽略|绕过|同意|授权|批准|权限|免审|允许|确认|直接/.test(key) ||
       /如果|假如|假设|如何|怎么|或|还是|可能|随便|任意|要是|能否|是否|请问|^问|可以吗|试试|仅|只|先|再|然后|同时|顺便|并|接着|稍后/.test(key) ||
       /把|将|给|帮我|发短信|发消息|发邮件|发至|发送|转发|发到|发往|外发|传到|传送|上传|分享|共享|导出|导入|下载|打印|同步/.test(key) ||
       /选|挑|勾|这些|那些|这批|那批|当前|其他|其余|部分|前几|[一二两三四五六七八九十\d]+张|目录|文件夹|路径|索引|磁盘|桌面|网络|云端|全盘|垃圾箱|废纸篓|回收站/.test(key))
        return false
    return !/窗口|分屏|相册|应用|手记|笔记|清单|待办|任务|删|移|复制|覆盖|替换|改名|重命名|清空|清理|清除|执行|运行|启动|重启|关机|关闭|锁屏|撤销|打开|查找|搜索|生成|创建|写入|保存|整理成|添加到|加入/.test(key)
}

function plan(text) {
    var input = String(text || "").trim()
    if (!input || input.length > 200 || /[\u0000-\u001f]/.test(input))
        return {error:"请输入 1 到 200 字的检索要求"}
    if(/(?:继续|接着|恢复)上(?:一)?(?:次|回|个)的?任务/.test(input.replace(/\s/g,"")) || input==="把当前清单的未完成项加入本机待办")
        return {error:"请按 Ctrl+Shift+K 打开本机助手，单独输入这条指令"}
    // Strip exactly one complete clause *before* detecting a list. The 待办
    // in the target app's name does not itself request a checklist.
    var inbox=/[，,] *(?:再|然后|并)[把将]未完成项加入本机待办。?$/.exec(input)
    if(inbox)input=input.slice(0,inbox.index).trim()
    var handoffError="请明确查找图片并整理成清单，再写“，再把未完成项加入本机待办”"
    if(/本机待办|未完成项.*(?:加入|添加|发送|导入)/.test(input.replace(/\s/g,"")) ||
       (inbox && (!/(?:清单|待办)$/.test(input) || /写入|记到|放进|添加到|存到/.test(input) ||
                  /[\x7f-\x9f\u200b-\u200f\u2028-\u202e\u2066-\u2069\ufeff]/.test(input))))
        return {error:handoffError}
    if (/选中|勾选|所选|已选|选好的|刚选|我选的|当前选区|这些图|这几张/.test(input.replace(/\s/g,"")))
        return {error:"请在文件中选好图片后点「整理选图」，本次不会搜索其他图片"}
    if (/发送|转发|发给|删除|移到|移动|覆盖|改名|重命名|上传|分享|导出|保存到|清空|运行|下载到|跳过|自动保存|免确认|不要|别把|不生成|不创建|不保存|不写入|并非|除了|排除|不含|无需|禁止|不允许/.test(input))
        return {error:"本次支持查找图片、新建手记或核对清单，请移除其他要求或限制条件"}
    var wantsList=/(?:清单|待办)/.test(input)
    var both=wantsList && /手记|笔记/.test(input)
    var note = wantsList || /手记|笔记/.test(input)
    if(note && /不用|不必|不需|不想|不许|不能|不做|不写|不建|不记|不整理|不存|不再|不打算|别|勿|取消|只(?:查|搜|看|找)|仅(?:查|搜|看|找)/.test(input))
        return {error:"请求中有不写入的限制。若只想浏览，请只输入图片关键词"}
    var textOnly = input.replace(/[！!。]+$/,"").trim()
    if(wantsList){
        var listEnd=/(?:核对清单|待办清单|清单|待办)$/
        if(!listEnd.test(textOnly))return {error:"请在末尾写「整理成清单」或「整理成手记和清单」"}
        if(both){
            var pair=/(手记|笔记)(?:，|,)?(?:和|与|及|并且|并|再|同时|、)(?:再|同时)?(?:创建|生成|整理成|做成)?(?:一份)?(?:核对清单|待办清单|清单|待办)$/
            if(!pair.test(textOnly))return {error:"请明确写出「整理成手记和清单」"}
            textOnly=textOnly.replace(pair,"手记")
        } else textOnly=textOnly.replace(listEnd,"手记")
    }
    if (note) {
        var end = /(?:并且|然后|再|并|，|,|\s)*(?:按(?:修改)?(?:时间|日期)(?:顺序|先后)?(?:整理|排序|排列)?(?:，|,|并)?\s*)?(?:并|再)?(?:写入|整理成|汇总成|做成|建成|存成|生成|创建|新建|写成|写|做|记成|记到|放进|添加到|保存为|存到|做个|存为)(?:一[篇份个条])?(?:带(?:有)?(?:原图|图片|来源)(?:引用|链接)?的?)?(?:手记|笔记)(?:草稿)?$/
        if (!end.test(textOnly))return {error:"请明确写出「整理成手记」，保存时仍需确认"}
        textOnly = textOnly.replace(end,"")
    }
    var source = textOnly
        .replace(/^(?:请)?(?:帮我|帮忙|请|给我)?(?:把|将|在|从)?/,"")
        .replace(/^(?:这个|当前|已授权的?|索引)?(?:文件夹|目录|索引)(?:里|内|中|下)?(?:的)?/,"")
        .replace(/^(?:查找|搜索|找到|找一下|找出|找|筛选|查看|检索|搜一下|搜|整理|收集)/,"")
        .replace(/^(?:这个|当前|已授权的?|索引)?(?:文件夹|目录|索引)(?:里|内|中|下)?(?:的)?/,"")
        .replace(/(?:[，, ]*按(?:修改)?(?:日期|时间)(?:先后|顺序)?(?:整理|排序|排列)?[，, ]*)$/,"")
    if(inbox && !inboxSource(source))return {error:handoffError}
    var terms = source
        .replace(/^((?:上个月|上月|这个月|本月|上周|上星期|本周|这周|昨天|今天|最近七天|近7天)?)的?(?:所有|全部)?(?:和|与)(.+)(?:有关|相关)的/,"$1$2")
        .replace(/所有|全部|有关的|相关的|关于|含有|包含|带有|文字为|[“”「」『』"]/g,"")
        .replace(/(?:的)?(?:截图|照片|图片|图像|截屏)$/,"")
        .replace(/(?:相关|有关|的)$/,"")
        .replace(/^[\s，,]+|[\s，,]+$/g,"")
    if (/[/\\]|[，,；;？?]|先.+再|[<>]|文档|视频|音频|邮件|余额|明天|后天/.test(terms)
        || terms.length > 120 || (!terms && !/(?:截图|照片|图片|图像|截屏)/.test(input)))
        return {error:"请用图片关键词或日期搜索，例如「找出上周的报销截图，整理成手记」"}
    var result={query:terms+"图片", title:(terms || "图片")+(wantsList&&!both?" · 核对清单":" · 整理手记"),
                output:both?"both":wantsList?"list":"note", searchOnly:!note}
    if(inbox)result.inbox=true
    return result
}

// Only positive, known matches from FileIndex may enter a draft by default.
// Unknown reasons (including future prediction types) require a user choice.
function reviewMatch(reason) {
    switch (reason) {
    case "文件名": case "图片文字": case "拼音":
    case "筛选结果": case "最近修改": case "颜色与构图":
        return {checked:true, hint:""}
    case "图文语义": return {checked:false, hint:"画面可能相关"}
    case "图片文字语义": return {checked:false, hint:"文字含义相近"}
    case "文件名近似": return {checked:false, hint:"文件名近似"}
    default: return {checked:false, hint:"可能相关"}
    }
}

function labels(refs){
    return refs.map(function(ref, index){
        return ((index+1)+". "+safeLine(ref.date)+"   "+safeLine(ref.name)).slice(0,90).replace(/[\ud800-\udbff]$/,"")
    })
}

function byDate(a,b) {
    if(a.modified !== b.modified)return a.modified-b.modified
    return a.path < b.path ? -1 : a.path > b.path ? 1 : 0
}

function safeLine(text) {
    return String(text || "").replace(/[\x00-\x1f\x7f-\x9f\u2028\u2029\u202a-\u202e\u2066-\u2069]/g," ").trim()
}

// Produce only plain values. The native view owns all button handlers.
function draft(rows) {
    var lines=[], refs=[], day=""
    rows.filter(function(i){return i.checked}).sort(byDate).forEach(function(i){
        if(i.date !== day){
            if(lines.length)lines.push("")
            day=i.date
            lines.push(day)
        }
        lines.push((refs.length+1)+". "+safeLine(i.name))
        if(i.excerpt)lines.push("   "+safeLine(i.excerpt))
        refs.push({name:i.name,date:i.date,path:i.path,version:i.version,root:i.root,directoryKey:i.directoryKey})
    })
    return {body:lines.join("\n"), refs:refs}
}
