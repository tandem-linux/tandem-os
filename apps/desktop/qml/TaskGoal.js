// A proposal describes existing desktop actions. It never receives file
// references or list contents, and does not grant permission to run a step.
function blocked(reason) {
    return {question:reason, choices:[]}
}

// A question about copies already made only needs local delivery metadata.
function asksDeliveries(text) {
    if(typeof text!=="string" || /[\r\n]/.test(text))return false
    return /^(?:请)?(?:帮我)?(?:(?:这份|当前)清单交给(?:了|过)?哪些应用|(?:查看|看看|查询)(?:这份|当前)清单的?交付记录)[?？。]?$/.test(text.trim())
}

// This guard is intentionally wider than the accepted grammar. Incomplete,
// negated or unknown destinations must not fall through to a window model.
function needsApps(text) {
    if(typeof text!=="string")return false
    var s=text.replace(/[\s\x00-\x1f\x7f-\x9f\u200b-\u200f\u2028-\u202e\u2066-\u2069\ufeff]/g,"")
    if(/^(?:请)?(?:帮我)?给(?:当前)?(?:选中的|所选的?|已选的?)文件加上?前缀「[^」]+」。?$/.test(s))return false
    if(/交给|清单应用/.test(s))return true
    var pos=s.indexOf("保存为")
    if(pos<0)return /(?:加入|存为|保存到).*markdown清单/i.test(s)
    // Preserve the original local note/list output and compound commands.
    var tail=s.slice(pos+3).replace(/[。！!.]+$/,"").replace(/[吧呗]$/,"")
        .replace(/[，,](?:再|然后|并)[把将]未完成项加入本机待办$/,"")
    var local="(?:一?[篇份个条])?(?:带(?:有)?(?:原图|图片|来源)(?:引用|链接)?的?)?(?:手记|笔记|核对清单|待办清单|检查清单|清单|待办)(?:草稿)?"
    var pair="[，,]?(?:以及|同时|并且|然后|并|再|和|与|及|、)(?:再|同时)?"+
        "(?:整理成|整理为|汇总成|汇总为|做成|制作成|制作|建成|转成|生成|创建|新建|写成|写入|写|做|建|列成|列出|记成|记到|存成|存为|保存为)?"
    return !new RegExp("^"+local+"(?:"+pair+local+")?$").test(tail)
}

function noteSource(source) {
    return /^手记(?:里|中)?(?:选中的|所选的?)(?:文字|文本|正文)$/.test(source)
}

function appGoal(s) {
    var match=/^把(.+?)(?:交给|保存为) *(.+)$/.exec(s)
    if(!match)return null
    var source=match[1], target=match[2]
    if(noteSource(source))return {source:"noteText",app:target}
    if(/^(?:当前清单(?:的未完成项)?|未完成项)$/.test(source))
        return {source:"current",app:target}
    if(/^(?:这些|选中的|所选的?)(?:图片|照片|截图)$/.test(source))
        return {source:"selection",app:target}
    var image=/^([\u3400-\u4dbf\u4e00-\u9fffA-Za-z0-9_ -]+)(截图|图片|照片)$/.exec(source)
    if(!image)return null
    return {source:"search",app:target,topic:image[1],noun:image[2]}
}

// Only a live third-party catalog entry can offer a content comparison.
// The same wording appears in the planner and the manual app chooser.
function canCompareCopy(app) {
    return app.read_copy===true && app.id!=="org.example.Inbox" && app.id.indexOf("org.tandem.")!==0
}

function copyLabel(app) {
    return canCompareCopy(app)?"可核对副本内容":"仅可核对副本状态"
}

// Never construct a target from the user's words or default to a different
// app on a failed lookup.
function destinations(target,apps) {
    if(!apps || !apps.length || apps.length>8)return []
    var generic=target==="清单应用", markdown=/^markdown *清单$/i.test(target)
    var byId=/^[A-Za-z][A-Za-z0-9]*(?:\.[A-Za-z][A-Za-z0-9]*){2,}$/.test(target)
    var matches=[]
    for(var i=0;i<apps.length;i++){
        var a=apps[i]
        if(!a || typeof a.id!=="string" || !a.id.trim() || typeof a.name!=="string" ||
           !a.name.trim() || typeof a.binding!=="string" || !a.binding.trim())return []
        for(var j=0;j<i;j++)if(apps[j].id===a.id)return []
        if(markdown && a.id!=="org.tandem.Markdown" && /^markdown *清单$/i.test(a.name))return []
        if(target==="本机待办" && a.name===target && a.id!=="org.example.Inbox")return []
        if(generic || (markdown?a.id==="org.tandem.Markdown":byId?a.id===target:a.name===target))
            matches.push(a)
    }
    return matches
}

