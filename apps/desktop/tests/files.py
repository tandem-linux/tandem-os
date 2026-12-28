#!/usr/bin/env python3
"""Isolated native desktop test. Uses a new HOME, trash and index per run."""
import argparse,json,os,subprocess as sp,sys,shutil,tempfile,time
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument('theme',choices=['light','dark'])
p.add_argument('--output',type=Path)
p.add_argument('--bundle',type=Path)
p.add_argument('--service',action='store_true')
p.add_argument('--stress',action='store_true')
p.add_argument('--history',action='store_true',help='Run usage history, stars, tags and privacy tests in a private home')
p.add_argument('--index-grant',action='store_true',help='Test authorization of same-path replacement directories and albums')
p.add_argument('--ocr-search',type=Path,metavar='DIR',help='Search synthetic screenshots using the private index service')
p.add_argument('--ocr-query',default='如何申请退还差旅费的截图')
p.add_argument('--ocr-first',default='01.png')
p.add_argument('--mixed-search',action='store_true',help='Use the standard 12 screenshot set to test reference + text')
p.add_argument('--record-grant',action='store_true',help='Record paused directory replacement on private Wayland')
p.add_argument('--record-search',action='store_true',help='Record search and preview on the isolated review display')
a=p.parse_args()
if a.record_grant and not (a.output and a.index_grant):
    p.error('--record-grant requires --index-grant and --output')
if a.index_grant and (a.history or a.ocr_search or a.stress):
    p.error('--index-grant requires a dedicated run')
if a.record_search and not (a.output and a.ocr_search):
    p.error('--record-search requires --output and --ocr-search')
if a.mixed_search and not a.ocr_search:
    p.error('--mixed-search requires --ocr-search')
if a.ocr_search and (not a.service or a.history or a.stress):
    p.error('--ocr-search requires --service and a dedicated run')
if a.output:
    a.output.mkdir(exist_ok=True,parents=True)
base=Path(__file__).resolve().parents[1]
appRoot=(a.bundle or base).resolve()
tmp=tempfile.TemporaryDirectory(prefix='tandem-files-')
sandbox=Path(tmp.name)
home=sandbox/'Work'
home.mkdir()
env=dict(os.environ,HOME=str(home),XDG_CONFIG_HOME=str(sandbox/'config'),XDG_DATA_HOME=str(sandbox/'data'),XDG_CACHE_HOME=str(sandbox/'cache'),GIO_USE_VFS='local',QT_SCALE_FACTOR='1',QT_AUTO_SCREEN_SCALE_FACTOR='0')
env.pop('TANDEM_WISH_URL',None)
if not a.ocr_search:env.pop('TANDEM_SEMANTIC_DIR',None)
def fixture():
    for name in ['旅行资料','拍摄原片','品牌素材']: (home/name).mkdir()
    (home/'拍摄清单.md').write_text('海岸拍摄计划\n\n1. 记忆卡 / 三脚架\n2. 等待日落\n3. 海边远景')
    (home/'旅行资料'/'行程安排.txt').write_text('白崖海岸\n沿着海岸向东走。')
    (home/'工作笔记.txt').write_text('周三的主题是海岸与远山。')
    shutil.copyfile(base/'assets/wallpaper-light.jpg',home/'白崖海岸.jpg')
    shutil.copyfile(base/'assets/wallpaper-dark.jpg',home/'蓝调时刻.jpg')
    (home/'.ignore').write_text('private')
    if shutil.which('inkscape'):
        for key,name in [('dawn','东方日出'),('form','构成练习'),('wave','涟漪')]:
            sp.run(['inkscape',str(base/'tests/art'/(key+'.svg')),'--export-width=1100','--export-filename='+str(home/(name+'.png'))],env=env,check=True,capture_output=True,timeout=15)
if a.ocr_search:
    assert env.get('TANDEM_SEMANTIC_DIR'), 'A trusted local semantic model directory is required'
    samples=sorted(a.ocr_search.glob('*.png'))
    assert len(samples)>1 and a.ocr_first in [p.name for p in samples],(a.ocr_search,a.ocr_first,len(samples))
    for sample in samples:
        assert sample.is_file() and not sample.is_symlink() and not sample.name.startswith('.')
        shutil.copyfile(sample,home/sample.name)
else:
    fixture()
if a.history:
    # The modification date deliberately differs from the day of first use.
    stamp=time.time()-10*86400
    os.utime(home/'拍摄清单.md',(stamp,stamp))
    (home/'account.pem').write_text('test only')
    (home/'alias.txt').symlink_to(home/'工作笔记.txt')
