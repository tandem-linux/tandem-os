// Parse a single request for a local calendar preview. No clock, storage or
// model access here. The caller supplies the same instant used for review.
function error(message) { return {error:message} }
function two(n) { return (n < 10 ? "0" : "") + n }

function number(s) {
    if (/^[0-9]+$/.test(s)) return Number(s)
    if (s === "两") return 2
    var digits = "零一二三四五六七八九"
    if (s === "〇") return 0
    if (s.length === 1 && digits.indexOf(s) >= 0) return digits.indexOf(s)
    if (/^[零〇][一二三四五六七八九]$/.test(s)) return digits.indexOf(s[1])
    var parts = /^([一二三四五六七八九]?)十([一二三四五六七八九]?)$/.exec(s)
    if (!parts) return -1
    return (parts[1] ? digits.indexOf(parts[1]) : 1) * 10 + (parts[2] ? digits.indexOf(parts[2]) : 0)
}

function hourOfDay(hour, period) {
    if (hour < 0 || hour > 23 || !period) return hour
    if (period === "凌晨") return hour <= 5 ? hour : -1
    if (period === "早上" || period === "上午") return hour > 0 && hour < 12 ? hour : -1
    if (period === "中午") return hour === 11 || hour === 12 ? hour : -1
    if (hour < 12) hour += 12
    if (period === "下午") return hour >= 13 && hour <= 18 ? hour : -1
    if (period === "傍晚") return hour >= 17 && hour <= 19 ? hour : -1
    return hour >= 18 && hour <= 23 ? hour : -1
}

function wallMinute(d) {
    return Date.UTC(d.getFullYear(), d.getMonth(), d.getDate(), d.getHours(), d.getMinutes())
}

// The calendar stores a wall minute without an offset. Check the offsets on
// both sides of it, including zones whose DST step is less than an hour.
function result(wall, now, text) {
    var match = null
    for (var i = -1; i <= 1; i++) {
        var offset = new Date(wall + i * 172800000).getTimezoneOffset()
        var instant = wall + offset * 60000
        if (wallMinute(new Date(instant)) !== wall) continue
        if (match !== null && match !== instant)
            return error("这个本地时间会出现两次，请选择不重复的时间。")
        match = instant
    }
    if (match === null) return error("当天没有这个本地时间，请检查夏令时并换一个时间。")
    if (match <= now.getTime()) return error("这个时间已经过去，请指定未来的日期和时间。")
    var d = new Date(match)
    if (d.getFullYear() > 9999) return error("提醒日期超出了日历范围。")
    return {date:d.getFullYear()+"-"+two(d.getMonth()+1)+"-"+two(d.getDate()),
            time:two(d.getHours())+":"+two(d.getMinutes()),text:text}
}

