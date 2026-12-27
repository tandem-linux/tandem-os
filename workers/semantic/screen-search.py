#!/usr/bin/env python3
"""Real OCR, optional BGE, and the desktop's own private Unix index service."""
import argparse
import hashlib
import json
import os
import shutil
import socket
import sqlite3
import statistics
import sys
import tempfile
import time
from contextlib import closing
from pathlib import Path

HERE=Path(__file__).resolve().parent
ROOT=HERE.parents[1]
sys.path.insert(0,str(ROOT/'services/indexd'))
from service_test import running, Client

CASES=json.loads((HERE/'screen-cases.json').read_text())
NEGATIVE=['如何给盆栽换土','海豚的叫声','量子隧穿实验','运动鞋带系法','微波炉维修','幼儿园入学年龄']
NAMES=[f'{i:02}.png' for i in range(1,len(CASES)+1)]
MIXED=[('literal',CASES[0][1],'图片文字 · 按图排序'),
       ('paraphrase',CASES[0][2],'图片文字语义 · 按图排序')]

def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f,'sha256').hexdigest()

def apply(client,folder,ocr):
    client.send(dict(op='apply',id=5,path=str(folder),ocr=ocr))
    client.wait('applied',id=5,ok=True)
    if folder:
        client.wait('refreshed')
        assert not client.state['busy'] and client.state['ocr']==ocr

def rows(client,question,scope='',ref=''):
    request=dict(op='search',tag='t',query=question,image=str(ref),scope=str(scope))
    if ref and client.state.get('referenceSearch'):
        st=Path(ref).stat()
        request['imageVersion']=f'{st.st_dev}:{st.st_ino}:{st.st_size}:{st.st_mtime_ns}:{st.st_ctime_ns}'
    client.send(request)
    msg=client.wait('results',tag='t')
    assert not msg['error']
    return msg['entries']

def snapshot(db):
    with closing(sqlite3.connect('file:'+str(db)+'?mode=ro',uri=True)) as con:
        columns={r[1] for r in con.execute('pragma table_info(files)')}
        col='ocr_vec' if 'ocr_vec' in columns else 'NULL'
        return {Path(p).name:(text,vec,visual,signature,ver) for p,text,vec,visual,signature,ver in
                con.execute(f"select path,body,{col},vec,signature,version from files where kind='photo'")}

def measure(client):
    timings=[]
    data={}
    for k,col in [('literal',1),('paraphrase',2)]:
        cases=[]
        for filename,case in zip(NAMES,CASES):
            q=case[col]
            before=time.perf_counter()
            hits=rows(client,q)
            timings.append(round((time.perf_counter()-before)*1000,3))
            rank=next((n for n,e in enumerate(hits,1) if e['name']==filename),None)
            cases.append(dict(name=filename,question=q,rank=rank,count=len(hits),
                              first=hits[0]['name'] if hits else None,
                              reason=hits[rank-1]['reason'] if rank else None))
        data[k]=dict(top1=sum(e['rank']==1 for e in cases),top3=sum(0<(e['rank'] or 0)<=3 for e in cases),
                     misses=[e['name'] for e in cases if e['rank']!=1],details=cases)
    # A correct filename on a literal query can be a semantic rescue.
    literal=data['literal']
    misses=[e['name'] for e in literal['details'] if e['rank']!=1 or e['reason']!='图片文字']
    literal.update(exact_top1=len(literal['details'])-len(misses),exact_misses=misses,
                   semantic_fallback_top1=sum(e['rank']==1 and e['reason']=='图片文字语义' for e in literal['details']))
    data['negative']={q:len(rows(client,q)) for q in NEGATIVE}
    data['warm_median_ms']=round(statistics.median(timings),4)
    return data