service=None
env['TANDEM_INDEX_MODE']='embedded'
if a.service:
    from activation import Activation
    runtime=sandbox/'run'
    if env.get('WAYLAND_DISPLAY','').startswith('wayland-'):
        env['WAYLAND_DISPLAY']=str(Path(env['XDG_RUNTIME_DIR'])/env['WAYLAND_DISPLAY'])
    service=Activation(appRoot,env,'run-indexd.sh','index.sock',runtime,ocr_search=bool(a.ocr_search))
    env.update(XDG_RUNTIME_DIR=str(runtime),TANDEM_INDEX_MODE="service")
    if a.index_grant:
        # A directly chosen folder outside the indexed tree remains usable
        # offline. Later the same card switches to an authorized search.
        local=sandbox/'LocalAlbum'
        local.mkdir()
        shutil.copyfile(base/'assets/wallpaper-dark.jpg',local/'local.jpg')
        cards={'shown':['photos','recent'],'folder':str(local),'showDesktopCards':True}
        settings=sandbox/'config/tandem/desktop.ini'
        settings.parent.mkdir(parents=True,exist_ok=True)
        settings.write_text('[General]\nwidgets='+json.dumps(json.dumps(cards))+'\n')
    service.start()
def start():
    return sp.Popen([str(appRoot/'run.sh'),'--offline','--inspect','--'+a.theme],env=env,stdin=sp.PIPE,stdout=sp.PIPE,text=True)
def cmd(action='state',**k):
    app.stdin.write(json.dumps(dict(action=action,**k))+'\n')
    app.stdin.flush()
    if action=='quit':return
    line=app.stdout.readline()
    assert line,app.poll()
    return json.loads(line)
def f():return cmd()['files']
def wait(predicate,timeout=7):
    end=time.monotonic()+timeout
    while time.monotonic()<end:
        if predicate():return
        time.sleep(.07)
    raise AssertionError(cmd())
def find(name,opt=False):
    for obj,label,x,y,*_ in reversed(cmd('items')):
        if name in (obj,label) and x>0 and y>0:return x,y
    if opt:return
    raise AssertionError((name,cmd(),[e[0] for e in cmd('items') if e[0].startswith('fm-')]))
def tap(name,delay=.14,right=False):
    x,y=find(name) if isinstance(name,str) else name
    for op in ['move','press','release']:
        cmd(op,x=x,y=y,right=right);time.sleep(.035)
    time.sleep(delay)
def key(k,mod=0):
    cmd('key',key=k if isinstance(k,int) else ord(k),mod=mod)
    time.sleep(.12)
def typein(v):
    cmd('text',text=v);time.sleep(.11)
def grab(which):
    print(which,flush=True)
    if a.output:
        path=a.output/(which+'-'+a.theme+'.png')
        cmd('move',x=1310,y=690);time.sleep(.33)
        cmd('capture',file=str(path.resolve()))
        assert path.stat().st_size>14000
def stop():
    if app.poll() is None:cmd('quit');assert app.wait(timeout=8)==0
def fds():return len(list(Path('/proc',str(app.pid),'fd').iterdir()))
def drag(src,dest):
    x,y=find(src);u,v=find(dest)
    cmd('move',x=x,y=y);cmd('press',x=x,y=y)
    for j in range(1,16):
        cmd('move',x=round(x+(u-x)*j/15),y=round(y+(v-y)*j/15),held=True);time.sleep(.015)
    cmd('release',x=u,y=v);time.sleep(.25)