// Match only the new shorthand. Leave complete commands and everything
// outside this grammar to TaskIntent, including explicit compound requests.
function goal(text,apps) {
    if(typeof text!=="string" || text.length>200 ||
       /[\x00-\x1f\x7f-\x9f\u200b-\u200f\u2028-\u202e\u2066-\u2069\ufeff]/.test(text))return null
    var s=text.trim().replace(/^(?:请)?(?:帮我)?/,"").replace(/。$/,"")
    if(apps)return appGoal(s)
    var note=/^把(.+?)(加入本机待办|(?:整理成|转成|保存为)(?:核对)?清单)$/.exec(s)
    if(note && noteSource(note[1]))
        return {source:"noteText",target:note[2]==="加入本机待办"?"inbox":"list"}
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
    if(request.app && /上面|前面|所示|眼前|这些|它们|本次|现有|刚拍|刚看|^(?:this|these|those|above|current)\b/i.test(topic))
        return null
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
    var list=simple.prompt+"，整理成核对清单"
    var prompt=list+"，再把未完成项加入本机待办"
    var intent=route(prompt,plan)
    if(!intent || intent.kind!=="search" || intent.inbox!==true || intent.prompt!==prompt)return null
    var checked=plan(intent.prompt)
    if(!checked || checked.error || checked.query!==query.query || checked.searchOnly!==false ||
       checked.output!=="list" || checked.inbox!==true)return null
    // The compound grammar above imposes stricter source limits than a
    // local search. For named targets the task itself creates only a list.
    if(request.app){
        var local=plan(list)
        if(!local || local.error || local.query!==query.query || local.searchOnly!==false ||
           local.output!=="list" || local.inbox)return null
    }
    return {query:checked.query,list:list,intent:{kind:"search",prompt:intent.prompt,inbox:true}}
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
    var named=needsApps(text), request=goal(text,named)
    // An incomplete or mixed selection command must not turn into an image
    // query or reach the window model.
    if(!request && typeof text==="string" &&
       /^(?:请)?(?:帮我)?(?:不要|别|先)?(?:把|将)?(?:当前)?手记(?:里|中)?(?:选中|所选|正文|文字|文本)/.test(text.trim()))
        return blocked("请在手记正文中选中文字，再说“把手记选中的文字整理成清单”。")
    if(!request)return named?blocked("请单独说明来源和清单应用，例如“把这些图片交给清单应用”。"):null
    caps=caps || {}
    var apps=[]
    if(named){
        if(caps.inbox!==true)return blocked("清单应用暂不可用。")
        var compare=/^(?:能|可|可以|支持)(?:核对|对照)副本(?:内容)?的清单应用$/.test(request.app)
        var target=compare?"清单应用":request.app
        apps=destinations(target,caps.apps)
        if(compare){
            apps=apps.filter(canCompareCopy)
            if(!apps.length)return blocked("未找到能核对副本内容的应用。如只需核对状态，请把目标改为“清单应用”。")
        }
        if(!apps.length)return blocked("未找到可用的清单应用。请核对应用名称或完整 ID。")
        if(target!=="清单应用" && apps.length!==1)
            return blocked("发现同名清单应用，请使用完整应用 ID 指定目标。")
    }
    var n=caps.selected, source=request.source
    if(source==="context"){
        if(caps.hasSelection===false && n===0 && caps.currentList===true){
            source="current"
            request.target="inbox"
        }else source="selection"
    }
    var current=source==="current", note=source==="noteText", search=null
    if(source==="search"){
        search=searchIntent(request,route,plan)
        if(!search)return blocked(named?"请明确图片主题，或在「文件」中选好图片后说“把这些图片交给清单应用”。":
            "请明确要查找的图片，例如“把差旅报销截图加入本机待办”。如需使用选区，请说“把这些图片加入本机待办”。")
    }
    var valid=caps.hasSelection===true && typeof n==="number" && n>=1 && n<=150 && n===Math.floor(n)
    var imageError=caps.images!==true?"图片任务暂不可用。":
        source==="search" && caps.indexOnline===false?"索引暂不可用，未查找图片。请稍后重试。":
        source==="search" && caps.index!==true?"请先在「文件」中设置图片索引并确认授权。":
        source==="selection" && !valid?"请先在「文件」中直接选择 1 至 150 张图片。本次不会搜索其他图片。":
        source==="selection" && caps.index!==true && caps.manual!==true?"选图授权已变化，请重新选择图片。":""
    var recipes={
        selection:{needs:[],step:"授权读取所选 "+n+" 张",missing:imageError},
        search:{needs:[],step:search?"授权检索“"+search.query+"”":"",missing:imageError},
        current:{needs:[],step:"查看当前清单的未完成项",
            missing:caps.currentList===true?"":"请先打开要处理的任务清单，再核对未完成项。"},
        noteText:{needs:[],step:"授权读取手记选区",
            missing:caps.noteSelection===true?"":"请先在前台手记的正文中选中文字，再打开助手。"},
        review:{needs:[source],step:"复核原图"},
        note:{needs:["review"],label:"手记",detail:"按日期整理，保留原图引用",step:"确认保存手记"},
        list:{needs:[note?"noteText":"review"],label:"核对清单",
            detail:note?"每个非空行生成一个可勾选项":"每张图片生成一个可勾选项",step:"确认生成清单"},
        both:{needs:["review"],label:"手记和清单",detail:"用同一组图片生成两份内容",step:"确认保存手记和清单"},
        inbox:{needs:[current?"current":"list"],label:"本机待办",
            detail:current?"沿用已有清单，保留勾选状态":"先生成清单，再单独核对待办",
            step:"单独核对未完成项",missing:caps.inbox===true?"":"本机待办暂不可用。"}
    }
    if(named){
        var path=[], failure=resolve(recipes,"inbox",path)
        if(failure)return blocked(failure)
        var options=apps.map(function(app){
            var builtin=app.id==="org.example.Inbox"
            var action=current?{kind:"inbox-current"}:
                note?{kind:"note-list",inbox:true}:
                search?{kind:"search",prompt:builtin?search.intent.prompt:search.list,inbox:true}:
                       {kind:"selection",output:"list",inbox:true}
            // The next review will rediscover the provider and verify its binding.
            if(!builtin)action.checklistTarget={id:app.id,name:app.name,binding:app.binding}
            return {id:"app-"+app.id,label:app.name,detail:app.id+" · "+copyLabel(app),
                    steps:path.slice(),intent:action}
        })
        var subject=current?"当前清单的未完成项":note?"手记选区生成的清单":
            search?"“"+search.query+"”的清单":"所选 "+n+" 张图片的清单"
        return {question:subject+(options.length>1?"要交给哪个应用？":"要交给「"+apps[0].name+"」吗？"),choices:options}
    }
    var ids=request.target?[request.target]:["note","list","both","inbox"]
    var choices=[],reason=""
    for(var i=0;i<ids.length;i++){
        var id=ids[i], recipe=recipes[id], steps=[]
        reason=resolve(recipes,id,steps)
        if(reason)continue
        var intent
        if(current)intent={kind:"inbox-current"}
        else if(note)intent={kind:"note-list",inbox:id==="inbox"}
        else if(search)intent=search.intent
        else if(id==="inbox")intent={kind:"selection",output:"list",inbox:true}
        else intent={kind:"selection",output:id}
        choices.push({id:id,label:recipe.label,detail:recipe.detail,steps:steps,intent:intent})
    }
    if(!choices.length)return blocked(reason)
    var question=current?"要核对当前清单的未完成项吗？":
        note?(request.target==="inbox"?"要将手记选区整理为待办吗？":"要用手记选区新建清单吗？"):
        search?"要查找“"+search.query+"”并整理为待办吗？":
        request.target?"要把所选 "+n+" 张图片整理为待办吗？":"想把所选 "+n+" 张图片整理成什么？"
    return {question:question,choices:choices}
}
