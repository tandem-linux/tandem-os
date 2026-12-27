"""Run independent test processes. Only a lock probe overlaps a paused writer."""
import os
from pathlib import Path
import select
import shutil
import signal
import subprocess
import tempfile
import time


def test(work):
    exe = work / 'test'
    subprocess.run([os.environ.get('CXX', 'c++'), '-std=c++17', '-O2', '-s', '-pipe',
                    '-Wall', '-Wextra', '-Werror', '-pedantic', 'test.cpp', '-lcrypto',
                    '-o', exe], check=True, env=dict(os.environ, TMPDIR=str(work)))
    subprocess.run([exe, '--self-test'], check=True)
    root = work / 'fixture'
    authority = work / 'authority'
    journal = root / '.operation'
    starts = 0
    probes = 0

    def run(command, output='', *, fault=None, error=None):
        nonlocal starts, probes
        args = [exe, '--cold-test', command]
        if fault:
            args.append(fault)
        r = subprocess.run(args, capture_output=True, close_fds=True, text=True, timeout=10)
        starts += 1
        probes += error == 'session-busy'
        expected = {None: 0, 'intent': 71, 'rename': 72, 'commit': 73}[fault]
        assert (r.returncode, r.stdout, r.stderr) == (
            1 if error else expected, output + '\n' if output else '',
            'FAIL ' + error + '\n' if error else ''
        ), (args[2:], r.returncode, r.stdout, r.stderr, output, error)

    def fresh(*steps):
        if root.exists():
            root.rename(work / f'previous-{starts}')
            authority.rename(work / f'authority-{starts}')
        run('init', 'history')
        for step in steps:
            run(step, 'new applied')

    def held(command, point, mutate=None, *, error=None):
        """Stop at a fixed barrier, then kill externally or resume a negative test."""
        nonlocal starts
        with subprocess.Popen([exe, '--cold-test', command, 'hold-' + point],
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                              bufsize=0, close_fds=True) as child:
            starts += 1
            try:
                assert select.select([child.stdout], [], [], 10)[0], (command, point, 'timeout')
                assert child.stdout.readline() == b'ready\n', (command, point, 'no barrier')
                run('status', error='session-busy')
                if mutate:
                    mutate()
                if not error:
                    child.kill()
                out, err = child.communicate(b'c' if error else None, timeout=10)
                expected = (1, b'', f'FAIL {error}\n'.encode()) if error else (-signal.SIGKILL, b'', b'')
                assert (child.returncode, out, err) == expected, (command, point, child.returncode, out, err)
            finally:
                if child.poll() is None:
                    child.kill()
                    child.wait()

    def snapshot():
        return {p.name: (p.stat().st_ino, p.stat().st_ctime_ns, p.read_bytes())
                for p in root.iterdir()}

    def restored():
        assert (root / 'sample.txt').read_bytes() == b'Tandem sample document\n'
        assert (root / 'notes.txt').read_bytes() == b'Tandem sample notes\n'
        assert (root / 'occupied.txt').read_bytes() == b'Existing document\n'
        assert not any((root / name).exists() for name in
                       ['proof.txt', 'revised.txt', 'archived.txt'])

    def replace(name):
        obj = root / name
        held = root / 'held.txt'
        obj.rename(held)
        obj.write_bytes(held.read_bytes())
        assert obj.stat().st_ino != held.stat().st_ino

    run('status', error='unrecognized-workspace')
    fresh('first', 'second', 'third')
    before = snapshot()
    run('init', error='unrecognized-workspace')
    run('status', 'history applied applied applied')
    run('first', 'duplicate applied applied')
    run('mismatch', error='request-mismatch')
    run('back1', error='undo-unavailable')
    assert snapshot() == before
    for step in ['back3', 'back2', 'back1']:
        run(step, 'new undone')
        before = snapshot()
        run(step, 'duplicate undone undone')
        assert snapshot() == before
    restored()
    before = snapshot()
    run('status', 'history undone undone undone')
    run('first', 'duplicate applied undone')
    assert snapshot() == before
    run('again', 'new applied')
    run('status', 'history undone undone undone applied')
    print('PASS cold restart, request identity, duplicate apply/undo and late retry')

    for undo in [False, True]:
        for fault in ['intent', 'rename', 'commit']:
            fresh('first', 'second')
            if undo:
                run('third', 'new applied')
            action = 'back3' if undo else 'third'
            run(action, fault=fault)
            state = ('applied' if undo else 'aborted') if fault == 'intent' else (
                     'undone' if undo else 'applied')
            initial = 'aborted' if fault == 'intent' else state
            # The very first thing after a lost reply can be a retry.
            run(action, f'duplicate {initial} {state}')
            before = snapshot()
            for _ in range(2):
                run('status', 'history applied applied ' + state)
                run(action, f'duplicate {initial} {state}')
            assert snapshot() == before
            assert (root / 'proof.txt').exists() == (state == 'applied')
            assert (root / 'revised.txt').exists() == (state != 'applied')
            if state == 'applied':
                run('retry3' if undo else 'back3', 'new undone')
            run('back2', 'new undone')
            run('back1', 'new undone')
            restored()
    print('PASS six cold restart interruptions, retry before status, reverse to originals')

    for undo in (False, True):
        for point in ('stage', 'intent', 'rename', 'result'):
            fresh('first', 'second')
            if undo:
                run('third', 'new applied')
            action = 'back3' if undo else 'third'
            before = snapshot()
            held(action, point)
            moved = point in ('rename', 'result')
            at_draft = undo != moved
            expected = 'history applied applied'
            if undo or point != 'stage':
                state = 'applied' if at_draft else ('undone' if moved else 'aborted')
                expected += ' ' + state
            if point == 'stage':
                # No published request, no receipt and no change to the journal.
                assert snapshot()['.operation'] == before['.operation']
                assert list(root.glob('.next.*'))
            else:
                # Kill the recovery process too, before it can publish its result.
                prior = snapshot()['.operation']
                held('status', 'result')
                assert snapshot()['.operation'] == prior
            run('status', expected)
            recovered = snapshot()
            if point != 'stage':
                result = state if moved else 'aborted'
                run(action, f'duplicate {result} {state}')
            run('status', expected)
            assert snapshot() == recovered
            old, new = ('proof.txt', 'revised.txt') if undo else ('revised.txt', 'proof.txt')
            assert recovered[new if moved else old][0] == before[old][0]
            assert (old if moved else new) not in recovered
            if at_draft:
                run('retry3' if undo and point == 'intent' else 'back3', 'new undone')
            run('back2', 'new undone')
            run('back1', 'new undone')
            restored()
    print('PASS 8 external SIGKILLs during apply/undo and 6 more during recovery, no duplicate move')

    # A live writer sees EEXIST and can record that the reverse rename failed.
    # A killed writer leaves ambiguous evidence and must not guess or retry.
    for point in ('live', 'intent', 'rename'):
        fresh('first', 'second', 'third')
        incoming = root / ('proof.txt' if point == 'rename' else 'revised.txt')
        def late_conflict():
            with incoming.open('xb') as f:
                f.write(b'preserve this independent edit')

        held('back3', 'intent' if point == 'live' else point, late_conflict,
             error='conflict' if point == 'live' else None)
        before = snapshot()
        if point == 'live':
            run('back3', 'duplicate aborted applied')
            run('retry3', error='conflict')
            assert snapshot() == before
            incoming.rename(root / 'held.txt')
            run('retry3', 'new undone')
            run('back2', 'new undone')
            run('back1', 'new undone')
            assert (root / 'held.txt').read_bytes() == b'preserve this independent edit'
            restored()
        else:
            # The first step affects the same object. A late occupant at
            # proof.txt also invalidates that object's last committed stamp.
            first = 'changed' if point == 'rename' else 'applied'
            run('status', f'history {first} applied review')
            run('back3', 'duplicate review review')
            run('back2', error='undo-unavailable')
            after = snapshot()
            del before['.operation'], after['.operation']
            assert after == before
    print('PASS live EEXIST requires fresh approval, two ambiguous SIGKILL conflicts require review')

    for boundary, reason in [('lock', 'invalid-lock'), ('mode', 'unsafe-workspace'),
                             ('authority', 'unrecognized-workspace'), ('fixture', 'unrecognized-workspace')]:
        fresh('first', 'second', 'third')
        saved = work / ('saved-' + boundary)
        snapshot_at_intent = {}

        def invalidate():
            snapshot_at_intent.update(snapshot())
            if boundary == 'lock':
                (root / '.lock').rename(saved)
                (root / '.lock').touch(mode=0o600)
            elif boundary == 'mode':
                root.chmod(0o750)
            elif boundary == 'authority':
                authority.rename(saved)
            else:
                root.rename(saved)
                root.mkdir(mode=0o700)

        held('back3', 'intent', invalidate, error=reason)
        if boundary == 'lock':
            (root / '.lock').unlink()
            saved.rename(root / '.lock')
            del snapshot_at_intent['.lock']
        elif boundary == 'mode':
            root.chmod(0o700)
        elif boundary == 'authority':
            saved.rename(authority)
        else:
            root.rmdir()
            saved.rename(root)
        assert snapshot_at_intent.items() <= snapshot().items()
        run('back3', 'duplicate aborted applied')
        run('retry3', 'new undone')
    print('PASS lock replacement, directory permissions, missing authority and detached fixture stop undo')

    for point in ('stage', 'result'):
        fresh('first', 'second', 'third')
        damaged = {}

        def tamper_stage():
            stage, = root.glob('.next.*')
            data = stage.read_bytes()
            stage.write_bytes(data[:-1] + b'!')
            damaged.update(snapshot())

        held('back3', point, tamper_stage, error='journal-invalid')
        assert snapshot() == damaged
        if point == 'stage':
            run('status', 'history applied applied applied')
            run('back3', 'new undone')
        else:
            run('back3', 'duplicate undone undone')
        run('status', 'history applied applied undone')
    print('PASS staged intent/result corruption never replaces a published journal')

    if os.environ.get('TANDEM_TEST_GRANT_TIMEOUT') == '1':
        fresh('first', 'second', 'third')
        held('back3', 'intent', lambda: time.sleep(31), error='grant-expired')
        run('back3', 'duplicate aborted applied')
        run('retry3', 'new undone')
        print('PASS real 30-second expiry after durable intent, no late undo')

    fresh('first')
    replace('revised.txt')
    before = snapshot()
    run('status', 'history changed')
    run('first', 'duplicate applied changed')
    run('back1', error='undo-unavailable')
    assert snapshot() == before
    fresh('first')
    # A moved sample must survive even under a former staging basename.
    (root / 'revised.txt').rename(root / '.next')
    before = snapshot()
    run('status', 'history changed')
    assert snapshot() == before, 'status discarded a manually moved document'
    run('second', 'new applied')
    assert snapshot()['.next'] == before['.next']
    for undo in [False, True]:
        fresh()
        if undo:
            run('first', 'new applied')
        action = 'back1' if undo else 'first'
        run(action, fault='rename')
        replace('sample.txt' if undo else 'revised.txt')
        before = snapshot()
        run(action, 'duplicate review review')
        run('status', 'history review')
        run('second', error='review-required')
        after = snapshot()
        del before['.operation'], after['.operation']
        assert after == before
    fresh('first', 'second')
    run('back2', 'new undone')
    conflict = root / 'sample.txt'
    conflict.write_bytes(b'keep me')
    before = snapshot()
    run('back1', error='conflict')
    run('status', 'history applied undone')
    assert snapshot() == before
    conflict.rename(root / 'held.txt')
    run('back1', 'new undone')
    restored()
    print('PASS cold restart, same-name replacements, pending review and stop/resume')

    fresh('first')
    real = work / 'real'
    root.rename(real)
    shutil.copytree(real, root)
    before = snapshot()
    run('back1', error='unrecognized-workspace')
    assert snapshot() == before
    root.rename(work / 'clone')
    root.symlink_to(real)
    run('status', error='unrecognized-workspace')
    root.unlink()
    real.rename(root)
    authority.rename(work / 'saved-key')
    run('status', error='unrecognized-workspace')
    authority.symlink_to(work / 'saved-key')
    run('status', error='unrecognized-workspace')
    authority.unlink()
    (work / 'saved-key').rename(authority)
    run('status', 'history applied')
    print('PASS copied directory, symlink, missing and substituted authority rejected')

    foreign = journal.read_bytes()
    fresh('first')
    raw = journal.read_bytes()
    (root / '.next').write_bytes(b'not published')
    # Still syntactically valid. Changing the request ID must not bypass dedup.
    altered = raw[:32] + raw[32:].replace(b'0'*31 + b'1 ', b'0'*31 + b'9 ')
    assert altered != raw
    for damage in (altered, raw[:-1], foreign):
        journal.write_bytes(damage)
        before = snapshot()
        run('status', error='journal-invalid')
        run('back1', error='journal-invalid')
        assert snapshot() == before
    journal.rename(root / 'lost')
    before = snapshot()
    run('status', error='journal-invalid')
    assert snapshot() == before
    journal.write_bytes(raw)
    run('status', 'history applied')
    assert (root / '.next').read_bytes() == b'not published'
    print('PASS edited request, truncation, foreign and missing history rejected')
    print(f'PASS {starts} independent process invocations including {probes} concurrent lock probes')


if __name__ == '__main__':
    os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix='tandem-file-build.', dir='/tmp') as directory:
        test(Path(directory))