ctrl=0x04000000
esc,enter,backspace=0x01000000,0x01000004,0x01000003
entry='fm-entry-0-'
movie=None
def check_index_grant():
    global app, movie
    # The selection, album, and both same-named directories only exist in
    # this disposable profile. A stopped service must not leave stale tiles.
    time.sleep(.35)
    # A folder selected before the first grant can be replaced while the
    # confirmation sheet remains open. The new directory needs a fresh choice.
    chosen=home/'品牌素材'
    tap(entry+chosen.name);key(enter)
    wait(lambda:f()['folder']==str(chosen))
    def label(key):
        return next((row[1] for row in cmd('items') if row[0]==key),None)
    def toggle_desktop():
        key('D',0x08000000)
        time.sleep(.6)  # Let the file window finish moving to/from the dock.
    tap('fm-index')
    assert ('本机后台服务' if service else '桌面内置索引') in label('fm-index-status')
    tap('fm-use-folder')
    chosen.rename(sandbox/'Original')
    chosen.mkdir()
    tap('fm-accept')
    assert f()['overlay']=='index' and not f()['indexRoot'] and not f()['indexed']
    key(esc);tap('fm-home')
    wait(lambda:f()['folder']==str(home))
    print('PASS replaced directory refused at first confirmation',flush=True)
    tap('fm-index')
    tap('fm-use-folder')
    tap('fm-accept')
    wait(lambda:not f()['indexBusy'] and f()['indexed']>=8 and not f()['overlay'],20)
    if service:
        wait(lambda:find('widget-photo-image',True) and label('widget-recent-0'))
        toggle_desktop();tap('widget-recent')
        wait(lambda:label('recent-0'))
        service.stop()
        wait(lambda:not f()['indexOnline'] and label('panel-recent-status'))
        assert '未连接' in label('widget-recent-status')==label('panel-recent-status')
        assert not label('widget-recent-0') and not label('recent-0')
        assert find('widget-photo-image') and not label('widget-photo-status') and not cmd()['album']
        grab('recent-offline')
        service.start()
        wait(lambda:f()['indexOnline'] and label('recent-0') and label('widget-recent-0'),20)
        key(esc);toggle_desktop()
        print('PASS local folder stays visible while recent files clear and recover',flush=True)
    tap('dock-studio',.7)
    tap('studioPrompt');typein('把今天的照片生成桌面相册');tap('studioSubmit')
    wait(lambda:cmd()['album']>=2)
    tap('studio-close',.55)
    album=cmd()['album']
    stop()
    app=start()
    wait(lambda:f() and f()['indexOnline'] and cmd()['album']==album,12)
    print('PASS restored authorized album',album,flush=True)
    if service:
        toggle_desktop();tap('widget-photos')
        wait(lambda:find('nextPhoto',True))
        service.stop()
        wait(lambda:not f()['indexOnline'] and label('panel-photo-status'))
        assert '未连接' in label('widget-photo-status')==label('panel-photo-status')
        assert not find('widget-photo-image',True) and not find('nextPhoto',True) and not find('重新读取',True)
        assert not cmd()['album'] and not label('widget-recent-0')
        grab('album-offline')
        service.start()
        wait(lambda:cmd()['album']==album and find('nextPhoto',True) and label('widget-recent-0'),20)
        assert find('widget-photo-image') and find('重新读取') and not label('panel-photo-status')
        key(esc);toggle_desktop()
        print('PASS indexed album clears without exposing the local folder and restores after reconnect',flush=True)
        tap('fm-index')
        tap('fm-forget')
        assert label('fm-accept')=='确认清除'
        service.stop()
        wait(lambda:not f()['indexOnline'] and not cmd()['album'])
        assert not label('fm-accept') and not label('fm-browse') and not label('fm-ocr')
        assert '未连接' in label('fm-index-status') and '项' not in label('fm-index-status')
        assert label('fm-cancel')=='关闭'
        service.start()
        wait(lambda:f()['indexOnline'] and cmd()['album']==album,20)
        wait(lambda:label('fm-accept')=='查看结果')
        assert label('fm-forget')=='清除索引…' and '未连接' not in label('fm-index-status')
        key(esc)
        print('PASS offline settings hide stale rows and revoke pending clear, reconnect restores saved config',flush=True)
        print('PASS offline tiles emptied and same grant reconnected',flush=True)

        # Hold only our private indexer so this assertion doesn't race a fast
        # response. An outstanding search must not be presented as zero hits.
        import signal
        tap('status-search')
        wait(lambda:cmd()['focus']=='finderInput')
        service.proc.send_signal(signal.SIGSTOP)
        try:
            typein('tandemnofile4829')
            wait(lambda:label('finder-status')=='正在搜索文件…')
        finally:
            service.proc.send_signal(signal.SIGCONT)
        wait(lambda:label('finder-status')=='没有找到匹配的项目')
        key('A',ctrl);typein('byha')
        hit='finder-file-白崖海岸.jpg'
        thumb='finder-photo-白崖海岸.jpg'
        wait(lambda:find(hit,True) and find(thumb,True))
        service.stop()
        wait(lambda:not f()['indexOnline'] and label('finder-status')=='文件索引未连接，正在重试')
        assert not find(hit,True) and not find(thumb,True) and label('finderInput')=='byha'
        grab('finder-offline')
        key(enter)  # Don't open a file on behalf of a disconnected request.
        service.start()
        wait(lambda:f()['indexOnline'] and find(hit,True) and find(thumb,True) and cmd()['album']==album,20)
        assert label('finderInput')=='byha' and not label('finder-status')
        grab('finder-reconnected')
        key(esc)
        print('PASS global search distinguishes pending, empty and offline; same query restored on reconnect',flush=True)
    if a.record_grant:
        from private_record import Recorder
        target=a.output/('grant-'+a.theme+'.mp4')
        if os.path.lexists(target):raise FileExistsError(target)
        movie=Recorder(target.resolve())
        movie.start()
        time.sleep(1.1)
    time.sleep(.55)
    tap('fm-home',.4)
    wait(lambda:f()['folder']==str(home))
    tap('fm-index')
    wait(lambda:f()['overlay']=='index')
    tap('fm-pause')
    wait(lambda:'暂停' in f()['indexStatus'])
    # Replace while the sheet is open and indexing is paused. Revocation
    # must reach QML without a manual refresh or a search.
    if movie:time.sleep(1.2)
    old=sandbox/'Previous'
    home.rename(old)
    home.mkdir()
    shutil.copyfile(old/'白崖海岸.jpg',home/'白崖海岸.jpg')
    (home/'new.txt').write_text('新的可见内容')
    wait(lambda:'重新选择' in f()['indexStatus'] and not cmd()['album'] and not f()['indexed'])
    assert f()['indexRoot']==str(home) and not f()['shown'] and not f()['selected'], f()
    if service:
        assert label('widget-recent-status')=='请重新授权索引目录' and not label('widget-recent-0')
    print('PASS paused swap revoked album without user input',flush=True)
    if movie:time.sleep(1.4)
    key(esc)
    if movie:time.sleep(.75)
    tap('fm-index')
    wait(lambda:f()['overlay']=='index')
    grab('expired')
    if movie:time.sleep(1.25)
    elif f()['ocrReady']:
        tap('fm-ocr');key(enter)
        assert not f()['ocr'] and f()['overlay']=='index' and not f()['indexed']
        tap('fm-ocr')
    tap('fm-use-folder')
    grab('reselect')
    if movie:time.sleep(1.1)
    tap('fm-accept')
    wait(lambda:not f()['overlay'] and '暂停' in f()['indexStatus'])
    tap('fm-index');tap('fm-pause')
    wait(lambda:not f()['indexBusy'] and f()['indexed']==2)
    tap('fm-accept')
    wait(lambda:not f()['overlay'] and f()['shown']==2)
    assert not cmd()['album']
    if movie:
        time.sleep(1.8)
        finished,movie=movie,None
        finished.finish()
    print('PASS explicit reselect indexed two replacement files without restoring old album',flush=True)
    stop()
    app=start()
    wait(lambda:f() and f()['indexOnline'] and not f()['indexBusy'] and f()['indexed']==2,15)
    time.sleep(.6)
    assert not cmd()['album']
    tap('fm-index');tap('fm-forget');tap('fm-accept')
    wait(lambda:not f()['indexRoot'] and not f()['indexed'])
    assert (home/'白崖海岸.jpg').read_bytes()==(old/'白崖海岸.jpg').read_bytes()
    print('PASS no replay across restart, cleared only the cache',flush=True)


