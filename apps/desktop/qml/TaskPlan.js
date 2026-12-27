// Pure planning and rendering logic shared by the desktop and regression tests.
// Nothing in a prompt, file name, or OCR result is an action or a QML expression.
function plan(text) {
    var input = String(text || "").trim()
    if (!input || input.length > 200 || /[\u0000-\u001f]/.test(input))
        return {error:"请输入 1 到 200 字的检索要求"}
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
    var terms = textOnly
        .replace(/^(?:请)?(?:帮我|帮忙|请|给我)?(?:把|将|在|从)?/,"")
        .replace(/^(?:这个|当前|已授权的?|索引)?(?:文件夹|目录|索引)(?:里|内|中|下)?(?:的)?/,"")
        .replace(/^(?:查找|搜索|找到|找一下|找出|找|筛选|查看|检索|搜一下|搜|整理|收集)/,"")
        .replace(/^(?:这个|当前|已授权的?|索引)?(?:文件夹|目录|索引)(?:里|内|中|下)?(?:的)?/,"")
        .replace(/(?:[，, ]*按(?:修改)?(?:日期|时间)(?:先后|顺序)?(?:整理|排序|排列)?[，, ]*)$/,"")
        .replace(/^((?:上个月|上月|这个月|本月|上周|上星期|本周|这周|昨天|今天|最近七天|近7天)?)的?(?:所有|全部)?(?:和|与)(.+)(?:有关|相关)的/,"$1$2")
        .replace(/所有|全部|有关的|相关的|关于|含有|包含|带有|文字为|[“”「」『』"]/g,"")
        .replace(/(?:的)?(?:截图|照片|图片|图像|截屏)$/,"")
        .replace(/(?:相关|有关|的)$/,"")
        .replace(/^[\s，,]+|[\s，,]+$/g,"")
    if (/[/\\]|[，,；;？?]|先.+再|[<>]|文档|视频|音频|邮件|余额|明天|后天/.test(terms)
        || terms.length > 120 || (!terms && !/(?:截图|照片|图片|图像|截屏)/.test(input)))
        return {error:"请用图片关键词或日期搜索，例如「找出上周的报销截图，整理成手记」"}
    return {query:terms+"图片", title:(terms || "图片")+(wantsList&&!both?" · 核对清单":" · 整理手记"),
            output:both?"both":wantsList?"list":"note", searchOnly:!note}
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