def mixed_search(client,folder,validate):
    # Use a *different* reference so an image-only result cannot pass.
    ref=folder/NAMES[1]
    data={'reference':ref.name}
    for label,q,reason in [('image_only','','颜色与构图相近'),*MIXED]:
        hits=rows(client,q,ref=ref)
        expected=NAMES[0] if q else ref.name
        data[label]=dict(question=q,count=len(hits),first=hits[0]['name'] if hits else None,
                         reason=hits[0]['reason'] if hits else None,
                         rank=next((n for n,e in enumerate(hits,1) if e['name']==expected),None))
        if validate:
            assert hits and hits[0]['name']==expected and hits[0]['reason']==reason,data[label]
            assert all(e['kind']=='photo' for e in hits)
            if q:
                assert hits[0]['snippet'] and all(e['reason'].endswith(' · 按图排序') for e in hits),hits
                assert not rows(client,q,folder/'not-selected',ref)
            else:
                assert {e['name'] for e in hits}==set(NAMES)
    data['negative']={q:len(rows(client,q,ref=ref)) for q in NEGATIVE}
    if validate:
        assert not any(data['negative'].values()),data['negative']
    return data

def check_disabled(client,db,folder=None):
    snap=snapshot(db)
    assert set(snap)==set(NAMES) and all(not r[0] and not r[1] for r in snap.values())
    assert not rows(client,CASES[0][2]) and not rows(client,CASES[0][1])
    if folder:
        ref=folder/NAMES[1]
        for _,q,_ in MIXED:
            assert not rows(client,q,ref=ref)
        assert rows(client,'',ref=ref)[0]['name']==ref.name
    with closing(sqlite3.connect('file:'+str(db)+'?mode=ro',uri=True)) as con:
        assert not con.execute('select count(1) from contents').fetchone()[0]

