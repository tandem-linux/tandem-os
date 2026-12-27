"""Exercise the real systemd socket activator without installing units or changing the login."""
import os
from pathlib import Path
import subprocess
import time

class Activation:
    def __init__(self, base, env, program, endpoint, runtime, *, ocr_search=False):
        self.env = dict(env)
        self.ocr_search = ocr_search
        self.app = Path(base).resolve()/program
        self.socket = Path(runtime)/'tandem'/endpoint
        self.socket.parent.mkdir(parents=True, mode=0o700, exist_ok=True)
        self.env['XDG_RUNTIME_DIR'] = str(runtime)
        os.chmod(runtime,0o700)
        self.proc = None

    def start(self):
        assert not self.socket.exists()
        args = ['systemd-socket-activate','-l',str(self.socket)]
        for name in ('HOME','PATH','LANG','XDG_CONFIG_HOME','XDG_CACHE_HOME','XDG_DATA_HOME',
                     'XDG_RUNTIME_DIR','TANDEM_QT_RUNTIME','TANDEM_MODEL_NAME','TANDEM_MODEL_URL',
                     'NO_PROXY','no_proxy','LD_LIBRARY_PATH'):
            if name in self.env:args.append('-E'+name)
        if self.ocr_search:
            for name in ('TANDEM_SEMANTIC_DIR','TANDEM_SEMANTIC_WORKER','TESSDATA_PREFIX'):
                if name in self.env:args.append('-E'+name)
        self.proc = subprocess.Popen([*args,str(self.app)],env=self.env,stdin=subprocess.DEVNULL,
                                     umask=0o177)
        for _ in range(300):
            if self.socket.is_socket():
                self.socket.chmod(0o600)
                return
            if self.proc.poll() is not None:break
            time.sleep(.01)
        self.stop()
        raise RuntimeError("systemd-socket-activate failed")

    def stop(self):
        if self.proc is not None:
            self.proc.terminate()
            try:self.proc.wait(timeout=8)
            except subprocess.TimeoutExpired:
                self.proc.kill(); self.proc.wait()
                raise
            finally:
                self.proc=None
                self.socket.unlink(missing_ok=True)
