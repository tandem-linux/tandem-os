"""Build an offline review from check-frame.sh or check-native-glass.sh --unified."""
from base64 import b64encode
import json
import math
from pathlib import Path
import subprocess
import sys

here=Path(__file__).resolve().parent
folder=Path(sys.argv[1]).resolve(strict=True)
metrics=folder/'metrics.json'
report=json.loads(metrics.read_text()) if metrics.is_file() else {}
unified='restore_order' in report.get('light',{}).get('control',{})
if unified:
    if (report.get('passed') is not True or report.get('renderer')!='software'
            or report.get('desktop_size')!=[1440,900] or report.get('niri')!='26.04'):
        raise ValueError('Expected verified 1440 × 900 niri software rendering')
    meta={t:report[t]['control'] for t in ('light','dark')}
else:
    meta=json.loads((folder/'frame.json').read_text())
paired=any('restore_order' in meta[t] for t in ('light','dark'))
layered=unified and any('menu_layer' in meta[t] for t in ('light','dark'))
marks=({t:meta[t]['chapters'] for t in ('light','dark')} if paired
       else json.loads((folder/'chapters.json').read_text()))

def media(path,mime):
    return 'data:'+mime+';base64,'+b64encode((folder/path).read_bytes()).decode('ascii')

def check_unified(theme,order):
    checks=report[theme]['glass']['checks']
    required={'ridge_through_title','strong_texture','blur','visible_delta','controls'}
    if not required.issubset(checks) or not all(value is True for value in checks.values()):
        raise ValueError('Incomplete glass verification')
    control=meta[theme]
    for name in ('overlap_delta','restored_photo_delta','restored_title_delta'):
        value=control.get(name)
        if (type(value) not in (int,float) or not math.isfinite(value)
                or not (value>10 if name=='overlap_delta' else 0<=value<1)):
            raise ValueError('Failed overlap or restoration check: '+name)
    # Check both the declared order and the actual sequence from niri-pair.drive.
    expected=[('menu',2),('activate',1),('minimize',1),('zoom',2),('minimize-enlarged',2)]
    for slot in order:
        expected.append(('restore',slot))
        if slot==2:
            expected.append(('unzoom',2))
    if order[-1]!=1:
        expected.append(('activate',1))
    events=control['events']
    if not isinstance(events,list) or len(events)!=len(expected):
        raise ValueError('Missing niri window operations')
    original={2:events[0]['rect'],1:events[1]['rect']}
    if layered:
        layer=control.get('menu_layer',{})
        expected_layer=dict(namespace='tandem-menu',layer='Top',keyboard_interactivity='None',
                            choice=[276,98],ack_slot=2,focused_slot=2)
        if (any(layer.get(key)!=value for key,value in expected_layer.items())
                or any(layer.get(k) is not True for k in ('desktop_focused','outside_dismissed_without_action',
                                                          'closed_after_selection'))
                or layer.get('blur_region')!=[208,42,234,166,17]
                or original[2]!=[162,74,908,580] or original[1]!=[452,292,826,452]
                or any(type(layer.get(k)) is not int or not 0<=layer[k]<=161*23
                       for k in ('hover_pixels','before_hover_pixels','closed_pixels'))
                or layer['hover_pixels']<1600 or layer['closed_pixels']>=100
                or layer['hover_pixels']-layer['before_hover_pixels']<1400):
            raise ValueError('Unverified menu overlay')
    zoom=events[3]['rect']
    for event,(action,slot) in zip(events,expected):
        hidden=action in ('minimize','minimize-enlarged')
        if (event.get('action')!=action or type(event.get('slot')) is not int
                or event['slot']!=slot or event.get('hidden') is not hidden):
            raise ValueError('Unexpected niri operation: '+action)
        enlarged=action in ('zoom','minimize-enlarged') or (action=='restore' and slot==2)
        reference=zoom if enlarged else original[slot]
        rect=event.get('rect')
        if not isinstance(rect,list) or rect!=reference or len(rect)!=4 or any(type(v) is not int for v in rect):
            raise ValueError('Unexpected niri window geometry')
        x,y,w,h=rect
        if not (0<=x<x+w<=1440 and 0<=y<y+h<=900):
            raise ValueError('Off-screen niri window geometry')
    if zoom[2]<=original[2][2] or zoom[3]<=original[2][3]:
        raise ValueError('Window did not enlarge')

