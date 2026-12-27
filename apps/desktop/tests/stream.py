#!/usr/bin/env python3
"""Exercise the network path with a named SSE protocol fixture, never a model.
Runs clients on loopback only. No external requests, tokens, or permanent data.
"""
import http.client
import socket
import tempfile
import json
import os
from pathlib import Path
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from contextlib import contextmanager

root = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(root / 'tests' / 'reference-gateway'))
import server

for key in ('TANDEM_MODEL_API_KEY','ARGENT_MODEL_API_KEY','TANDEM_MODEL_URL','TANDEM_MODEL_NAME'):
    os.environ.pop(key, None)
os.environ['no_proxy'] = os.environ['NO_PROXY'] = '127.0.0.1,localhost'

class Fixture(BaseHTTPRequestHandler):
    edits = 0
    def do_POST(self):
        assert self.path == '/chat/completions'
        assert 'Authorization' not in self.headers
        body=json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        assert body['model']=='fixture' and body['stream']
        request=json.loads(body['messages'][-1]['content'])
        sid=request['surfaceId']
        prompt=request['prompt']
        self.send_response(200)
        self.send_header('Content-Type','text/event-stream')
        self.end_headers()
        def send(name,**args):
            data=json.dumps({name:dict(surfaceId=sid,**args)}, ensure_ascii=False)+'\n'
            for i in range(0,len(data),19):
                event={'choices':[{'delta':{'content':data[i:i+19]}}]}
                self.wfile.write(b'data: '+json.dumps(event).encode()+b'\n\n')
            self.wfile.flush()
        def column(*items):
            return {'id':'root','component':{'Column':{'children':{'explicitList':items}}}}
        if prompt=='wrong-window':
            sid='wish-other'
            send('beginRendering',root='root')
            return
        if not request.get('components'):
            title={'id':'heading','component':{'Text':{'text':{'literalString':'饮水记录'},'usageHint':'h2'}}}
            send('surfaceUpdate',components=[column('heading'),title])
            if prompt=='cut-stream':
                return
            send('beginRendering',root='root')
            time.sleep(.15)
            count={'id':'counter','component':{'TandemCounter':{'label':{'literalString':'杯数'}}}}
            send('surfaceUpdate',components=[column('heading','counter'),count])
        else:
            Fixture.edits+=1
            timer={'id':'timer','component':{'TandemTimer':{'seconds':8}}}
            send('surfaceUpdate',components=[column('heading','counter','timer'),timer])
        self.wfile.write(b'data: [DONE]\n\n')

@contextmanager
def temporary_server(handler):
    with ThreadingHTTPServer(('127.0.0.1',0),handler) as httpd:
        listener=threading.Thread(target=httpd.serve_forever,daemon=True)
        listener.start()
        try:
            yield httpd
        finally:
            httpd.shutdown()
            listener.join(2)

@contextmanager
def gateway_service(upstream):
    if '--go' not in sys.argv:
        with temporary_server(server.Gateway) as gateway:
            gateway.model_name='fixture'
            gateway.model_url=f'http://127.0.0.1:{upstream.server_port}/chat/completions'
            yield lambda: http.client.HTTPConnection('127.0.0.1',gateway.server_port,timeout=5),dict(os.environ,TANDEM_WISH_URL=f'http://127.0.0.1:{gateway.server_port}/api/wishes')
        return
    from activation import Activation
    with tempfile.TemporaryDirectory() as folder:
        env=dict(os.environ,TANDEM_MODEL_NAME='fixture',
                 TANDEM_MODEL_URL=f'http://127.0.0.1:{upstream.server_port}/chat/completions',HOME=folder,
                 XDG_CACHE_HOME=folder+'/cache',XDG_CONFIG_HOME=folder+'/config')
        service=Activation(root,env,'tandem-wish-gateway','wishes.sock',folder+'/run')
        class Connection(http.client.HTTPConnection):
            def __init__(self): super().__init__('localhost',timeout=6)
            def connect(self):
                self.sock=socket.socket(socket.AF_UNIX,socket.SOCK_STREAM)
                self.sock.settimeout(6)
                self.sock.connect(str(service.socket))
        if env.get('WAYLAND_DISPLAY','').startswith('wayland-'):
            env['WAYLAND_DISPLAY']=str(Path(env['XDG_RUNTIME_DIR'])/env['WAYLAND_DISPLAY'])
        env.update(XDG_RUNTIME_DIR=folder+'/run',TANDEM_WISH_URL='unix',TANDEM_INDEX_MODE='embedded')
        service.start()
        try: yield Connection,env
        finally:service.stop()

with temporary_server(Fixture) as upstream, gateway_service(upstream) as (connection,env):
    for prompt,status in [('wrong-window',502),('cut-stream',200)]:
        conn=connection()
        conn.request('POST','/api/wishes',json.dumps({'surfaceId':'wish-test','prompt':prompt}))
        response=conn.getresponse()
        assert response.status==status,response.status
        parts=[json.loads(line) for line in response.read().splitlines()]
        assert 'error' in parts[-1] and not any('done' in v for v in parts),parts
        conn.close()
    print('PASS rejects an incorrect surface and reports a truncated model stream',flush=True)
    subprocess.run([sys.executable,'-B',str(root/'tests'/'integration.py'),'light','--gateway'],env=env,timeout=75,check=True)
    assert Fixture.edits==1
    print('PASS loopback SSE fixture → gateway → streaming A2UI → native widget and edit. No model inference.')
