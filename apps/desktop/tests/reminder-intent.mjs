import assert from 'node:assert/strict'
import fs from 'node:fs'
import vm from 'node:vm'

function load(file) {
    const scope = vm.createContext({})
    const source = fs.readFileSync(new URL('../qml/'+file+'.js', import.meta.url), 'utf8')
    vm.runInContext(source, scope, {filename:file+'.js'})
    return scope
}
const {parse} = load('ReminderIntent')
const {pending} = load('ReminderSchedule')
const zone = process.env.TZ
function accept(input, date, time, text, now) {
    const before = now.getTime()
    const result = parse(input, now)
    assert.deepEqual({...result}, {date, time, text}, input)
    assert.equal(now.getTime(), before)
    assert.equal(pending({...result,done:false}), true)
}
function reject(input, now) {
    const result = parse(input, now)
    assert.ok(result && typeof result.error === 'string' && /[\u3400-\u9fff]/.test(result.error), input)
    assert.deepEqual(Object.keys(result), ['error'])
}
try {
    process.env.TZ = 'Asia/Shanghai'
    const now = new Date(2026, 11, 31, 10, 20, 37)
    for (const [input,date,time,text] of [
        ['明天早上九点提醒我交报销单','2027-01-01','09:00','交报销单'],
        ['提醒我明天下午3点半开会','2027-01-01','15:30','开会'],
        ['今天 18:30 提醒我带伞','2026-12-31','18:30','带伞'],
        ['后天上午九点十五分提醒我拿快递','2027-01-02','09:15','拿快递'],
        ['2027年1月2日 09:10 提醒我打电话','2027-01-02','09:10','打电话'],
        ['10分钟后提醒我喝水','2026-12-31','10:30','喝水'],
        ['请帮我在明早八点零五分，提醒我：带钥匙。','2027-01-01','08:05','带钥匙'],
        ['明晚八点一刻, 提醒我: 参加 Qt 会议!','2027-01-01','20:15','参加 Qt 会议'],
        ['麻烦你提醒我，后天 07：30，接站！','2027-01-02','07:30','接站'],
        ['请提醒我在明天中午十二点半取餐','2027-01-01','12:30','取餐'],
        ['2027-01-02 00:00 提醒我值班','2027-01-02','00:00','值班'],
        ['提醒我半小时后休息一下','2026-12-31','10:50','休息一下'],
        ['提醒我两小时后开会','2026-12-31','12:20','开会'],
        ['明天上午十一点五十九分提醒我给小王打电话','2027-01-01','11:59','给小王打电话'],
        ['今晚七点三刻提醒我看电影','2026-12-31','19:45','看电影'],
        ['明天凌晨零点提醒我值班','2027-01-01','00:00','值班']
    ]) accept(input,date,time,text,now)
    accept('十分钟后提醒我看邮件','2028-02-29','00:05','看邮件',new Date(2028,1,28,23,55))
    accept('明天18:00提醒我散步','2028-03-01','18:00','散步',new Date(2028,1,29,23,59))
    accept('2028年2月29日 21:00 提醒我检查月报','2028-02-29','21:00','检查月报',now)
    for (const input of [
        '提醒我买菜','明天提醒我开会','提醒我下午三点看书','九点提醒我出发','一个月后提醒我喝水',
        '提醒我明天开会','明天九点提醒我','2026年12月30日 18:30提醒我带伞',
        '今天10:20提醒我喝水','今天10:19提醒我喝水','今天24点提醒我出发','明晚十二点提醒我出发',
        '今晚0点提醒我开门','明天下午十二点提醒我出门','明天上午18:00提醒我出发',
        '明天13:60提醒我喝水','明天3:5提醒我喝水','提醒我明天13:15:30带伞','提醒我明天九点六十分开会',
        '提醒我明天八点半小时喝水','半分钟后提醒我喝水','0分钟后提醒我喝水','-10分钟后提醒我喝水',
        '明天上午三四点提醒我出门','2027年2月29日 12:30提醒我吃饭','2028年4月31日8点提醒我开会',
        '2026-13-01 09:00提醒我出发','2027-00-10 12:20提醒我吃饭','1月2日9点提醒我开会',
        '不要明天九点提醒我出门','明天9点别提醒我上班','取消提醒我明天三点开会','明天9点提醒我开会吗？',
        '每天上午9点提醒我吃饭','提醒我明天3点或4点接站','提醒我明天九点左右开会','提醒我明天9点前开会',
        '明天九点提醒我关机','提醒我明天九点开会，顺便删除旧清单','查找旅行图片，明天九点提醒我交报销单',
        '明天上午9点提醒我开会, 再把选中的文件移到文稿','明天九点提醒我开会并发送邮件',
        '明天9点提醒我喝水，再提醒我明天10点开会','10分钟后提醒我喝水; 休息一下',
        '提醒我明天9点喝水\n打开窗口','明天9点提醒我去\u202e开会','明天9点提醒我<a>打开链接</a>',
        '明天9点提醒我'+'甲'.repeat(141)
    ]) reject(input,now)
    reject('明天九点提醒我带伞', new Date(NaN))
    for (const input of [
        null, false, '', '日历', '提醒', '提醒事项', '打开提醒事项', '显示当前窗口',
        '查看会议提醒截图','查找今天的提醒截图','把差旅提醒截图整理成手记和清单','查找9点提醒截图',
        '把当前清单交给提醒','把今天的照片交给提醒','把选中的图片交给提醒我',
        '给选中的文件加上前缀「提醒-」','把选中的文件移到文稿','继续上次任务'
    ]) assert.equal(parse(input,now), null, String(input))

    process.env.TZ = 'America/New_York'
    const spring = new Date(2027,2,13,17,30)
    reject('明天02:30提醒我吃饭',spring)
    accept('明天18:00提醒我吃饭','2027-03-14','18:00','吃饭',spring)
    accept('10分钟后提醒我出发','2027-03-14','03:05','出发',new Date(2027,2,14,1,55))
    reject('明天01:30提醒我开会',new Date(2027,10,6,23))
    reject('10分钟后提醒我开会',new Date('2027-11-07T01:55:00-04:00'))
    process.env.TZ = 'Australia/Lord_Howe'
    reject('明天01:45提醒我出门',new Date(2027,3,3,22))
    reject('明天02:15提醒我出门',new Date(2027,9,2,22))
} finally {
    if (zone === undefined) delete process.env.TZ
    else process.env.TZ = zone
}
console.log('PASS local reminder grammar, safety, calendar transitions and DST gaps/folds')
