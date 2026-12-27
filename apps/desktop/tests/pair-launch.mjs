// Exercise the real QML helper with synthetic windows and two local photo
// references. No Qt window, file contents, broker, model or display needed.
import assert from 'node:assert/strict'
import fs from 'node:fs'
import vm from 'node:vm'
import {spawnSync} from 'node:child_process'

const code=fs.readFileSync(new URL('../qml/PairLaunch.js',import.meta.url),'utf8')
const pair=vm.createContext({})
vm.runInContext(code,pair,{filename:'PairLaunch.js'})
const simple='打开文件和手记，左右分屏'
const compound='把文件和手记左右分屏，用选中的照片做一个临时相册'
const refs=[{path:'one',id:'v1'},{path:'two',id:'v2'}]
const ops={photoIdentity:path=>refs.find(ref=>ref.path===path).id}
function frame(appId,minimized=false) {
    return {appId,space:0,minimized,visible:!minimized,t:minimized?1:0,layoutMode:'free',
        content:{ready:true,tabs:[{}],acceptsLocation(){return !this.editing}},
        restore(instant){assert.equal(instant,true);this.t=0}}
}
function desktop(start='minimized') {
    const files=start==='none'?null:frame('files',start==='minimized')
    return {
        frames:files?[files]:[],active:start==='front'?files:null,
        canPreparePair:true,serial:1,width:1440,height:900,library:{revision:1},
        spaceIndex:0,requestPhotoEpoch:1,requestWindowEpoch:1,events:[],
        requestPhotos:start==='front'?JSON.stringify(refs):'',
        get requestWindows(){return this.active && this.frames.every(f=>f.visible && !f.t)?'visible':''},
        lookup(appId){return this.frames.find(f=>f.appId===appId)||null},
        presentFrame(appId){
            assert.ok(!this.lookup(appId))
            this.events.push('open '+appId)
            const f=frame(appId)
            this.frames.push(f)
            this.focusWindow(f,false)
            return f
        },
        focusWindow(f,restore){
            assert.equal(restore,false)
            this.events.push('focus '+f.appId)
            this.serial++
            this.requestWindowEpoch++
            f.minimized=false; f.visible=true; this.active=f
        }
    }
}
const now=10000
for (const text of ['不要'+simple,simple+'，然后删除照片',simple+'吗',simple+'\n',simple+'并申请授权',
                    '把文件和手记并排显示','打开手记和文件，左右分屏','找出昨天的照片','看看当前窗口',
                    compound+'，保存到磁盘',compound.replace('选中的','所有的')])
    assert.equal(pair.preview(text,desktop(),now),null,text)
const both=desktop('front')
both.frames.push(frame('notes'))
assert.equal(pair.preview(compound,both,now),null) // Original two-window path.
assert.ok(pair.preview(simple,both,now).error)
assert.ok(pair.preview(compound,desktop(),now).error)
assert.ok(pair.preview(compound,desktop('none'),now).error)
for (const n of [0,5]) {
    const d=desktop('front')
    d.requestPhotos=JSON.stringify(Array(n).fill(refs[0]))
    assert.ok(pair.preview(compound,d,now).error)
}

for (const start of ['minimized','front','none']) {
    const d=desktop(start)
    const before=d.lookup('files')
    const p=pair.preview(simple,d,now)
    assert.equal(p.plan.choices[0].id,'open-pair')
    assert.match(p.plan.choices[0].detail,start==='minimized'?/恢复/:start==='front'?/保留/:/打开/)
    assert.deepEqual(d.events,[]) // Dismissing the proposal does nothing.
    assert.ok(pair.confirm(p,d,ops,now+500))
    assert.equal(p.action.photos,false)
    assert.deepEqual(d.events,['open notes','focus notes',...(before?[]:['open files']),'focus files'])
    if (before) assert.equal(d.active,before)
    assert.equal(d.frames.length,2)
    assert.ok(d.frames.every(f=>f.layoutMode==='free' && f.visible && !f.minimized))
    assert.equal(pair.confirm(p,d,ops,now+600),false)
}

for (const change of [
    d=>d.canPreparePair=false, d=>d.frames.push(frame('settings',true)),
    d=>d.frames[0].content.editing=true, d=>d.frames[0].content.dialogOpen=true,
    d=>d.frames[0].content.tabs.push({}), d=>d.frames[0].space=1, d=>d.frames[0].moving=true,
    d=>d.frames[0].layoutMode='left', d=>d.frames[0].closing=true, d=>d.frames[0].visible=true
]) {
    const d=desktop()
    change(d)
    assert.ok(pair.preview(simple,d,now).error)
    assert.deepEqual(d.events,[])
}

for (const change of [
    d=>d.canPreparePair=false, d=>d.active=null, d=>d.serial++, d=>d.library.revision++,
    d=>d.requestWindowEpoch++, d=>d.requestPhotoEpoch++, d=>d.requestPhotos='',
    d=>d.requestPhotos=JSON.stringify(refs.slice().reverse()), d=>d.frames[0]=frame('files'),
    d=>d.spaceIndex++, d=>d.width++, d=>d.frames[0].content.dialogOpen=true,
    (d,p)=>p.invalid=true
]) {
    const d=desktop('front')
    const proposal=pair.preview(compound,d,now)
    change(d,proposal)
    assert.ok(!pair.current(proposal,d))
    assert.ok(!pair.confirm(proposal,d,ops,now+100))
    assert.deepEqual(d.events,[])
}

const chosen=desktop('front')
const p=pair.preview(simple+'，用选中的照片做一个临时相册',chosen,now)
assert.match(JSON.stringify(p.plan),/2 张照片/)
assert.equal(p.action.photos,true)
assert.ok(!pair.confirm(p,chosen,ops,now+30000))
assert.ok(!pair.confirm(p,chosen,{photoIdentity:()=>''},now+500))
assert.deepEqual(chosen.events,[])
assert.ok(pair.confirm(p,chosen,ops,now+500))
assert.equal(chosen.requestPhotos,JSON.stringify(refs))
const broken=desktop()
broken.presentFrame=()=>null
assert.ok(!pair.confirm(pair.preview(simple,broken,now),broken,ops,now+100))
assert.ok(broken.frames[0].minimized)

// The explicit choice goes through the same gate as a classified request.
// Closing stdin before "start" must stop it without starting MCP discovery.
for(const [args,expected] of [
    [['ask','--prepared','split'],'split'],[['ask','--prepared','split-album'],'split-album'],
    [['ask','--prepared','album'],null],[['ask','--prepared','status'],null],
    [['ask','--prepared','split','--check'],null],[['ask','--prepared','split','--node','/tmp'],null],
    [['split','--prepared','split'],null]
]){
    const r=spawnSync('python3',['-IB','tools/tandem_host.py',...args],
                     {cwd:new URL('../',import.meta.url),encoding:'utf8',input:'',timeout:3000})
    assert.equal(r.error,undefined)
    assert.notEqual(r.status,0)
    const packets=r.stdout.trim().split('\n').filter(Boolean).map(s=>JSON.parse(s))
    assert.deepEqual(packets.filter(m=>m.stage==='planned'),expected?[{stage:'planned',task:expected}]:[])
    if(expected)assert.deepEqual(packets[1],{stage:'stopped'})
}
console.log('Pair launch preview, revocation, initial free layout and policy boundaries passed')
