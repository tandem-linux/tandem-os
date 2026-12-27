// Consume only a complete absolute-volume request. Other requests mentioning
// audio (like a reminder to adjust it) stay with their original handlers.
function parse(text) {
    if(typeof text!=="string")return null
    var line=text.trim()
    var head=/^(?:请)?(?:帮我)?(?:把|将)?(?:系统|默认输出|输出|(扬声器|耳机|蓝牙耳机|麦克风))?音量/.exec(line)
    if(!head)return null
    if(head[1] || text.length>160 || /[\x00-\x1f\x7f-\x9f\u200b-\u200f\u2028-\u202e\u2066-\u2069\ufeff]/.test(text))return -1

    var value=line.slice(head[0].length).replace(/^ *(?:调到|调至|设为|设置为|设置到|改为|调整到|调整为)? */,"")
        .replace(/[。！!]$/,"")
    if(value==="一半")return 50
    var match=/^(?:([0-9]{1,3}) *[%％]|百分之 *([0-9零〇一二三四五六七八九十百]{1,3}))$/.exec(value)
    if(!match)return -1
    var n=match[1] || match[2]
    if(/^(?:0|[1-9][0-9]?|100)$/.test(n))return Number(n)

    // Accept standard spoken tens, never digit sequences or an implied scale.
    if(n==="一百" || n==="百")return 100
    if(n==="〇")return 0
    var digits="零一二三四五六七八九"
    var tens=/^([二三四五六七八九]?)十([一二三四五六七八九]?)$/.exec(n)
    if(tens)return (tens[1]?digits.indexOf(tens[1]):1)*10+(tens[2]?digits.indexOf(tens[2]):0)
    return n.length===1?digits.indexOf(n):-1
}
