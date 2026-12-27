#!/usr/bin/env python3
"""Exercise the real QML shell using temporary application storage. Start an
isolated D-Bus session first if enabling --notifications. Never powers off,
enters credentials or calls a lock method."""
import argparse, json, os, subprocess as sp, tempfile, time, sys
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument('theme',choices=['light','dark'])
p.add_argument('--output',type=Path)
p.add_argument('--notifications',action='store_true')
p.add_argument('--gateway',action='store_true')
a=p.parse_args()
root=Path(__file__).resolve().parents[1]
profile=tempfile.TemporaryDirectory()
env=dict(os.environ,XDG_CONFIG_HOME=profile.name)
if a.output:a.output.mkdir(parents=True,exist_ok=True)
def start(welcome=False):
    cmd=[str(root/'run.sh'),'--inspect','--'+a.theme]
    if a.gateway:
        assert env.get('TANDEM_WISH_URL','').startswith('http://127.0.0.1:') or env.get('TANDEM_WISH_URL')=='unix'
        cmd.append('--no-weather')
    else:cmd.append('--offline')
    if welcome:cmd.append('--welcome')
    if a.notifications:cmd.append('--notifications')
    return sp.Popen(cmd,env=env,stdin=sp.PIPE,stdout=sp.PIPE,text=True)
def run(action='state',**kw):
    proc.stdin.write(json.dumps(dict(action=action,**kw))+'\n')
    proc.stdin.flush()
    if action=='quit':return
    line=proc.stdout.readline()
    assert line,proc.poll()
    return json.loads(line)
def close():
    if proc.poll() is None:
        run("quit")
        assert proc.wait(timeout=5)==0
def wait(condition,limit=5):
    until=time.monotonic()+limit
    while time.monotonic()<until:
        if condition():return
        time.sleep(.06)
    raise AssertionError(run())
def find(name):
    items=run('items')
    for row in reversed(items):
        if name in row[:2]:return row
    raise AssertionError((name,run(),[r[:2] for r in items if r[0]][-30:]))
def tap(name,d=.26,right=False):
    x,y=find(name)[2:4] if isinstance(name,str) else name
    for op in ['move','press','release']:
        run(op,x=x,y=y,right=right)
        time.sleep(.03)
    time.sleep(d)
def capture(name):
    print(name,flush=True)
    if a.output:
        f=(a.output/(name+'-'+a.theme+'.png')).resolve()
        time.sleep(.24);run('capture',file=str(f))
        assert f.exists() and f.stat().st_size>1000
def count():return find('wishCount')[1]
proc=start(True)
try:
    time.sleep(.8)
    assert run()['welcome']
    capture('welcome')
    tap('enterDesktop',.55)
    assert not run()['welcome']
    tap('dock-studio',.55)
    tap('studioAsWidget')
    tap('系统监控')
    tap('studioSubmit')
    st=run()
    assert 'cpu' in st['cards'] and 'gpu' in st['cards'] and st['deckCount']==1,st
    tap('喝水打卡')
    tap('studioSubmit')
    wait(lambda:any(k.startswith('generated:') for k in run()['cards']))
    time.sleep(1.25)
    name=next(k for k in run()['cards'] if k.startswith('generated:'))
    tap('studio-close',.46)
    tap('wishIncrement');tap('wishIncrement')
    assert count()=='2',count()
    capture('wish-card')
    tap('widget-'+name,.32,True)
    tap('widgetPop',.54)
    assert run()['active']==name and name not in run()['cards']
    assert count()=='2'
    tap('wishEdit',.5)
    tap('studioPrompt')
    run('text',text='再加一个 8 秒倒计时')
    tap('studioSubmit',1.7)
    wait(lambda:run()['active']==name)
    assert count()=='2'
    tap('wishTimerToggle',.2)
    assert run()['jobs']>0
    capture('wish-window')
    tap("pinWish",.48)
    assert name in run()['cards']
    tap('studio-close',.4)
    tap('status-bell')
    assert run()['panel']=='notifications'
    if a.notifications:
        assert run()['service']
        task=sp.Popen([str(root/'tools/activity'),'资源检查','--',sys.executable,'-c',
            'import time;time.sleep(.25);print("50%", flush=True);time.sleep(2)'],env=env)
        wait(lambda:run()['jobs']>=2,2)
        capture('activity')
        assert task.wait(5)==0
        wait(lambda:run()['notifications']>0)
    tap('quietMode')
    assert run()['quiet']
    tap('status-bell')
    wait(lambda:run()['unread']==1,11)
    assert not run()['alert']
    tap('status-bell')
    wait(lambda:run()['historyUnread']>0)
    capture('history')
    tap('noticeRead')
    assert run()['historyUnread']==0 and run()['unread']==0
    close()
    proc=start()
    time.sleep(.78)
    after=run()
    assert after['notifications']==1 and after['quiet'] and after['deckCount']==1,after
    assert count()=='2'
    tap('status-bell')
    tap('noticeClear')
    assert run()['notifications']==0
    print("PASS persisted history, job progress, stack, A2UI pin / expand / edit / repin, timer, count",flush=True)
finally:
    close()
    profile.cleanup()