def check_ocr_search():
    global movie
    assert f()['ocrReady'] and not f()['ocr'],f()
    # Under software rendering the list can have data before the window
    # finishes its opening animation. Click only once at a settled location.
    def index_ready():
        pos=find('fm-index',True)
        if not pos:return False
        time.sleep(.32)
        return find('fm-index',True)==pos
    wait(index_ready)
    tap('fm-index')
    wait(lambda:f()['overlay']=='index')
    tap('fm-use-folder');tap('fm-ocr')
    assert not f()['indexRoot'] and not f()['ocr'],f()
    tap('fm-accept')
    wait(lambda:f()['indexRoot']==str(home) and f()['ocr'] and not f()['overlay'],15)
    wait(lambda:not f()['indexBusy'] and f()['indexed']==len(samples),90)
    if a.record_search:
        from private_record import Recorder
        target=a.output/('search-'+a.theme+'.mp4')
        if os.path.lexists(target):raise FileExistsError(target)
        movie=Recorder(target.resolve())
        movie.start()
        time.sleep(.9)
    tap('fm-search')
    if movie:
        for c in a.ocr_query:typein(c)
    else:typein(a.ocr_query)
    def first_row():
        items=cmd('items')
        grid=next(i for i in items if i[0]=='fm-grid-0')
        _,_,x,y,w,h=grid
        rows=sorted((i for i in items if i[0].startswith(entry)
                     and abs(i[2]-x)<w/2 and abs(i[3]-y)<h/2),key=lambda i:i[3])
        if not rows:return ('',[])
        name,_,cx,cy,cw,ch=rows[0]
        labels=[label for _,label,lx,ly,*_ in items
                if label and abs(lx-cx)<cw/2 and abs(ly-cy)<ch/2]
        return name[len(entry):],labels
    wait(lambda:f()['query']==a.ocr_query and not f()['reading']
         and '图片文字语义' in first_row()[1],20)
    name,labels=first_row()
    assert name==a.ocr_first and name in labels and '图片文字语义' in labels,(name,labels)
    tap(entry+name)
    wait(lambda:f()['selected']==[str(home/name)])
    assert f()['indexRemote'] and f()['indexOnline'] and not f()['error'],f()
    grab('ocr-search')
    print('PASS service QML',a.theme,'indexed',len(samples),'query',a.ocr_query,
          'hits',f()['shown'],'first',name,'labels',labels,flush=True)
    if movie:
        time.sleep(1.4)
        key(' ')
        wait(lambda:f()['overlay']=='quick')
        grab('ocr-preview')
        time.sleep(2.3)
        key(esc)
        wait(lambda:not f()['overlay'])
        time.sleep(1)
    if a.mixed_search:
        def pause():
            if movie:time.sleep(1.1)
        def reference_ready():
            state=f()
            return state['reference'] and not state['reading'] and not state['query'] and state['shown']==len(samples)
        tap(entry+name,right=True)
        pause()
        tap('fm-action-similar',.46)
        wait(reference_ready)
        assert find('fm-reference-0') and first_row()[0]==name
        grab('reference')
        pause()
        tap('fm-search')
        for c in '预约教练':typein(c)
        wait(lambda:f()['query']=='预约教练' and not f()['reading'] and first_row()[0]=='09.png')
        assert f()['reference'] and '图片文字 · 按图排序' in first_row()[1],(f(),first_row())
        grab('mixed')
        pause()
        tap(entry+'09.png')
        key(' ')
        wait(lambda:f()['overlay']=='quick')
        grab('wrapped')
        pause()
        key(esc)
        wait(lambda:not f()['overlay'])
        tap('fm-clear')
        wait(reference_ready)
        pause()
        tap('fm-search')
        typein('夜间摄影技巧')
        wait(lambda:not f()['reading'] and first_row()[0]=='06.png')
        assert f()['reference'] and '图片文字语义 · 按图排序' in first_row()[1],first_row()
        grab('mixed-meaning')
        pause()
        tap('fm-remove-reference-0')
        wait(lambda:not f()['reference'] and not f()['reading'] and first_row()[0]=='06.png')
        assert f()['query']=='夜间摄影技巧' and '图片文字语义' in first_row()[1],(f(),first_row())
        pause()
        print('PASS reference + wrapped exact + semantic, clear text or image independently',flush=True)
    if movie:
        movie.finish()
        movie=None
        print('PASS opened the actual search result and returned to the list',flush=True)
    if a.mixed_search:
        tap(entry+'06.png',right=True)
        tap('fm-action-similar',.46)
        wait(reference_ready)
        tap('fm-search')
        typein('海豚的叫声')
        wait(lambda:f()['reference'] and not f()['reading'] and f()['shown']==0)
        assert not f()['error']
        key(esc)
        wait(reference_ready)
        key(esc)
        wait(lambda:not f()['reference'] and not f()['reading'] and f()['shown']==len(samples))
        print('PASS empty mixed result and two-stage Esc',flush=True)
        tap('fm-back')
        wait(lambda:not f()['reading'] and f()['selected']==[str(home/'06.png')])
        tap(entry+'06.png',right=True)
        tap('fm-action-similar',.46)
        wait(reference_ready)
        tap('fm-search')
        typein('预约教练')
        wait(lambda:not f()['reading'] and first_row()[0]=='09.png')
        key('T',ctrl)
        wait(lambda:f()['tab']==1 and not f()['reference'])
        tap('fm-tab-0')
        wait(lambda:f()['reference'] and f()['query']=='预约教练' and not f()['reading'] and first_row()[0]=='09.png')
        def resize(width,height):
            frame=next(t for t in cmd()['frames'] if t[0]=='files')
            x,y,w,h=frame[2:6]
            cmd('move',x=x+w-6,y=y+h-6)
            cmd('press',x=x+w-6,y=y+h-6)
            for step in range(1,7):
                cmd('move',x=x+w-6+round((width-w)*step/6),y=y+h-6+round((height-h)*step/6),held=True)
                time.sleep(.04)
            cmd('release',x=x+width-6,y=y+height-6)
            wait(lambda:next(t for t in cmd()['frames'] if t[0]=='files')[4:6]==[width,height])
        tap('fm-split')
        wait(lambda:f()['split'])
        resize(700,230)
        wait(lambda:not f()['split'] and f()['reference'] and first_row()[0]=='09.png')
        grid=next(i for i in cmd('items') if i[0]=='fm-grid-0')
        assert grid[5]>=66,grid
        grab('compact')
        # Leave room for both themes' Dock when dragging the lower corner.
        resize(1040,560)
        wait(lambda:f()['split'] and f()['reference'])
        tap('fm-split')
        wait(lambda:not f()['split'])
        print('PASS 700x230 compact result, restored split and active reference',flush=True)
        tap('fm-tab-1')
        wait(lambda:f()['tab']==1 and not f()['reference'])
        print('PASS explicit reference from restored highlight and per-tab search state',flush=True)
    tap('fm-index');tap('fm-forget');tap('fm-accept')
    wait(lambda:not f()['indexRoot'] and not f()['ocr'] and not f()['indexed'],10)
    if a.mixed_search:
        # Clearing retains the settings sheet for a new directory choice.
        wait(lambda:f()['overlay']=='index' and not f()['indexBusy'])
        tap('fm-cancel')
        wait(lambda:not f()['overlay'])
        tap('fm-tab-0')
        wait(lambda:f()['tab']==0 and not f()['reading'])
        assert not f()['reference'] and not f()['query'] and not f()['shown'] and not f()['error'],f()
        print('PASS inactive tab forgot its reference and query on revocation',flush=True)
    assert all((home/p.name).is_file() for p in samples)
    print('PASS cleared private index, synthetic images retained',flush=True)