def evaluate(args,folder,root):
    home,cfg,cache,run=[root/d for d in ('home','prefs','cache','run')]
    for d in (home,cfg,cache,run):
        d.mkdir(mode=0o700)
    env=dict(HOME=str(home),XDG_CONFIG_HOME=str(cfg),XDG_CACHE_HOME=str(cache),XDG_RUNTIME_DIR=str(run),
             PATH='/usr/bin:/bin',LANG='C.UTF-8',TANDEM_SEMANTIC_WORKER=str(args.worker),
             TANDEM_SEMANTIC_DIR=str(args.models))
    if os.getenv('TESSDATA_PREFIX'):
        env['TESSDATA_PREFIX']=os.environ['TESSDATA_PREFIX']
    if os.getenv('TANDEM_QT_RUNTIME'):
        qt=Path(os.environ['TANDEM_QT_RUNTIME'])
        env.update(LD_LIBRARY_PATH=str(qt/'lib'),QT_PLUGIN_PATH=str(qt/'plugins'))
    hello=dict(op='hello',version=2,store=str(cache),config=str(cfg))
    db=cache/'tandem/file-index/local-v1.sqlite'
    addr=run/'index.sock'
    report={}
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(addr))
        addr.chmod(0o600)
        listener.listen()
        if args.before:
            prior_hello=dict(hello,version=args.before_protocol)
            report['before_protocol']=args.before_protocol
            with running(args.before,listener,env), Client(addr,prior_hello) as client:
                client.socket.settimeout(120)
                started=time.monotonic()
                apply(client,folder,True)
                report['before_ms']=round(1000*(time.monotonic()-started),2)
                report['before']=measure(client)
                report['before']['mixed']=mixed_search(client,folder,False)
                before=snapshot(db)
                assert len(before)==len(NAMES)
                print('PASS prior release indexed the same pictures',file=sys.stderr,flush=True)
        with running(args.indexd,listener,env), Client(addr,hello) as client:
            client.socket.settimeout(120)
            started=time.monotonic()
            if args.before:
                assert client.state['root']==str(folder) and client.state['ocr']
                if client.state['busy']:client.wait('refreshed')
                if not client.state.get('grantId'):
                    # A path-only profile must first be confirmed by its owner.
                    assert client.state['count']==0
                    apply(client,folder,True)
                    assert client.state['grantId']
                    report['confirmed_legacy_scope']=True
            else:
                apply(client,folder,True)
            report['after_ms']=round(1000*(time.monotonic()-started),2)
            after=snapshot(db)
            assert set(after)==set(NAMES)
            assert all(r[1] and r[1][:4]==b'TTX2' and not r[2] and len(r[3])==256 for r in after.values())
            assert all(len(r[1])==528 for r in after.values()),'expected the pinned BGE 512D checkpoint'
            report['ocr_bytes']=sum(len(r[1]) for r in after.values())
            report['after']=measure(client)
            report['after']['mixed']=mixed_search(client,folder,True)
            if args.before:
                old=report['before']['literal']
                new=report['after']['literal']
                report['literal_comparison']=dict(
                    top1_delta=new['top1']-old['top1'],
                    exact_top1_delta=new['exact_top1']-old['exact_top1'],
                    exact_recovered=sorted(set(old['exact_misses'])-set(new['exact_misses'])),
                    exact_regressed=sorted(set(new['exact_misses'])-set(old['exact_misses'])))
            print('PASS OCR cache and TTX2 vectors',file=sys.stderr,flush=True)
            hits=rows(client,CASES[0][2]+'的截图')
            assert hits and hits[0]['name']==NAMES[0] and hits[0]['reason']=='图片文字语义',hits
            assert hits[0]['snippet'] and hits[0]['snippet'] in after[NAMES[0]][0]
            assert all(h['kind']=='photo' for h in hits)
            assert not rows(client,CASES[0][2]+'的文档')
            assert not rows(client,CASES[0][2],folder/'not-selected')
            assert rows(client,'',ref=folder/NAMES[0])[0]['name']==NAMES[0]
            client.send(dict(op='pause',value=True))
            client.wait('state',paused=True)
            assert not any(r['reason']=='图片文字语义' for r in rows(client,CASES[0][2]))
            assert any(r['name']==NAMES[0] and r['reason']=='图片文字' for r in rows(client,CASES[0][1]))
            ref=folder/NAMES[1]
            paused=rows(client,CASES[0][1],ref=ref)
            assert paused and paused[0]['name']==NAMES[0] and paused[0]['reason']==MIXED[0][2],paused
            assert not rows(client,CASES[0][2],ref=ref)
            client.send(dict(op='pause',value=False))
            client.wait('refreshed')
            assert snapshot(db)==after
            print('PASS mixed OCR + reference, negatives, snippet, scope, paused exact-only and image-only',file=sys.stderr,flush=True)
        with running(args.indexd,listener,env), Client(addr,hello) as client:
            client.socket.settimeout(120)
            if client.state['busy']:client.wait('refreshed')
            assert snapshot(db)==after
            assert rows(client,CASES[0][2])[0]['name']==NAMES[0]
            # Equal-strength candidates must survive the relative OCR
            # cutoff, including one below another search scope.
            nested=folder/'nested'
            nested.mkdir()
            shutil.copyfile(folder/NAMES[0],nested/'second.png')
            client.wait('refreshed')
            siblings=rows(client,CASES[0][2]+'的截图')
            assert {entry['name'] for entry in siblings[:2]}=={NAMES[0],'second.png'}
            assert [entry['name'] for entry in rows(client,CASES[0][2],nested)]==['second.png']
            for _,q,reason in MIXED:
                scoped=rows(client,q,nested,ref)
                assert [(e['name'],e['reason']) for e in scoped]==[('second.png',reason)],scoped
            (nested/'second.png').unlink()
            nested.rmdir()
            client.wait('refreshed')
            assert 'second.png' not in snapshot(db)
            assert not rows(client,CASES[0][2],nested,ref)
            print('PASS both matching screenshots retained, subtree filter and deletion',file=sys.stderr)
            apply(client,folder,False)
            check_disabled(client,db,folder)
            if args.round_trip:
                apply(client,folder,True)
                assert snapshot(db)==after
        if args.round_trip:
            # Keep the very same SQLite file and user settings. The prior
            # binary must be able to rebuild its own rows and revoke OCR.
            with running(args.before,listener,env), Client(addr,prior_hello) as client:
                client.socket.settimeout(120)
                if client.state['busy']:client.wait('refreshed')
                if not client.state['root']:
                    apply(client,folder,True)
                    report['confirmed_downgrade_scope']=True
                assert client.state['ocr'] and client.state['root']==str(folder)
                assert snapshot(db)==before
                assert measure(client)['literal']==report['before']['literal']
                apply(client,folder,False)
                check_disabled(client,db)
                print('PASS downgrade rebuilt prior OCR, then disabled OCR',file=sys.stderr)
        with running(args.indexd,listener,env), Client(addr,hello) as client:
            client.socket.settimeout(120)
            if client.state['busy']:client.wait('refreshed')
            assert not client.state['ocr'] and client.state['root']==str(folder)
            if args.round_trip and not client.state.get('grantId'):
                assert client.state['count']==0
                apply(client,folder,False)
                assert client.state['grantId']
                report['confirmed_reupgrade_scope']=True
            check_disabled(client,db,folder)
            if args.round_trip:
                report['rollback']={'restored_prior_rows':len(before),'disabled_after_reupgrade':True}
                print('PASS re-upgrade honored OCR opt-out, no hits, vectors or FTS rows',file=sys.stderr)
            # Check that the query's head noun controls the type filter.
            (folder/'文件夹图标').mkdir()
            shutil.copyfile(folder/NAMES[0],folder/'文件夹图标.png')
            client.wait('refreshed')
            assert [r['name'] for r in rows(client,'文件夹图标')]==['文件夹图标.png']
            assert all(r['kind']=='folder' for r in rows(client,'文件夹'))
            apply(client,'',False)
            assert not client.state['root'] and not client.state['grantId'] and not client.state['count']
            client.send(dict(op='search',tag='cleared',query=CASES[0][1],image=str(ref),scope=''))
            cleared=client.wait('results',tag='cleared')
            assert cleared['error'] and not cleared['entries'],cleared
        assert not db.exists()
        print('PASS cold restart, OCR off clears searchable text and vectors, icon type and purge',file=sys.stderr)
    return report

