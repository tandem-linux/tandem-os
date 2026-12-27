#!/usr/bin/env python3
"""Serve the native tandem A2UI gateway."""
import argparse
import json
import os
import re
import shutil
import subprocess
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit

import model_stream

ROOT = Path(__file__).resolve().parents[4] / "services" / "wish-gateway"
NODE = shutil.which('node')
LOCAL = """import {planWish} from './wish-engine.mjs';
let data = ''; for await (const chunk of process.stdin) data += chunk;
try { console.log(JSON.stringify({messages:planWish(JSON.parse(data))})); }
catch(e) { console.log(JSON.stringify({error:e.message})); }
"""
model_stream.INSTRUCTIONS = model_stream.INSTRUCTIONS.replace(
    "Use ONLY these six components:", "Use the following standard components:")
model_stream.INSTRUCTIONS += """
This controlled host additionally implements TandemTimer({minutes:25}) or TandemTimer({seconds:6}) for short countdowns, TandemCounter({label:{literalString:"次数"}}),
and TandemAddTask({}). Use heading id 'heading' for a window title, and use root id 'root'.
For edits only emit updates to this surface. Button actions supported by this host are save_record and clear_fields.
"""

def encoded(value):
    return json.dumps(value, ensure_ascii=False, separators=(',', ':')).encode('utf-8')


class Gateway(BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'

    def chunk(self, message):
        self.wfile.write(f'{len(message):x}\r\n'.encode() + message + b'\r\n')
        self.wfile.flush()

    def do_GET(self):
        if urlsplit(self.path).path!='/api/engine':
            return self.json_error(404,'接口不存在。')
        value=encoded({'engine':'model' if self.server.model_url else 'local','stream':True})
        self.send_response(200)
        self.send_header('Content-Type','application/json; charset=utf-8')
        self.send_header('Content-Length',str(len(value)))
        self.end_headers()
        self.wfile.write(value)

    def json_error(self, status, message):
        value = encoded({'error': message})
        self.send_response(status)
        self.send_header('Content-Type', 'application/json; charset=utf-8')
        self.send_header('Content-Length', str(len(value)))
        self.end_headers()
        self.wfile.write(value)

    def do_POST(self):
        if urlsplit(self.path).path != '/api/wishes':
            return self.json_error(404, '接口不存在。')
        try:
            size = int(self.headers.get('Content-Length', 0))
            if not 0 < size <= 262144:
                raise ValueError
            req = json.loads(self.rfile.read(size))
            if not isinstance(req, dict) or not isinstance(req.get('prompt'), str) or not 1 <= len(req['prompt'].strip()) <= 800:
                raise ValueError
            if not re.fullmatch(r'wish-[\w-]{1,70}', req.get('surfaceId', '')):
                raise ValueError
            if not isinstance(req.get('components', []), list) or len(req.get('components', [])) > 160:
                raise ValueError
        except (ValueError, TypeError):
            return self.json_error(400, '请求格式无效。')
        override = self.server.model_url
        if not override:
            if not NODE:
                return self.json_error(503, '本地服务未安装 Node.js。')
            try:
                result = subprocess.run([NODE, '--input-type=module', '-e', LOCAL], cwd=ROOT,
                                        input=encoded(req), capture_output=True, timeout=6, check=True)
                planned = json.loads(result.stdout)
                if 'error' in planned:
                    return self.json_error(422, planned['error'])
                messages = (encoded(m) + b'\n' for m in planned['messages'])
            except (OSError, ValueError, subprocess.SubprocessError):
                return self.json_error(500, '本地生成引擎未能启动。')
        else:
            messages = model_stream.generate(override, self.server.model_name, req)
        try:
            first = next(messages)
        except (ValueError, OSError, TypeError, KeyError, StopIteration):
            return self.json_error(502, '模型服务未返回有效的界面。')
        self.send_response(200)
        self.send_header('Content-Type', 'application/x-ndjson; charset=utf-8')
        self.send_header('Transfer-Encoding', 'chunked')
        self.send_header('Cache-Control', 'no-store')
        self.send_header('X-Accel-Buffering', 'no')
        self.end_headers()
        try:
            self.chunk(first)
            for message in messages:
                if not override:
                    time.sleep(.15)
                self.chunk(message)
            self.chunk(encoded({'done': True}) + b'\n')
            self.chunk(b'')
        except (ConnectionResetError, BrokenPipeError):
            pass
        except (ValueError, TypeError, KeyError, OSError):
            try:
                self.chunk(encoded({'error': '生成流中断，请再试一次。'}) + b'\n')
                self.chunk(b'')
            except OSError:
                pass
        finally:
            messages.close()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--port', type=int, default=3000)
    parser.add_argument('--host', default='127.0.0.1')
    args = parser.parse_args()
    model_url = os.environ.get('TANDEM_MODEL_URL', '')
    model_name = os.environ.get('TANDEM_MODEL_NAME', '')
    if bool(model_url) != bool(model_name) or (model_url and urlsplit(model_url).scheme not in {'http','https'}):
        parser.error('Set TANDEM_MODEL_URL (HTTP(S) chat/completions endpoint) and TANDEM_MODEL_NAME together.')
    with ThreadingHTTPServer((args.host, args.port), Gateway) as server:
        server.model_url, server.model_name = model_url, model_name
        print(f'tandem gateway listening at {args.host}:{args.port}', flush=True)
        server.serve_forever()
