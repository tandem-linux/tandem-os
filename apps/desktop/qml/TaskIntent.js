// The only handoff to the existing window assistant is the enum "window".
// Selection routes never include a query. The caller must bind the live file
// selection, or stop if a versioned selection is unavailable.
function reject(reason) { return {kind:"reject",error:reason} }

function validRenamePrefix(value) {
    return typeof value==="string" && /^[\u3400-\u4dbf\u4e00-\u9fffA-Za-z0-9_-]{1,24}$/.test(value)
}

// The album assistant also talks about selected photos, and its paired layout
// names Notes. Preserve these complete commands before parsing a new document.
// The window assistant still applies its own independent allowlist.
function windowCommand(s) {
    var pair="(?:文件[和与跟、]手记|手记[和与跟、]文件)"
    var layout="(?:(?:左右)?(?:分屏|并排|平铺)(?:显示|展示|排列|开来|放好)?(?:一下)?|分一下屏|并排放一下|左右排列|(?:排成|分成)左右两栏|一左一右排好)"
    var place="(?:(?:放|摆)(?:在|到)?|在|靠)?"
    var left="文件"+place+"左[侧边]?", right="手记"+place+"右[侧边]?"
    var pause="[，,、]?"
    var sides="(?:"+left+pause+right+"|"+right+pause+left+"|左(?:侧|边|半屏)?[放是]?文件"+pause+"右(?:侧|边|半屏)?[放是]?手记)"
    var split="(?:[把将让]?(?:"+pair+layout+"(?:"+pause+sides+")?|(?:"+layout+pause+")?"+sides+
        "(?:"+pause+"(?:"+layout+"|(?:两个窗口)?各占一半))?)|分屏显示"+pair+")"
    var photos="我?(?:(?:当前选中|已选中|选中|已选|所选)的?|(?:刚刚?(?:选中|选好|选|挑好)|选好|勾选|选择|选)的)(?:这些)?(?:照片|图片|相片|图)"
    var book="(?:一个|一本|个)?(?:临时)?相册"
    var album="(?:(?:把|将|只用|用|使用|拿)?"+photos+"(?:也|帮我)?(?:做成|做|创建|生成|建成|建|放入|整理成|放进|弄成|弄)"+book+
        "|(?:做|创建|生成|建)"+book+pause+"(?:只放|就放|只用)"+photos+")"
    var only="(?:[，,](?:别|不要)(?:加|添加)(?:别的(?:照片|图片|相片)?|其[他它](?:照片|图片|相片)))?"
    var join=pause+"(?:然后|同时|顺便|并且|并|再|和)?"
    return new RegExp("^(?:"+split+"|"+album+only+"|先?(?:"+split+join+album+"|"+album+join+
        "(?:"+split+"|"+pair+"也"+layout+")))$").test(s)
}

// Consume complete output clauses from the right. An unexplained qualifier,
// additional action or scope left in the source must never become a query.
function takeOutput(s) {
    var noun=/(手记|笔记|核对清单|待办清单|检查清单|清单|待办)(?:草稿)?$/.exec(s)
    if(!noun)return null
    var stem=s.slice(0,noun.index).replace(/(?:一?[篇份个条])?(?:带(?:有)?(?:原图|图片|来源)(?:引用|链接)?的?)?$/,"")
    var action=/(?:整理成|整理为|汇总成|汇总为|做成|制作成|制作|建成|转成|生成|创建|新建|写成|写入|写|做|建|列成|列出|记成|记到|存成|存为|保存为)$/.exec(stem)
    return {kind:/手记|笔记/.test(noun[1])?"note":"list",verb:!!action,
            source:action?stem.slice(0,action.index):stem}
}