def main():
    p=argparse.ArgumentParser(description=__doc__)
    desktop=ROOT/'apps/desktop'
    p.add_argument('--before',type=Path)
    p.add_argument('--before-protocol',type=int,choices=(1,2),default=1,
                   help='index protocol for --before, including downgrade (default 1)')
    p.add_argument('--round-trip',action='store_true',help='downgrade, disable OCR, and upgrade again')
    p.add_argument('--indexd',type=Path,default=desktop/'tandem-indexd')
    p.add_argument('--models',type=Path,required=True)
    p.add_argument('--worker',type=Path,default=desktop/'tools/semantic-worker')
    p.add_argument('--screens',type=Path,required=True)
    args=p.parse_args()
    if not __debug__:p.error('requires assertions')
    if args.round_trip and not args.before:p.error('--round-trip requires --before')
    for key,value in vars(args).items():
        if isinstance(value,Path):setattr(args,key,value.resolve(strict=True))
    assert all(not (args.models/'image'/f).exists() for f in ('vision.onnx','text.onnx')),'use text-only BGE'
    with tempfile.TemporaryDirectory(prefix='tandem-ocr-',dir='/tmp') as tmp:
        root=Path(tmp)
        folder=root/'screens'
        folder.mkdir()
        for name in NAMES:
            src=args.screens/name
            assert src.is_file() and not src.is_symlink() and src.stat().st_size<2_000_000
            shutil.copyfile(src,folder/name)
        report=dict(synthetic=True,images=len(NAMES),negative_questions=len(NEGATIVE),
                    sha256={k:digest(getattr(args,k)) for k in ('before','indexd','worker') if getattr(args,k)},
                    model_sha256=digest(args.models/'text/model.onnx'),
                    corpus_sha256=hashlib.sha256(b''.join((folder/n).read_bytes() for n in NAMES)).hexdigest())
        report.update(evaluate(args,folder,root))
    print(json.dumps(report,ensure_ascii=False,indent=2))

if __name__=='__main__':main()