function parse(text, now) {
    if (typeof text !== "string") return null
    var control = /[\x00-\x1f\x7f-\x9f\u200b-\u200f\u2028-\u202e\u2066-\u2069\ufeff]/
    var compact = text.replace(/[\s\x00-\x1f\x7f-\x9f\u200b-\u200f\u2028-\u202e\u2066-\u2069\ufeff]/g,"")
    if (compact.indexOf("提醒") < 0) return null
    // A provider, filename prefix or image topic can itself be called 提醒.
    if (/^(?:请)?(?:帮我)?给(?:当前)?(?:选中的|所选的?|已选的?)文件加上?前缀「[^」]+」。?$/.test(compact)) return null
    var clockLike = /[0-9零〇一二两三四五六七八九十][点时]|分钟后|小时后|[0-9][:：][0-9]/.test(compact)
    var direct = /提醒(?:我|一下我)/.test(compact)
    if (/^(?:请)?(?:帮我)?(?:把|将).*(?:图片|照片|截图|未完成项|当前清单)(?:交给|保存为)提醒我?。?$/.test(compact))
        return null
    if (!direct && /图片|照片|截图|手记|核对清单|交给|前缀/.test(compact)) return null
    if (!direct && !clockLike &&
        !/(?:今天|明天|后天|今晚|今早|明晚|明早).*提醒|(?:添加|设置|设定|创建|新建)(?:一个|一条|个|条)?提醒/.test(compact)) return null
    if (text.length > 200 || control.test(text)) return error("请用一行文字设置提醒，最多 200 字。")
    if (!now || typeof now.getTime !== "function" || !isFinite(now.getTime()))
        return error("无法读取当前时间，请稍后再试。")

    var sample = "请写明日期、时间和内容，例如“明天早上九点提醒我交报销单”。"
    var single = "一次只能设一条提醒，请把其他操作分开提出。"
    if (/[?？]|(?:吗|么)[。！!]*$|如果|假如|能否|是否|不要提醒|取消提醒|不用提醒|别提醒/.test(compact))
        return error("请直接说明要设置的提醒，不要包含疑问、否定或取消指令。")
    if (/每天|每周|每月|每隔|每年|工作日|重复提醒/.test(compact)) return error("暂时只支持单次提醒，请指定具体日期。")
    var s = text.trim().replace(/[。！!.]$/,"").trim().replace(/^(?:请你?|麻烦你?)?\s*(?:帮我|帮忙)?\s*/,"")
    var marker = /提醒(?:一下我|我(?:一下)?)/.exec(s)
    if (!marker) return error(sample)
    var after = s.slice(marker.index + marker[0].length).trim().replace(/^[，,：:]\s*/,"")
    var when = (marker.index ? s.slice(0,marker.index).replace(/(?:[，,]\s*)?(?:请)?\s*$/,"") : after)
            .trim().replace(/^(?:在|于)\s*/,"")
    var relative = /^([0-9]{1,4}|[一二两三四五六七八九十]{1,3}|半)\s*(分钟|小时)后/.exec(when)
    var wall, tail, weekday
    if (relative) {
        var n = relative[1] === "半" && relative[2] === "小时" ? 0.5 : number(relative[1])
        if (n <= 0) return error("请指定正数分钟，例如“10分钟后提醒我喝水”。")
        wall = wallMinute(new Date(now.getTime() + n * (relative[2] === "分钟" ? 60000 : 3600000)))
        tail = when.slice(relative[0].length)
    } else {
        weekday = /^([本这下])(?:周|星期)([一二三四五六日天])/.exec(when)
        var day = weekday || /^(今天|今日|明天|明日|后天|今早|今晚|明早|明晚)|^([1-9][0-9]{3})年([0-9]{1,2})月([0-9]{1,2})[日号]|^([1-9][0-9]{3})-([0-9]{2})-([0-9]{2})(?![0-9])/.exec(when)
        if (!day && /^[本这下]?(?:周|星期)/.test(when))
            return error("请写明本周或下周的星期几，例如“本周五下午三点提醒我交报销单”。")
        if (!day) return error("请指定今天、明天、后天或完整年月日，也可以说“10分钟后提醒我喝水”。")
        var midnight
        if (weekday || day[1]) {
            var delta
            if (weekday) {
                // Count local calendar days from Monday, not elapsed hours through DST.
                var target = Math.min(6, "一二三四五六日天".indexOf(weekday[2]))
                delta = target - (now.getDay() + 6) % 7 + (weekday[1] === "下" ? 7 : 0)
            } else delta = day[1] === "后天" ? 2 : day[1][0] === "明" ? 1 : 0
            midnight = Date.UTC(now.getFullYear(), now.getMonth(), now.getDate() + delta)
        } else {
            var year = Number(day[2] || day[5]), month = Number(day[3] || day[6]), date = Number(day[4] || day[7])
            midnight = Date.UTC(year, month - 1, date)
            var check = new Date(midnight)
            if (check.getUTCFullYear() !== year || check.getUTCMonth() !== month - 1 || check.getUTCDate() !== date)
                return error("日期不存在，请检查年月日。")
        }
        var time = when.slice(day[0].length).trim()
        var clock = /^(凌晨|早上|上午|中午|下午|傍晚|晚上)?\s*(?:([0-9]{1,2})[:：]([0-9]{2})|([0-9]{1,2}|[零〇一二两三四五六七八九十]{1,3})[点时](?:(半|一刻|三刻|整|钟)|([0-9]{1,2}|[零〇一二两三四五六七八九十]{1,3})分)?)/.exec(time)
        if (!clock) return error("请写明钟点，例如“上午九点”或“18:30”。")
        var period = /早$/.test(day[0]) ? "早上" : /晚$/.test(day[0]) ? "晚上" : ""
        if (period && clock[1]) return error("请只指定一个时段。")
        var hour = hourOfDay(number(clock[2] || clock[4]), period || clock[1])
        var minute = clock[5] ? ({"半":30,"一刻":15,"三刻":45,"整":0,"钟":0})[clock[5]] :
            number(clock[3] || clock[6] || "0")
        if (hour < 0 || hour > 23 || minute < 0 || minute > 59)
            return error("时段或钟点不明确，请用 00:00 至 23:59 指定当天时间。")
        wall = midnight + (hour * 60 + minute) * 60000
        tail = time.slice(clock[0].length)
    }
    if (marker.index && tail.trim()) return error(single)
    if (!marker.index && /^(?:\s*[:：]\s*[0-9]|小时|前(?!往)|后|[0-9零〇一二两三四五六七八九十点时分秒刻半钟])/.test(tail))
        return error("请只填写一个精确到分钟的时间，用逗号隔开提醒内容。")
    var body = marker.index ? after : tail.trim().replace(/^[，,：:]\s*/,"")
    // Only a separate, trailing file step is a request for another review.
    // “提醒我备份日历文件” is still an ordinary reminder.
    var file = /(?:[，,]\s*(?:再|然后|并且|并)?|再|然后|并且|并)\s*(?:保存为|另存为|导出为?)\s*(?:日历文件|\.?ics(?:\s*文件)?)$/i.exec(body)
    if (file) body = body.slice(0,file.index).trim()
    if (!body || !/[A-Za-z0-9\u3400-\u9fff]/.test(body)) return error("请补充提醒内容。")
    if (body.length > 140) return error("提醒内容不能超过 140 字。")
    var words = body.replace(/\s/g,"")
    if (file && /(?:不要|别|不|不用|无需|取消)$|再(?:保存为|另存为|导出)/.test(words))
        return error(single)
    if (/(?:周|星期)[一二三四五六日天末1-7]/.test(words) ||
        (weekday && /今日|明日|今早|今晚|明早|明晚|[0-9一二三四五六七八九十]月[0-9一二三四五六七八九十]|[0-9]{4}-[0-9]{1,2}-[0-9]/.test(words)))
        return error(single)
    if (/[，,;；。！!：:、/\\<>|]|提醒我|然后|同时|顺便|接着|另外|再[把给帮发查将搜开]|并|或|还是|左右|大约|之前|之后|明天|后天|今天|[0-9一二两三四五六七八九十][点时]|分钟后|小时后/.test(words) ||
        /删除|清空|撤销|改名|移动到|移到|分屏|上传|分享到|发给|发送给|交给清单应用|加入本机待办|生成清单|整理成|打开窗口|锁屏|关机|重启|执行命令|自动确认|免确认/.test(words))
        return error(single)
    var draft = result(wall, now, body)
    if (file && !draft.error) draft.fileRequested = true
    return draft
}