def track(t):
    movie=t+'.mp4'
    info=json.loads(subprocess.check_output(['ffprobe','-v','error','-of','json',
                        '-show_entries','stream=codec_name,width,height,duration',folder/movie]))
    video,=info['streams']
    height=900 if unified else 810
    if (video['codec_name'],video['width'],video['height'])!=('h264',1440,height):
        raise ValueError(f'Expected a 1440 × {height} H.264 screen recording')
    required=('photo_region_checked','zoom_restore_exact','normal_restore_exact')
    if paired:
        required=('separate_pid_and_surface','same_app_id','duplicate_channel_refused','menu_switch',
                  'sibling_geometry_unchanged','both_hidden','both_closed')
        grant='old_grant_after_restore'
        if unified:
            required=('same_identity','sibling_unchanged','both_closed')
            grant='old_grant_after_return'
        order=meta[t].get('restore_order')
        if (order!=([1,2] if t=='light' else [2,1]) or any(type(i) is not int for i in order)
                or meta[t].get(grant)!='unavailable'):
            raise ValueError('Unexpected paired restore or authorization state')
        if unified:
            check_unified(t,order)
    if not all(meta[t].get(k) is True for k in required):
        raise ValueError('Missing verification')
    if not isinstance(marks[t],list) or any(type(v) not in (int,float) for v in marks[t]):
        raise ValueError('Expected numeric chapter times')
    at=[0,*map(float,marks[t]),float(video['duration'])]
    if len(at)!=5 or not all(map(math.isfinite,at)) or not all(a<b for a,b in zip(at,at[1:])):
        raise ValueError('Expected three ascending chapter times')
    data=dict(theme=t,at=at,movie=media(movie,'video/mp4'))
    if not unified:
        data['still']=media(t+'-normal.jpg','image/jpeg')
    else:
        data['menu']=media(t+'-menu.jpg','image/jpeg')
    if paired:
        data['order']=order
        for state in ('on','off'):
            for suffix in ('','-bar'):
                key=state+suffix
                data[key]=media(('' if unified else 'overlap/')+t+'-'+key+'.jpg','image/jpeg')
    else:
        data['dual']=media(t+'-zoom.jpg','image/jpeg')
    data['dock']=media(t+'-dock.jpg','image/jpeg')
    return data

# Share the mobile controls, offline security policy and theme/seek behaviour
# with the desktop viewer. Embed only fixed media types and numeric offsets.
template=(here/'../../apps/desktop/tests/contention-review.html').read_text()
head,body=template.split('<h1>',1)
script=body.split('<script>',1)[1]
head=head.replace('本机助手与许愿画室','独立窗口与 Dock').replace('</style>','''
.detail{aspect-ratio:520/130}
.detail img{width:276.923%;top:-520%;left:-95%}
.wide{aspect-ratio:16/9}
</style>''')
controls="""<h1>从 Dock 回到刚才那张照片</h1>
<div class="strip"><p>放大、收起、切图，再从程序坞恢复。两个窗口各自在独立的 Qt 进程中运行。</p><a id="save" download>下载实录 ↓</a></div>
<video id="movie" controls playsinline muted preload="metadata" aria-label="tandem OS 独立窗口实录"></video>
<nav class="chapters" aria-label="跳到操作步骤">
<button><small></small>放大窗口</button><button><small></small>收起与恢复</button>
<button><small></small>切换照片</button><button><small></small>回到原位</button></nav>
<section class="split"><div><h2>收起后，点「预览」找回窗口</h2>
<p>照片、窗口大小和位置都能保留。窗口失去焦点时，原来的 Agent 授权随即失效，恢复窗口也不会自动续权。</p>
<a id="still" download>保存普通窗口截图 ↓</a></div>
<div class="detail"><img id="crop" alt="黄灯收起后，程序坞显示预览入口"></div></section>
<section><div class="strip"><h2>放大时也能看见菜单和 Dock</h2><a id="pair" download>保存放大窗口截图 ↓</a></div>
<img class="wide" id="dual" alt="预览窗放大后仍可操作顶部菜单与底部 Dock">
<p>本次使用预览七安装包的桌面与独立测试程序。Rust 适配器只管理这一个自有预览窗。日常登录会话保持原样。</p></section>
<footer><span>4.1 预览七　·　Debian 13　·　私有 Wayland 会话</span><span>1440 × 810　·　软件渲染　·　无声实录</span></footer>
</main><script>"""
script=script.replace("'still','png'","'still','jpg'").replace("if(id!=='save')get(src).src=next[key]",
                "if(id!=='save')get(src).src=id==='still'?next.dock:next[key]")
