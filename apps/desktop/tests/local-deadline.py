"""Check the Qt host's pre-MCP failure protocol without waiting on a real model."""
from pathlib import Path
import os
import subprocess
import sys
import tempfile

app = Path(os.environ.get("TANDEM_DESKTOP_DIR",Path(__file__).resolve().parents[1]))
host = (app / 'tools/tandem_host.py').read_bytes()
# Only the one-shot classify function is replaced. The real host must exit
# without opening a connection or forwarding any exception text to Qt.
with tempfile.TemporaryDirectory() as tmp:
    tools = Path(tmp)
    script = tools / 'tandem_host.py'
    script.write_bytes(host)
    for error, expected in [
        ("TimeoutError('PRIVATE')", b'{"stage": "stopped", "reason": "inference-timeout"}\n'),
        ("subprocess.TimeoutExpired('PRIVATE', 25)", b'{"stage": "stopped", "reason": "inference-timeout"}\n'),
        ("RuntimeError('PRIVATE')", b'{"stage": "stopped"}\n'),
        ("ModelBusy('PRIVATE')", b'{"stage": "stopped", "reason": "model-busy"}\n'),
    ]:
        (tools / 'local_plan.py').write_text(
            "import subprocess\nclass ModelBusy(Exception): pass\ndef classify(*_):\n    raise "+error+"\n")
        p = subprocess.run([sys.executable, '-IB', script, 'ask', '--runtime', tmp, '--node', '/fixture'],
                           cwd=tmp, env={'HOME':tmp,'XDG_RUNTIME_DIR':tmp,'LANG':'C.UTF-8'},
                           timeout=12, input=b'PRIVATE\n', capture_output=True)
        code = 75 if error.startswith("ModelBusy") else 1
        if p.returncode!=code or p.stdout!=expected or b'PRIVATE' in p.stderr or list(tools.glob('ta-*')):
            raise SystemExit('Unexpected host response to a failed model')
print('PASS pre-pairing failure protocol: timeout, busy and generic failure, no prompt or error leakage')
