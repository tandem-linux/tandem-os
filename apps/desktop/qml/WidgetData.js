.pragma library

var places = {
    "上海":[31.2304,121.4737], "北京":[39.9042,116.4074], "广州":[23.1291,113.2644],
    "深圳":[22.5431,114.0579], "杭州":[30.2741,120.1551], "成都":[30.5728,104.0668],
    "重庆":[29.563,106.5516], "武汉":[30.5928,114.3055], "南京":[32.0603,118.7969],
    "苏州":[31.299,120.5853], "天津":[39.3434,117.3616], "西安":[34.3416,108.9398],
    "郑州":[34.7473,113.6249], "长沙":[28.2282,112.9388], "青岛":[36.0671,120.3826],
    "宁波":[29.8683,121.544], "厦门":[24.4798,118.0894], "福州":[26.0745,119.2965],
    "无锡":[31.4912,120.3119], "合肥":[31.8206,117.2272], "济南":[36.6512,117.12],
    "哈尔滨":[45.8038,126.535], "长春":[43.8171,125.3235], "沈阳":[41.8057,123.4315],
    "昆明":[25.0389,102.7183], "南宁":[22.817,108.3665], "贵阳":[26.647,106.6302],
    "三亚":[18.2528,109.5119], "拉萨":[29.652,91.1721], "乌鲁木齐":[43.8266,87.6168],
    "香港":[22.3193,114.1694], "澳门":[22.1987,113.5439], "台北":[25.033,121.5654]
}
var cities = Object.keys(places)
var zones = ["本地时间","上海","东京","新加坡","伦敦","巴黎","纽约","旧金山"]
var months = ["一月","二月","三月","四月","五月","六月","七月","八月","九月","十月","十一月","十二月"]
function two(i) { return (i < 10 ? "0" : "") + i }
function key(d) { return d.getFullYear()+"-"+two(d.getMonth()+1)+"-"+two(d.getDate()) }
function zoneTime(date, zone) {
    if (!zone) return [date.getHours(),date.getMinutes(),date.getSeconds()]
    var year = date.getUTCFullYear(), now = date.getTime()
    var base = [0,8,9,8,0,1,-5,-8][zone]
    function sunday(month,day,hour,previous) {
        var when = Date.UTC(year,month,day,hour), weekday = new Date(when).getUTCDay()
        return when + (previous ? -weekday : (7-weekday)%7) * 86400000
    }
    // Current EU and US DST transition rules for the four seasonal clocks.
    if (zone === 4 || zone === 5) {
        if (now >= sunday(2,31,1,true) && now < sunday(9,31,1,true)) base++
    } else if (zone === 6 || zone === 7) {
        if (now >= sunday(2,8,2-base,false) && now < sunday(10,1,1-base,false)) base++
    }
    return [(date.getUTCHours()+base+24)%24,date.getUTCMinutes(),date.getUTCSeconds()]
}
function chineseDate(t) { return new Date(t+8*3600000).toISOString().slice(0,10) }
function emptyForecast() {
    return {temp:null, code:null, days:[]}
}
function condition(code) {
    if (code === 0) return ["晴","sun"]
    if (code === 1) return ["晴间多云","fair"]
    if (code === 2) return ["多云","fair"]
    if (code === 3) return ["阴","cloud"]
    if (code === 45 || code === 48) return ["雾","fog"]
    if (code >= 95) return ["雷雨","storm"]
    if ((code>=71 && code<=77)||code===85||code===86) return ["降雪","snow"]
    if (code === 66 || code === 67 || code === 56 || code === 57) return ["冻雨","rain"]
    if (code >= 80 && code <= 82) return ["阵雨","rain"]
    if (code >= 51 && code <= 55) return ["毛毛雨","rain"]
    if (code >= 61 && code <= 65) return [code===61?"小雨":code===63?"中雨":"大雨","rain"]
    return ["天气未知","cloud"]
}
function validate(report) {
    var now = Date.now()
    function degrees(value) { return Number.isFinite(value) && value>=-100 && value<=70 }
    function weatherCode(code) {
        return [0,1,2,3,45,48,51,53,55,56,57,61,63,65,66,67,71,73,75,77,80,81,82,85,86,95,96,99].indexOf(code)>=0
    }
    return !!report && degrees(report.temp) && weatherCode(report.code)
        && (report.night===undefined || typeof report.night==="boolean")
        && Number.isFinite(report.time) && report.time>0 && report.time<=now
        && chineseDate(report.time)===chineseDate(now)
        && Array.isArray(report.days) && report.days.length===5
        && report.days.every(function(d,i) {
            return d && d.date===chineseDate(now+i*86400000) && degrees(d.low)
                && degrees(d.high) && weatherCode(d.code) && d.low<=d.high
        })
}
function readForecast(json) {
    if (typeof json!=="string" || json.length>65536) return null
    var data=JSON.parse(json), current=data.current, daily=data.daily
    if (!current || !daily || (current.is_day!==0 && current.is_day!==1)
        || ![daily.time,daily.temperature_2m_min,daily.temperature_2m_max,daily.weather_code]
            .every(function(values) { return Array.isArray(values) && values.length===5 })) return null
    if (current.time!==undefined && (typeof current.time!=="string"
        || !/^\d{4}-\d\d-\d\dT([01]\d|2[0-3]):[0-5]\d$/.test(current.time)
        || current.time.slice(0,10)!==daily.time[0])) return null
    return {temp:current.temperature_2m, code:current.weather_code, time:Date.now(),
            night:current.is_day===0, days:daily.time.map(function(day,i) {
                return {date:day, low:daily.temperature_2m_min[i], high:daily.temperature_2m_max[i], code:daily.weather_code[i]}
            })}
}
