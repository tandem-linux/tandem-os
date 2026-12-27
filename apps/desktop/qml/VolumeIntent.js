// Consume only a complete absolute-volume request. Other requests mentioning
// audio (like a reminder to adjust it) stay with their original handlers.
function parse(text) {
    var line=String(text).trim()
    if(!/^(?:请)?(?:帮我)?(?:把|将)?(?:系统|默认输出|扬声器|输出)?音量/.test(line))return null
    var match=/^(?:请)?(?:帮我)?(?:把|将)?(?:系统|默认输出|输出)?音量[ ]*(?:调到|调至|设为|设置为|设置到|改为|调整到|调整为)?[ ]*(0|[1-9][0-9]?|100)[ ]*[%％][。！!]?$/.exec(line)
    return match && text.length<=160?Number(match[1]):-1
}