def check_history():
    import datetime,re
    global app
    def side(name,n):
        tap('fm-side-'+name)
        wait(lambda:f()['folder']=='@'+name and f()['shown']==n and not f()['reading'])
    def preview(name):
        tap(entry+name); key(' ')
        assert f()['overlay']=='quick',f()
        key(esc)
    def mark(name,k):
        tap(entry+name,right=True);tap('fm-action-'+k)
    side('used',0)
    tap('fm-side-home')
    preview('拍摄清单.md')
    side('used',1)
    assert find('fm-date-今天') and not find('fm-date-更早',True)
    assert not f()['indexRoot']
    stop()
    # Exercise local-calendar grouping without changing the machine clock.
    settings=sandbox/'config/tandem/desktop.ini'
    then=datetime.datetime.now().replace(hour=12,minute=0)-datetime.timedelta(days=1)
    saved=settings.read_text().splitlines(keepends=True)
    settings.write_text(''.join(re.sub(r'\b\d{13}\b',str(int(then.timestamp()*1000)),s) if s.startswith('fm.history.v1=') else s for s in saved))
    app=start()
    wait(lambda:f() and f()['folder']=='@used' and find('fm-date-昨天',True))
    time.sleep(.35);tap('fm-side-home')
    wait(lambda:find(entry+'工作笔记.txt',True))
    for name in ('account.pem','alias.txt','工作笔记.txt','白崖海岸.jpg','蓝调时刻.jpg'):
        preview(name)
    mark('白崖海岸.jpg','star');mark('白崖海岸.jpg','travel');mark('工作笔记.txt','design')
    side('star',1);assert find(entry+'白崖海岸.jpg')
    side('travel',1);assert find(entry+'白崖海岸.jpg')
    side('design',1);assert find(entry+'工作笔记.txt')
    side('used',4)
    assert find('fm-date-今天') and find('fm-date-昨天')
    assert not find(entry+'account.pem',True) and not find(entry+'alias.txt',True)
    grab('recent')
    tap('fm-filter-photo');assert f()['shown']==2
    tap('fm-filter-all');tap('fm-mode');assert find('fm-date-昨天')
    tap('fm-mode');tap(entry+'工作笔记.txt');key(0x01000031)
    typein('改名后.txt');tap('fm-accept')
    wait(lambda:find(entry+'改名后.txt',True))
    side('design',1);assert find(entry+'改名后.txt')
    # Replacing a previously tagged object at the same path must not inherit it.
    (home/'改名后.txt').rename(home/'保留.txt')
    (home/'改名后.txt').write_text('different file')
    side('used',3);side('design',0)
    side('used',3)
    tap('fm-history-0');tap('fm-erase');tap('fm-cancel')
    assert f()['shown']==3
    tap('fm-history-0');tap('fm-record');tap('fm-erase');tap('fm-accept')
    wait(lambda:f()['shown']==0)
    side('star',1);preview('白崖海岸.jpg');side('used',0)
    stop()
    saved=settings.read_text()
    assert 'account.pem' not in saved and 'alias.txt' not in saved
    app=start();wait(lambda:f() and f()['folder']=='@used')
    time.sleep(.35);side('travel',1)
    tap('fm-history-0');tap('fm-erase');tap('fm-erase-marks');tap('fm-accept')
    wait(lambda:f()['shown']==0)
    side('star',0);side('used',0)
    assert (home/'白崖海岸.jpg').exists() and (home/'改名后.txt').read_text()=='different file'
    print('PASS open time vs mtime, calendar grouping, grid/list, tags, stars, rename, replacement, private files, clear, disable and restart',flush=True)
