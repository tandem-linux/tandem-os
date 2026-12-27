// A proposal describes existing desktop actions. It never receives file
// references or list contents, and does not grant permission to run a step.
function blocked(reason) {
    return {question:reason, choices:[]}
}

// Match only the new shorthand. Leave complete commands and everything
// outside this grammar to TaskIntent, including explicit compound requests.
function goal(text) {
    if(typeof text!=="string" || text.length>200 ||
       /[\x00-\x1f\x7f-\x9f\u200b-\u200f\u2028-\u202e\u2066-\u2069\ufeff]/.test(text))return null
    var s=text.trim().replace(/^(?:请)?(?:帮我)?/,"").replace(/。$/,"")
    if(s==="整理一下")return {source:"context"}
    if(/^整理(?:一下)?(?:这些|选中的|所选的?)(?:图片|照片|截图)$/.test(s))
        return {source:"selection"}
    if(s==="把未完成项加入本机待办")return {source:"current",target:"inbox"}
    if(/^把(?:这些|选中的|所选的?)(?:图片|照片|截图)加入本机待办$/.test(s))
        return {source:"selection",target:"inbox"}
    var match=/^把([\u3400-\u4dbf\u4e00-\u9fffA-Za-z0-9_ -]*)(截图|图片|照片)加入本机待办$/.exec(s)
    if(!match)return null
    return {source:"search",target:"inbox",topic:match[1],noun:match[2]}
}

function searchIntent(request,route,plan) {
    // A source must be a concrete topic, never another instruction. In
    // particular do not let the normal query parser strip an action verb or
    // turn a demonstrative, partial selection or "all" into a wider search.
    var topic=request.topic
    if(!topic || topic!==topic.trim() || typeof route!=="function" || typeof plan!=="function" ||
       /这(?!周|个月)|那|^此|选|挑|勾|当前|刚才|上述|刚刚|全部|所有|我的|本地|本机|图片|截图|照片|文件|查找|查看|找出|搜索|检索|整理|筛选|收集|列出|做成|创建|加入|生成|添加|导入|继续|然后|之前|完成/.test(topic.replace(/ /g,"")))
        return null
    var source=topic+request.noun
    var simple=route(source,plan)
    var expected="查找"+topic+(request.noun==="照片"?"图片":request.noun)
    if(!simple || simple.kind!=="search" || simple.inbox || simple.prompt!==expected)return null
    var original=plan(source), query=plan(simple.prompt)
    if(!original || original.error || original.searchOnly!==true || !original.query || original.query==="图片" ||
       !query || query.error || query.searchOnly!==true || query.query!==original.query)return null
    var prompt=simple.prompt+"，整理成核对清单，再把未完成项加入本机待办"
    var intent=route(prompt,plan)
    if(!intent || intent.kind!=="search" || intent.inbox!==true || intent.prompt!==prompt)return null
    var checked=plan(intent.prompt)
    if(!checked || checked.error || checked.query!==query.query || checked.searchOnly!==false ||
       checked.output!=="list" || checked.inbox!==true)return null
    return {query:checked.query,intent:{kind:"search",prompt:intent.prompt,inbox:true}}
}

// Walk prerequisites in order. A missing prerequisite removes the entire
// choice, never just the failed step or a user-specified destination.
function resolve(recipes,id,steps) {
    var recipe=recipes[id]
    for(var i=0;i<recipe.needs.length;i++){
        var reason=resolve(recipes,recipe.needs[i],steps)
        if(reason)return reason
    }
    if(recipe.missing)return recipe.missing
    steps.push(recipe.step)
    return ""
}

function propose(text,caps,route,plan) {
    var request=goal(text)
    if(!request)return null
    caps=caps || {}
    var n=caps.selected, source=request.source
    if(source==="context"){
        if(caps.hasSelection===false && n===0 && caps.currentList===true){
            source="current"
            request.target="inbox"
        }else source="selection"
    }
    var current=source==="current", search=null
    if(source==="search"){
        search=searchIntent(request,route,plan)
        if(!search)return blocked("请明确要查找的图片，例如“把差旅报销截图加入本机待办”。如需使用选区，请说“把这些图片加入本机待办”。")
    }
    var valid=caps.hasSelection===true && typeof n==="number" && n>=1 && n<=150 && n===Math.floor(n)
    var imageError=caps.images!==true?"图片任务暂不可用。":
        caps.index!==true?"请先在「文件」中设置图片索引并确认授权。":""
    var recipes={
        selection:{needs:[],step:"授权读取所选 "+n+" 张",missing:imageError || (valid?"":
            "请在「文件」的已授权目录中重新选择 1 至 150 张图片。本次不会搜索其他图片。")},
        search:{needs:[],step:search?"授权检索“"+search.query+"”":"",missing:imageError},
        current:{needs:[],step:"查看当前清单的未完成项",
            missing:caps.currentList===true?"":"请先打开要处理的任务清单，再核对未完成项。"},
        review:{needs:[source],step:"复核原图"},
        note:{needs:["review"],label:"手记",detail:"按日期整理，保留原图引用",step:"确认保存手记"},
        list:{needs:["review"],label:"核对清单",detail:"每张图片生成一个可勾选项",step:"确认生成清单"},
        both:{needs:["review"],label:"手记和清单",detail:"用同一组图片生成两份内容",step:"确认保存手记和清单"},
        inbox:{needs:[current?"current":"list"],label:"本机待办",
            detail:current?"沿用已有清单，保留勾选状态":"先生成清单，再单独核对待办",
            step:"单独核对未完成项",missing:caps.inbox===true?"":"本机待办暂不可用。"}
    }
    var ids=request.target?[request.target]:["note","list","both","inbox"]
    var choices=[],reason=""
    for(var i=0;i<ids.length;i++){
        var id=ids[i], recipe=recipes[id], steps=[]
        reason=resolve(recipes,id,steps)
        if(reason)continue
        var intent
        if(current)intent={kind:"inbox-current"}
        else if(search)intent=search.intent
        else if(id==="inbox")intent={kind:"selection",output:"list",inbox:true}
        else intent={kind:"selection",output:id}
        choices.push({id:id,label:recipe.label,detail:recipe.detail,steps:steps,intent:intent})
    }
    if(!choices.length)return blocked(reason)
    var question=current?"要核对当前清单的未完成项吗？":
        search?"要查找“"+search.query+"”并整理为待办吗？":
        request.target?"要把所选 "+n+" 张图片整理为待办吗？":"想把所选 "+n+" 张图片整理成什么？"
    return {question:question,choices:choices}
}