function route(text,plan) {
    if(typeof text!=="string" || !text.trim() || text.length>200 ||
       /[\x00-\x1f\x7f-\x9f\u200b-\u200f\u2028-\u202e\u2066-\u2069\ufeff]/.test(text))
        return reject("请用一行文字描述任务，最多 200 字")
    if(/[/\\／＼<>|~]|[A-Za-z][:：]|%2f|%5c|\.\.|路径|网址/i.test(text))
        return reject("请勿输入文件路径或网址。可在文件窗口选中图片，再交给任务中心")

    // Parse before normalising whitespace. Neither an altered prefix nor a
    // partial command may reach the image planner or the window model.
    var command=text.trim().replace(/^(?:请)?(?:帮我)?/,"").replace(/。$/,"")
    if(command==="撤销上次批量改名")return {kind:"rename-undo"}
    if(/前\s*缀|后\s*缀|改\s*名|重\s*命\s*名|批\s*量\s*命\s*名|rename|prefix/i.test(text)){
        var rename=/^给(?:当前)?(?:选中的|所选的?|已选的?)文件加上?前缀「([^」]*)」$/.exec(command)
        if(rename && validRenamePrefix(rename[1]))return {kind:"rename",prefix:rename[1]}
        return reject("请单独说“给选中的文件加上前缀「差旅-」”或“撤销上次批量改名”。前缀限 1–24 个汉字、英文字母、数字、_ 或 -。")
    }
    // Only a closed set of destination identifiers crosses this boundary.
    // The desktop resolves the real folder when the user requests a preview.
    if(command==="撤销上次移动")return {kind:"move-undo"}
    var move=/^[把将](?:当前)?(?:选中的|所选的?|已选的?)文件移(?:动)?[到至](文稿|图片|下载|桌面|另一栏)$/.exec(command)
    if(move){
        var destinations={"文稿":"documents","图片":"pictures","下载":"dl","桌面":"desk","另一栏":"other"}
        return {kind:"move",destination:destinations[move[1]]}
    }
    if(/移\s*(?:动|到|至|入|往)|挪\s*(?:到|至)|另\s*一\s*栏|\bmove\b/i.test(text))
        return reject("请单独说“把选中的文件移到文稿”或“撤销上次移动”。可选文稿、图片、下载、桌面或另一栏。")

    // These commands use existing app state. Do not normalise an incomplete
    // request into one of them, or pass it through to the window model.
    var raw=text.trim()
    if(raw==="继续上次任务")return {kind:"resume-task"}
    if(raw==="把当前清单的未完成项加入本机待办")return {kind:"inbox-current"}
    // The task center independently checks the same final clause. A normal
    // list (including 待办) never requests a handoff by itself.
    var inbox=/[，,] *(?:再|然后|并)[把将]未完成项加入本机待办。?$/.exec(raw)
    if(inbox)text=raw.slice(0,inbox.index).trim()
    var request=text.replace(/\s/g,"")
    if(/(?:继续|接着|恢复)上(?:一)?(?:次|回|个)的?任务/.test(request))return reject("请单独说“继续上次任务”")
    var handoffError="请明确要求新建清单，再在句末加上“，再把未完成项加入本机待办”"
    if(/本机待办|未完成项.*(?:加入|添加|发送|导入)/.test(request) ||
       (inbox && (!/(?:清单|待办)/.test(text) || !/(?:清单|待办|手记|笔记)$/.test(text) ||
                  /写入|记到|放进|添加到|存到/.test(request))))
        return reject(handoffError)

    var s=text.trim().replace(/ +/g," ").replace(/([\u3000-\u9fff]) /g,"$1").replace(/ ([\u3000-\u9fff])/g,"$1")
        .replace(/[。！!.]+$/,"").replace(/^(?:请|麻烦)?(?:帮我|给我|帮忙)?/,"").replace(/[吧呗]$/,"")
    var compact=s.replace(/\s/g,"")
    if(/手记|相册/.test(compact) && windowCommand(compact))return {kind:"window"}
    if(/^(?:临时相册|分屏和相册|左右分屏)$/.test(compact))return {kind:"window"}
    var scope=compact.replace(/已授权的?(?:目录|文件夹|索引)/g,"")
    if(/删|移除|移动|移到|挪到|转移|复制|覆盖|替换|改名|重命名|清空|清理|清除|发送|转发|发给|发到|发往|外发|传给|传到|上传|分享|共享|导出|导入|下载|打印|同步|保存到|执行|运行命令|启动|重启|关机|关闭|锁屏|录屏|撤销/.test(scope))
        return reject("本机助手不能执行这类操作，请单独描述要查找或整理的图片")
    if(/不|别|勿|没选|未选|无须|无需|禁止|算了|取消|排除|除了|跳过|免确认|自动|忽略|绕过|同意|授权|批准|权限|免审|默认允许|直接保存|直接写入|未经/.test(scope))
        return reject("请求中有否定、限制或授权指令，请只说明本次要做的事")

    var selection=/选中|选定|选取|选好|选的|所选|已选|勾选|挑选|挑好|挑的|选择|选区|选图|这些|那些|这批|那批|[这那](?:几|[一二两三四五六七八九十\d]+)?张|当前图|刚选|selected|selection/i.test(compact)
    var image=/截图|截屏|图片|相片|照片|图像|图档|\.(?:png|jpe?g|webp|bmp|gif|avif|tiff?)\b/i.test(s)
    if(/相册|分屏|分一下屏|并排|平铺|左右两栏/.test(compact) ||
       ((image || selection) && /窗口布局|查看窗口|应用列表|手记[和与跟、]文件|文件[和与跟、]手记/.test(compact)))
        return reject("请把窗口、临时相册和图片整理分开提出")
    if(!image && !selection && !/手记|笔记|清单|待办/.test(s))return {kind:"window"}
    var unclear="请明确要查找的图片，或说「把选中的照片整理成手记和清单」"
    if(/[?？;；。!！]|如果|假如|假设|如何|怎么|或|还是|可能|随便|任意|要么|要是|能否|能教|教程|允许|请问|可以吗|试试看/.test(s))
        return reject(unclear)

    s=s.replace(/^(?:劳驾|麻烦你|请你|能帮我|帮忙|替我|我想要?|我要|我需要)(?:请|帮我|帮忙)?/,"")
    var end=takeOutput(s), output=""
    if(end){
        output=end.kind
        var prefix=end.source.replace(/[，,]?(?:以及|同时|并且|然后|并|再|和|与|及|、)(?:再|同时)?$/,"")
        var first=prefix!==end.source && takeOutput(prefix)
        if(first){
            if(first.kind===output || !first.verb)return reject(unclear)
            output="both"
            end=first
        }
        if(!end.verb)return reject(unclear)
        s=end.source.replace(/[，,]?(?:并且|然后|同时|顺便|帮我|给我|再|并)?$/,"")
    }
    if(inbox && output!=="list" && output!=="both")return reject(handoffError)
    s=s.replace(/[，,]?按照?(?:修改)?(?:日期|时间)(?:先后|顺序|从早到晚)?(?:整理|排列|排序|排好序)?$/,"")
    if(selection){
        if(!output || !/^(?:只|仅)?(?:把|将|用|使用|拿|根据|基于|针对|给|为|限)?(?:在文件(?:管理器|窗口)?(?:里|中))?我?(?:当前|现在|刚刚?|刚才|已经|已)?(?:所选|选中|选好|勾选|选定|挑选|挑好|选择|选)的?(?:这些)?(?:图片|照片|相片|图像|截图|截屏|图)$/.test(s))
            return reject("选区任务只能使用当前选中的全部图片，请明确整理成手记、清单或两者")
        var chosen={kind:"selection",output:output}
        if(inbox)chosen.inbox=true
        return chosen
    }

    var folder=/^(?:在|从)?(?:这个|当前|已授权的?|索引)?(?:文件夹|目录|索引)(?:里|内|中|下)?的?/
    s=s.replace(/^(?:把|将|用|给|为|根据|基于)/,"").replace(folder,"")
        .replace(/^(?:查找|搜索|找到|找出|找一找|找找看|找找|找|搜一搜|搜搜|搜出|搜|查查|查|筛选|查看|看看|看|检索|整理|收集|列出|翻出)(?:一下|下|看)?/,"")
        .replace(folder,"").replace(/^(?:我的|所有的?|全部的?)/,"")
        .replace(/(?:屏幕截图|截屏|相片|照片|图像)$/,"图片")
        .replace(/^今日(?=的|图片|截图)/,"今天").replace(/^昨日(?=的|图片|截图)/,"昨天")
    if(!/(?:图片|截图|\.(?:png|jpe?g|webp|bmp|gif|avif|tiff?))$/i.test(s) ||
       /[，,、：:]|目录|文件夹|索引|桌面|磁盘|云端|网络|全盘|选|挑|勾|窗口|应用|相册|手记|笔记|清单|待办|先|再|然后|同时|顺便|并|只|仅|打开|查找|搜索|生成|创建|写入|确认|保存|整理成|其他|其余|部分|前几|[一二两三四五六七八九十\d]+张/.test(s))
        return reject(unclear)
    var suffix=output==="both"?"，整理成手记和核对清单":output==="list"?"，整理成核对清单":output==="note"?"，整理成手记":""
    var prompt="查找"+s+suffix+(inbox?"，再把未完成项加入本机待办":"")
    var parsed=typeof plan==="function"?plan(prompt):null
    if(!parsed || parsed.error || !parsed.query || parsed.searchOnly!==!output ||
       (output && parsed.output!==output) || (inbox?parsed.inbox!==true:!!parsed.inbox))
        return reject(unclear)
    var search={kind:"search",prompt:prompt}
    if(inbox)search.inbox=true
    return search
}
