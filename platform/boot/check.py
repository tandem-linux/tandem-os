#!/usr/bin/env python3
"""Offline staging check. Pass the path to upstream Plymouth 24.004.60 for interpreter tests."""
import argparse
import configparser
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import zlib

root = Path(__file__).resolve().parent
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('source', type=Path, nargs='?')
source = parser.parse_args().source


def check(test, error):
    if not test:
        raise RuntimeError(str(error))


def png(path, extent):
    data = path.read_bytes()
    check(data.startswith(b'\x89PNG\r\n\x1a\n'), path)
    check(struct.unpack('>II', data[16:24]) == extent, path)
    p = 8
    while p < len(data):
        n, = struct.unpack_from('>I', data, p)
        crc, = struct.unpack_from('>I', data, p+8+n)
        check(zlib.crc32(data[p+4:p+8+n]) == crc, path)
        p += 12+n
    check(data[-8:-4] == b'IEND' and p == len(data), path)


with tempfile.TemporaryDirectory(prefix='stage-', dir=root) as tmp:
    temp = Path(tmp)
    cmd = ['sh', str(root/'install.sh'), tmp]
    subprocess.run(cmd, check=True)
    check(subprocess.run(cmd, capture_output=True).returncode == 1, 'overwrite accepted')
    path = '/usr/share/plymouth/themes/tandem'
    staged = temp/path.lstrip('/')
    config = configparser.ConfigParser()
    config.read(staged/'tandem.plymouth')
    check(config['Plymouth Theme']['ModuleName'] == 'script', 'module')
    check(config['script']['ImageDir'] == path, 'image path')
    check(config['script']['ScriptFile'] == path+'/tandem.script', 'script path')
    script = staged/'tandem.script'
    data = script.read_text()
    for name, dims in [('stroke', (200,260)), ('lock', (160,160)), ('dot', (40,40)),
                       ('track', (12,12)), ('fill', (12,12))]:
        check('Image("'+name+'.png")' in data, name)
        png(staged/(name+'.png'), dims)
    for hook in ['SetKeyboardInputFunction', 'SetDisplayPromptFunction', 'SetValidateInputFunction']:
        check(hook not in data, 'unexpected raw input hook')
    print('PASS staged installation, overwrite refusal, metadata, PNG dimensions and CRCs')
    if source:
        lib = source.resolve()/'src/libply'
        vm = source.resolve()/'src/plugins/splash/script'
        sources = [vm/(n+'.c') for n in ['script','script-parse','script-scan','script-execute',
                                         'script-object','script-debug']]
        sources += [lib/('ply-'+n+'.c') for n in ['list','hashtable','bitarray']]
        # Only logging and the graphics/daemon APIs are simulated.
        (temp/'ply-logger.h').write_text('#include <stdio.h>\nextern int errors;\n'
            '#define ply_error(...) do { errors++; fprintf(stderr, __VA_ARGS__); } while(0)\n')
        runner = temp/'interpreter'
        tests = root/'tests'
        subprocess.run(['cc','-D_GNU_SOURCE','-I'+tmp,'-I'+str(vm),'-I'+str(lib),
                        tests/'interpreter.c', *sources, '-lm', '-o', runner],
                       check=True, env=dict(os.environ, TMPDIR=tmp))
        subprocess.run([runner, vm/'script-lib-math.script', tests/'stubs.script', script,
                        tests/'exercise.script'], check=True)
        print('PASS upstream interpreter with simulated display and event callbacks')