if paired:
    head=head.replace('独立窗口与 Dock','双窗恢复与玻璃标题栏').replace('</style>','''
.wide{aspect-ratio:8/5;margin:14px 0}
.glass{display:flex;flex-shrink:0;gap:3px;padding:4px;border-radius:14px;background:var(--line)}
.glass button{padding:8px 16px;font-size:14px;border-radius:10px}
#bar{width:100%;display:block;border-radius:10px;margin:14px 0}
.downloads{display:flex;flex-wrap:wrap;gap:8px 22px}
</style>''')
    if unified:
        head=head.replace('</style>','''
video{aspect-ratio:8/5}
.detail img{left:-116%;top:-590%}
</style>''')
        session='niri'
        headline='玻璃标题栏，双窗独立收放'
        intro='在同一个私有 niri 会话里，观察标题栏下的背景模糊，再从菜单和 Dock 切换两个预览窗。'
        description='点击黄灯，窗口会移到独立工作区。点 Dock 里的编号，窗口就回到当前桌面。放大过的窗口会先恢复放大状态，另一个窗口的位置和大小不变。'
        menu='<a id="menuSave" download>保存菜单截图 ↓</a>'
        glass_text='实录中已开启玻璃效果。切换下方的对照图，比较同一主题下后窗山脊透过标题栏时的清晰度。'
        footer='预览八安装包配合新版源码　·　私有 niri 会话</span><span>1440 × 900　·　软件渲染　·　无声实录'
        if layered:
            headline='菜单越过浮窗，焦点留在桌面'
            intro='第一次点空白处收起菜单。第二次，蓝色选中行正好压在雪峰窗口上。点「预览 2」，雪峰才来到前面。'
            footer=footer.replace('预览八安装包配合新版源码','4.1 预览九')
    else:
        session='Sway'
        headline='两个预览窗，各自回到原位'
        intro='在顶部菜单切换窗口，分别收起，再从 Dock 逐个恢复。'
        description='这段实录来自私有 Sway 会话。同一应用的两个窗口分别运行在独立的 Qt 进程中。操作其中一个，另一个的大小和位置保持不变。'
        menu=''
        glass_text='这是独立的 niri 三进程叠窗实验。切换玻璃效果，观察前窗标题栏透出的后窗纹理。下方先看标题栏近景，再看完整桌面。'
        footer='4.1 预览八　·　Debian 13　·　软件渲染</span><span>Sway 无声实录 1440 × 810　·　niri 截图 1440 × 900'
    controls=f"""<h1>{headline}</h1>
<div class="strip"><p>{intro}</p><a id="save" download>下载实录 ↓</a></div>
<video id="movie" controls playsinline muted preload="metadata" aria-label="私有 {session} 会话的双窗操作实录"></video>
<nav class="chapters" aria-label="跳到操作步骤">
<button><small></small>顶部菜单切窗</button><button><small></small>收起和放大</button>
<button><small></small>Dock 依次恢复</button><button><small></small>单独关闭</button></nav>
<section class="split"><div><h2 id="order" aria-live="polite"></h2>
<p>{description}</p>
<div class="downloads"><a id="still" download>保存双窗截图 ↓</a>{menu}<a id="dockSave" download>保存 Dock 截图 ↓</a></div></div>
<div class="detail"><img id="crop" alt="两个预览窗收起后，Dock 中的两个恢复入口"></div></section>
<section><div class="strip"><h2>标题栏下的山脊</h2>
<div class="glass" role="group" aria-label="切换同主题玻璃效果"><button id="on">玻璃开</button><button id="off">玻璃关</button></div></div>
<p>{glass_text}</p>
<img id="bar" alt="前窗标题栏局部"><img class="wide" id="dual" alt="三个独立进程中的桌面与叠放窗口">
<div class="downloads"><a id="pair" download>下载当前原图 ↓</a><a id="barSave" download>下载标题栏近景 ↓</a></div></section>
<footer><span>{footer}</span></footer>
</main><script>"""
    if layered:
        controls=controls.replace('<section class="split">', '''<section><h2>菜单与标题栏交叠处</h2>
<p>菜单只接收自身范围内的指针输入。切换明暗主题可查看每段实录对应的合成画面。</p>
<img class="wide" id="menuDetail" alt="蓝色预览 2 菜单项覆盖在雪峰窗口标题栏上"></section>
<section class="split">''',1)
    script=script.replace(",['pair','dual','dual','jpg']","").replace('let active=-1','''let active=-1,glass='on'
function compare(state){
 glass=state
 const track=tracks[active]
 for(const id of ['on','off'])get(id).setAttribute('aria-pressed',String(id===state))
 for(const [id,img,key] of [['pair','dual',state],['barSave','bar',state+'-bar'],['dockSave','crop','dock']]){
  get(id).download=track.theme+'-'+key+'.jpg'
  get(id).href=track[key]
  get(img).src=track[key]
 }
}
for(const id of ['on','off'])get(id).onclick=()=>compare(id)''').replace('video.poster=next.still','''get('order').textContent=(i?'深色':'浅色')+'恢复顺序　'+next.order.join(' → ')
 compare(glass)
 video.poster=next.still''')
    if "['pair','dual','dual','jpg']" in script or 'compare(glass)' not in script:
        raise ValueError('Unexpected glass template')
    if unified:
        # The poster and the glass-on original are the same file. Embed it once.
        script=script.replace('const tracks=__TRACKS__','''const tracks=__TRACKS__
for(const track of tracks)track.still=track.on''').replace('compare(glass)','''compare(glass)
 if(get('menuDetail'))get('menuDetail').src=next.menu
 get('menuSave').href=next.menu
 get('menuSave').download=next.theme+'-menu.jpg' ''')
if script.count('__TRACKS__')!=1 or 'next.dock' not in script:
    raise ValueError('Unexpected template')
page=head+controls+script.replace('__TRACKS__',json.dumps([track('light'),track('dark')],allow_nan=False))
with (folder/'tandem-review.html').open('x') as f:
    f.write(page)