app=start()
try:
    time.sleep(.77)
    tap('dock-files',.85)
    wait(lambda:f()['shown']==len(samples) if a.ocr_search else f()['shown']>3)
    wait(lambda: f()['indexOnline'])
    assert f()['indexRemote']==a.service
    assert not f()['indexRoot']
    if a.index_grant:
        check_index_grant()
        sys.exit(0)
    if a.ocr_search:
        check_ocr_search()
        sys.exit(0)
    if a.history:
        check_history()
        sys.exit(0)
    grab('desktop')
    tap('fm-filter-photo')
    wait(lambda:not f()['reading'] and f()['shown']>=2 and not f()['selected'])
    tap('dock-settings',.6)
    wait(lambda:cmd()['active']=='settings')
    key('W',ctrl)
    wait(lambda:cmd()['active']=='files')
    key('A',ctrl)
    wait(lambda:len(f()['selected'])==f()['shown'] and f()['shown']>=2)
    print('PASS keyboard selection after closing Settings without refocusing the grid',flush=True)
    tap(entry+'白崖海岸.jpg');key(' ')
    assert f()['overlay']=='quick',cmd()
    grab('preview')
    key(esc);tap('fm-filter-all')
    tap('fm-index')
    assert f()['overlay']=='index',cmd()
    tap('fm-use-folder');tap('fm-accept')
    wait(lambda:not f()['indexBusy'] and f()['indexed']>=8,25)
    print('index count',f()['indexed'],flush=True)
    if service:
        service.stop()
        wait(lambda:not f()['indexOnline'])
        service.start()
        wait(lambda:f()['indexOnline'] and not f()['indexBusy'] and f()['indexed']>=8,15)
        print('PASS index reconnect and scope restore',flush=True)
    if f()['ocrReady']:
        tap('fm-index');tap('fm-ocr')
        assert not f()['ocr'] and not f()['indexBusy']
        key(esc)
        assert not f()['overlay'] and not f()['ocr']
        print('PASS cancel OCR without rebuilding',flush=True)
    tap('fm-search');typein('改写');key('A',ctrl);typein('海岸')
    wait(lambda:f()['query']=='海岸' and not f()['selected'])
    wait(lambda:f()['shown']==4)
    grab('content')
    tap(entry+'行程安排.txt');tap('fm-show-0')
    wait(lambda:f()['folder']==str(home/'旅行资料'))
    assert f()['selected']==[str(home/'旅行资料/行程安排.txt')]
    tap('fm-home')
    tap('fm-tab-add');assert f()['tabs']==2
    tap('fm-close-tab-1')
    assert f()['tabs']==1
    tap('fm-new-0');typein('归档');tap('fm-accept')
    wait(lambda:(home/'归档').is_dir())
    tap('fm-split')
    wait(lambda:find('fm-entry-1-归档',True))
    tap('fm-entry-1-归档');key(enter)
    wait(lambda:f()['folder2']==str(home/'归档'))
    grab('split')
    drag(entry+'工作笔记.txt','fm-grid-1')
    assert f()['overlay']=='transfer',cmd()
    tap('fm-accept')
    dst=home/'归档/工作笔记.txt'
    wait(lambda:dst.is_file() and not (home/'工作笔记.txt').exists())
    wait(lambda:find('fm-entry-1-工作笔记.txt',True))
    tap('fm-entry-1-工作笔记.txt')
    key('I',ctrl)
    wait(lambda:f()['overlay']=='info')
    grab('permissions')
    original=dst.stat().st_mode&511
    tap('fm-perm-4');tap('fm-accept')
    wait(lambda:dst.stat().st_mode&511==original^4)
    tap(entry+'拍摄清单.md');key('C',ctrl)
    tap('fm-grid-1');assert f()['current']==1,cmd();key('V',ctrl)
    copy=home/'归档/拍摄清单.md'
    wait(lambda:copy.exists())
    assert copy.read_bytes()==(home/'拍摄清单.md').read_bytes()
    tap('fm-entry-1-拍摄清单.md')
    key(0x01000031)
    assert f()['overlay']=='rename',cmd()
    typein('清单副本.md');tap('fm-accept')
    wait(lambda:not copy.exists() and (home/'归档/清单副本.md').exists())
    tap('fm-entry-1-清单副本.md')
    key(0x01000007);tap('fm-accept')
    wait(lambda:not (home/'归档/清单副本.md').exists())
    original=home/'归档/清单副本.md'
    def in_trash(side=0):
        state=cmd()
        ids=[frame[0] for frame in state['frames']]
        assert state['active']=='files' and ids.count('files')==1 and 'trash' not in ids, state
        assert state['files']['folder']=='trash:///' and state['files']['current']==side, state
        assert not state['files']['taskRefs'] and not state['files']['renameRefs']
    tap('fm-side-trash')
    wait(lambda:find('fm-entry-1-清单副本.md',True))
    in_trash(1)
    tap('fm-back')
    wait(lambda:f()['folder']==str(home/'归档'))
    tap('fm-split')
    assert not f()['split'] and f()['folder']==str(home)
    tap('dock-trash')
    wait(lambda:find('fm-entry-0-清单副本.md',True))
    in_trash()
    tap('fm-entry-0-清单副本.md',right=True)
    assert not find('fm-action-delete',True) and not find('fm-action-move',True)
    grab('trash-menu')
    tap('fm-action-restore')
    assert f()['overlay']=='restore'
    tap('fm-cancel')
    assert not original.exists()
    tap('fm-back')
    wait(lambda:f()['folder']==str(home))
    tap('fm-forward')
    in_trash()
    tap('fm-footer-action')
    wait(lambda:find('fm-return',True))
    assert cmd()['active']=='files'
    tap('fm-return')
    wait(lambda:find('fm-entry-0-清单副本.md',True))
    in_trash()
    tap('fm-tab-add')
    wait(lambda:f()['tabs']==2 and f()['folder']==str(home))
    tap('fm-close-tab-1')
    wait(lambda:find('fm-entry-0-清单副本.md',True))
    in_trash()
    tap('fm-entry-0-清单副本.md');grab('trash')
    tap('fm-show-0');tap('fm-accept')
    wait(lambda:original.exists() and not f()['working'])
    assert original.read_bytes()==(home/'拍摄清单.md').read_bytes()
    tap('fm-side-home')
    wait(lambda:f()['folder']==str(home))
    tap('status-search');typein('回收站')
    tap('finder-trash')
    in_trash()
    tap('fm-back')
    wait(lambda:find(entry+'白崖海岸.jpg',True))
    tap(entry+'白崖海岸.jpg',right=True)
    grab('file-menu')
    tap('fm-action-similar',.46)
    wait(lambda:f()['shown']>=2 and f()['category']=='photo')
    grab('similar')
    tap('fm-home');tap('status-search');typein('byha')
    wait(lambda:find('finder-file-白崖海岸.jpg',True) and find('finder-photo-白崖海岸.jpg',True))
    grab('global')
    key(enter);wait(lambda:f()['selected']==[str(home/'白崖海岸.jpg')])
    if a.stress:
        time.sleep(.5);baseline=fds()
        for i in range(50):
            key(' ');key(esc)
            if i%5==0:key(0x01000034)
        time.sleep(1);after=fds()
        print('Preview cycles 50, fd before/after',baseline,after,flush=True)
        assert after<=baseline+2
        def written():
            return int(dict(line.split(': ') for line in Path('/proc',str(app.pid),'io').read_text().splitlines())['write_bytes'])
        before=written();time.sleep(3)
        print('Desktop idle 3s write_bytes delta',written()-before,flush=True)
    tap('dock-studio',.7);tap('studioPrompt');typein('把今天的照片生成桌面相册');tap('studioSubmit')
    wait(lambda:cmd()['album']>=2)
    tap('studio-close',.45);tap('files-minimize',.9);grab('album');tap('dock-files',.9)
    print('PASS photo wish',cmd()['album'],flush=True)
    stop();app=start();time.sleep(.8)
    wait(lambda:f() and f()['indexRoot']==str(home))
    tap('fm-index');tap('fm-forget');tap('fm-accept')
    wait(lambda:not f()['indexRoot'] and not cmd()['album'])
    print('PASS QML real browsing, preview, search, tabs, split drag, permissions, clipboard, rename, trash/restore, visual search, global pinyin, restart and clear',flush=True)
    # Both old window IDs could be saved, in either order. Only use
    # synthetic settings in this test's private XDG_CONFIG_HOME.
    settings=sandbox/'config/tandem/desktop.ini'
    old_files={'id':'files','arg':str(home/'归档'),'min':True}
    old_trash={'id':'trash','front':True}
    for legacy in ([old_files,old_trash],[old_trash,old_files],[old_trash]):
        stop()
        settings.write_text('[General]\nsession='+json.dumps(json.dumps(legacy))+'\n')
        app=start()
        wait(lambda:f() and f()['folder']=='trash:///' and cmd()['active']=='files')
        in_trash()
        time.sleep(.8)
        tap('fm-back')
        wait(lambda:f()['folder']==str(home/'归档' if old_files in legacy else home))
    print('PASS legacy standalone Trash and dual-window sessions restore a single Files window with Back history',flush=True)
finally:
    try:
        if movie:movie.finish()
    finally:
        try:stop()
        finally:
            if service:service.stop()
            tmp.cleanup()
