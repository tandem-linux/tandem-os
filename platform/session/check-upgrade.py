#!/usr/bin/python3 -I
"""Offline package lifecycle for pinned releases, including Qt 6 edition changes."""
import email.parser
import hashlib
import io
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile

RELEASES = Path('/workspace/交付/tandem')
PINNED = {
    '20': '6f5c35c4c9ec910ebcc8a600872c279dc4c65b20cd1d1b7011a21056ef7a8db0',
    '19': 'b290bfe701af877ee11a93a67186b9f1e4551bc1f8ddcbdc063d2940821cea10',
    '18': '17281f79a242f618daf73ed110f498ae8ffdfd66f03f777b29ef2f98f807a797',
    '17': 'ea7a89d841070ef62a73245335702897f78008501f65953ee21c522ed3c7b3cd',
    '16': 'b83d843c549a4a75c363adc320cde25a444e6631a0e47aad181c81e9ed400ec6',
    '15': 'd31e822b593c814d566da109b9751c9af37426b73f070491f4fdfc678519f3d2',
    '14': '8fe3a5a115ee0087b5e80d4f63e7d176dea95d1ed25d9027d9454f0f5115f31d',
    '13': '60f137e1d4e09333ab5c8f23e54f9d65f5b6d8801c95205225e17d884bf1254d',
    '12': 'c0a7e3d68f567464cd6a6abdf1357931f356e4a2c2994668a15d7307feb4ff69',
    '2': '11031fdd9762a02751ba9ce88aded0e29bb5851bcedc031917a81a62fae8f5be',
    '3': '65ca2191e40a36a889a92f1d017de855245377e9aa9385285596f1736631c256',
    '4': '3f7b986f6074de9c3e60d93b7945d2c4be78baa1b76554d154f4d613cd1a9de3',
    '5': 'dd508ba7af8a2bb2783aefb582348fb4019af7a4702cc1d78bd0a0292b6c49e3',
    '6': 'bf757ed4d7057cb334c15a9dbd91b92f74e2ceecd316a86921795558c89ef0e2',
    '7': '31cb78511b2d7785d428dffe59ed7b3a0536b77ba33eeeab6f5457a746b43ee2',
    '8': '040216d634973607633f13d09222d3cbdc86333dcfeb158a8c2a74c54470c402',
    '9': '28a2473c1841a7e5807c35dd8f6603cf5d9bc2568f238b95ce086eec01b5e816',
    '11': '6572f3e364f5b63b8f73d657e18620865abc3785a5f6578185db6df5454b91aa',
    '10': 'b1ff19d786113c28597689f7d6ee8076dcf02e2290eaf07c2763f72a24332395',
}
QT6 = ('22', '22-agent')
WITH_STUDIO = {str(n) for n in range(4, 22)} | {QT6[1]}
MAX_PACKAGE = 96 * 1024**2
NEW_TOOLS = {'opt/tandem/tools/studio.mjs', 'opt/tandem/tools/local_wish.py'}
REPLACEMENTS = {
    'opt/tandem/tandem-os': 0o755,
    'opt/tandem/tandem-indexd': 0o755,
    'opt/tandem/tools/tandem-agent': 0o755,
    'opt/tandem/tools/semantic-worker': 0o755,
    'opt/tandem/qml/WishPane.qml': 0o644,
}
CHANGES = {
    '21': {'opt/tandem/tandem-os': 0o755,
           'opt/tandem/tandem-indexd': 0o755,
           'opt/tandem/qml/DiskView.qml': 0o644,
           'opt/tandem/qml/FileManager.qml': 0o644,
           'opt/tandem/qml/ControlPanel.qml': 0o644,
           'opt/tandem/SEMANTIC.md': 0o644,
           'opt/tandem/ROADMAP.md': 0o644},
    '20': {'opt/tandem/tandem-os': 0o755,
           'opt/tandem/qml/DesktopMenu.qml': 0o644,
           'opt/tandem/AGENT.md': 0o644,
           'opt/tandem/ROADMAP.md': 0o644},
    '19': {'opt/tandem/tandem-os': 0o755,
           'opt/tandem/qml/DesktopMenu.qml': 0o644,
           'opt/tandem/qml/Main.qml': 0o644,
           'opt/tandem/qml/WishStore.qml': 0o644,
           'opt/tandem/AGENT.md': 0o644,
           'opt/tandem/ROADMAP.md': 0o644},
    '18': {'opt/tandem/tandem-os': 0o755,
           'opt/tandem/tools/local_plan.py': 0o644,
           'opt/tandem/qml/SessionAlbum.qml': 0o644,
           'opt/tandem/AGENT.md': 0o644,
           'opt/tandem/ROADMAP.md': 0o644},
    '17': {'opt/tandem/tandem-os': 0o755,
           'opt/tandem/tools/local_plan.py': 0o644,
           'opt/tandem/tools/intent.mjs': 0o644,
           'opt/tandem/AGENT.md': 0o644,
           'opt/tandem/ROADMAP.md': 0o644},
    '16': {'opt/tandem/tandem-os': 0o755,
           'opt/tandem/tandem-windows': 0o755,
           'opt/tandem/tools/tandem-agent': 0o755,
           'opt/tandem/tools/tandem_host.py': 0o644,
           'opt/tandem/qml/Main.qml': 0o644,
           'opt/tandem/qml/LayoutRestore.qml': 0o644,
           'opt/tandem/qml/WindowReview.qml': 0o644,
           'opt/tandem/qml/DesktopMenu.qml': 0o644,
           'opt/tandem/AGENT.md': 0o644,
           'opt/tandem/ROADMAP.md': 0o644},
    '5': REPLACEMENTS,
    '6': {'opt/tandem/tandem-os': 0o755,
          'opt/tandem/tools/tandem_host.py': 0o644,
          'opt/tandem/AGENT.md': 0o644},
    '7': {'opt/tandem/tandem-os': 0o755,
          'opt/tandem/qml/Dock.qml': 0o644,
          'opt/tandem/qml/WidgetData.js': 0o644,
          'opt/tandem/qml/WeatherStore.qml': 0o644},
    '8': {'opt/tandem/tandem-os': 0o755,
          'opt/tandem/tools/tandem-agent': 0o755,
          'opt/tandem/qml/Dock.qml': 0o644,
          'opt/tandem/qml/NativeFrame.qml': 0o644,
          'opt/tandem/qml/CardPanel.qml': 0o644,
          'opt/tandem/qml/Main.qml': 0o644,
          'opt/tandem/qml/DesktopMenu.qml': 0o644,
          'opt/tandem/qml/MenuBar.qml': 0o644},
    '9': {'opt/tandem/tandem-os': 0o755,
          'opt/tandem/tools/tandem-agent': 0o755,
          'opt/tandem/qml/DesktopMenu.qml': 0o644,
          'opt/tandem/ROADMAP.md': 0o644},
    '10': {'opt/tandem/tandem-os': 0o755,
           'opt/tandem/qml/Main.qml': 0o644,
           'opt/tandem/qml/WindowReview.qml': 0o644,
           'opt/tandem/AGENT.md': 0o644,
           'opt/tandem/ROADMAP.md': 0o644},
    '15': {'opt/tandem/tandem-os': 0o755,
           'opt/tandem/tools/local-assistant': 0o755,
           'opt/tandem/tools/tandem_host.py': 0o644,
           'opt/tandem/tools/local_plan.py': 0o644,
           'opt/tandem/tools/local_wish.py': 0o644,
           'opt/tandem/AGENT.md': 0o644,
           'opt/tandem/ROADMAP.md': 0o644},
    '14': {'opt/tandem/tandem-os': 0o755,
           'opt/tandem/qml/LocalAgent.qml': 0o644,
           'opt/tandem/tools/local_plan.py': 0o644,
           'opt/tandem/tools/intent.mjs': 0o644,
           'opt/tandem/AGENT.md': 0o644,
           'opt/tandem/ROADMAP.md': 0o644},
    '13': {'opt/tandem/tandem-os': 0o755,
           'opt/tandem/AGENT.md': 0o644,
           'opt/tandem/ROADMAP.md': 0o644},
    '12': {'opt/tandem/tandem-os': 0o755,
           'opt/tandem/tandem-windows': 0o755,
           'opt/tandem/tools/tandem-agent': 0o755,
           'opt/tandem/tools/tandem_host.py': 0o644,
           'opt/tandem/tools/local_plan.py': 0o644,
           'opt/tandem/qml/DiskView.qml': 0o644,
           'opt/tandem/qml/FileManager.qml': 0o644,
           'opt/tandem/qml/Main.qml': 0o644,
           'opt/tandem/qml/LayoutRestore.qml': 0o644,
           'opt/tandem/AGENT.md': 0o644,
           'opt/tandem/ROADMAP.md': 0o644},
    '11': {'opt/tandem/tandem-os': 0o755,
           'opt/tandem/tandem-indexd': 0o755,
           'opt/tandem/qml/FileManager.qml': 0o644,
           'opt/tandem/qml/DiskView.qml': 0o644,
           'opt/tandem/qml/FileSheets.qml': 0o644,
           'opt/tandem/SEMANTIC.md': 0o644,
           'opt/tandem/ROADMAP.md': 0o644},
}
NAMESPACES = ('user', 'mnt', 'net', 'pid')
WORK = Path('/work')
ROOT = WORK / 'root'
DB = ROOT / 'var/lib/dpkg'
FAMILIES = ('opt/tandem/', 'usr/lib/systemd/user/', 'usr/share/sddm/themes/tandem/',
            'usr/share/wayland-sessions/')


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def releases(options):
    # Qt 6 builds have fixed package names and caller-supplied independent digests.
    if options[:1] == ['--qt6']:
        if len(options) != 5 or not all(re.fullmatch('[0-9a-fA-F]{64}', s) for s in options[2:4]):
            raise SystemExit('usage: check-upgrade.py --qt6 PACKAGES BASE_SHA256 AGENT_SHA256 DEBIAN_ROOT')
        return dict(zip(QT6, (s.lower() for s in options[2:4])))
    if not options:
        return {n: PINNED[n] for n in ('2', '3')}
    pairs = {'--preview4-sha256': ('3', '4'), '--preview5-sha256': ('4', '5'),
             '--preview6-sha256': ('5', '6'), '--preview7-sha256': ('6', '7'),
             '--preview8-sha256': ('7', '8'), '--preview9-sha256': ('8', '9'),
             '--preview10-sha256': ('9', '10'), '--preview11-sha256': ('10', '11'),
             '--preview12-sha256': ('11', '12'), '--preview13-sha256': ('12', '13'),
             '--preview14-sha256': ('13', '14'), '--preview15-sha256': ('14', '15'),
             '--preview16-sha256': ('15', '16'), '--preview17-sha256': ('16', '17'),
             '--preview18-sha256': ('17', '18'), '--preview19-sha256': ('18', '19'),
             '--preview20-sha256': ('19', '20'), '--preview21-sha256': ('20', '21')}
    if (len(options) != 2 or options[0] not in pairs
            or not re.fullmatch('[0-9a-fA-F]{64}', options[1])):
        raise SystemExit('usage: check-upgrade.py [--previewN-sha256 SHA256] (4 <= N <= 21)')
    previous, candidate = pairs[options[0]]
    return {previous: PINNED[previous], candidate: options[1].lower()}


def version(n):
    if n == QT6[1]:
        return '4.1.0~preview22-1+agent1'
    return f'4.1.0~preview{n}-1'


def package(n):
    return Path(f'/inputs/preview{n}.deb')


def namespaces():
    return [os.readlink('/proc/self/ns/' + v) for v in NAMESPACES]


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def snapshot(n, expected, target, directory=None):
    # Isolate the checked bytes from concurrent rebuilds of the delivery tree.
    path = (directory or RELEASES / f'4.1-preview{n}') / f'tandem-os_{version(n)}_amd64.deb'
    require(path.resolve(strict=True) == path and path.is_file(), f'unsafe preview{n} path')
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, 'rb') as src, target.open('xb') as out:
        st = os.fstat(src.fileno())
        require(stat.S_ISREG(st.st_mode) and 0 < st.st_size <= MAX_PACKAGE,
                f'unexpected preview{n} file size or type')
        checksum = hashlib.sha256()
        remaining = st.st_size
        while remaining:
            chunk = src.read(min(remaining, 1024**2))
            require(chunk, 'truncated source package')
            checksum.update(chunk)
            out.write(chunk)
            remaining -= len(chunk)
        require(not src.read(1) and checksum.hexdigest() == expected,
                f'preview{n} SHA-256 mismatch')
    target.chmod(0o400)


def legacy_scratch():
    # A pair of packages plus a staged upgrade can exceed a small tmpfs.
    # Both choices are fixed local scratch roots, never supplied by a package.
    scratch = Path('/dev/shm')
    if scratch.is_mount() and scratch.resolve()==scratch:
        space = os.statvfs(scratch)
        if space.f_bavail * space.f_frsize < 420 * 1024**2:
            scratch = Path('/tmp')
    else:
        scratch = Path('/tmp')
    require(scratch.is_dir() and scratch.resolve()==scratch and scratch.stat().st_uid==0
            and scratch.stat().st_mode & stat.S_ISVTX, 'unsafe scratch directory')
    return scratch


def launch():
    inputs = releases(sys.argv[1:])
    require(os.geteuid() != 0, 'run as a non-root user')
    directory = None
    system = Path('/')
    if tuple(inputs) == QT6:
        directory, system = Path(sys.argv[2]), Path(sys.argv[5])
        require(directory.is_dir() and directory.resolve() == directory
                and directory.stat().st_uid == os.getuid() and not directory.stat().st_mode & 0o077,
                'use a private absolute package directory (mode 0700)')
        require(system.resolve(strict=True) == system and not directory.is_relative_to(system)
                and not system.is_relative_to(directory), 'use a separate Debian 13 test root')
        scratch = directory
    else:
        scratch = legacy_scratch()
    args = ['/usr/bin/bwrap', '--unshare-all', '--unshare-user', '--uid', '0', '--gid', '0',
            '--cap-drop', 'ALL', '--new-session', '--die-with-parent', '--clearenv',
            '--setenv', 'PATH', '/usr/sbin:/usr/bin:/sbin:/bin', '--setenv', 'LC_ALL', 'C',
            '--setenv', 'HOME', '/work/home', '--setenv', 'TMPDIR', '/work/tmp',
            '--dev', '/dev', '--proc', '/proc', '--dir', '/etc', '--dir', '/run', '--dir', '/var']
    for name in ('bin', 'sbin', 'lib', 'lib64', 'share/dpkg'):
        args.extend(['--ro-bind', str(system / 'usr' / name), '/usr/' + name])
        if '/' not in name:
            args.extend(['--symlink', 'usr/' + name, '/' + name])
    with tempfile.TemporaryDirectory(dir=scratch, prefix='tandem-upgrade.') as private:
        if directory:
            db = system / 'var/lib/dpkg'
            for name in ('status', 'info'):
                src = db / name
                require(src.resolve(strict=True) == src, 'unexpected dpkg database path')
                args.extend(['--ro-bind', str(src), '/seed/' + name])
            # Qt 6 packages use the system runtime. No host filesystem writes by dpkg.
            args.extend(['--size', str(192 * 1024**2), '--perms', '0700', '--tmpfs', '/work'])
        else:
            work = Path(private) / 'work'
            work.mkdir(mode=0o700)
            args.extend(['--bind', str(work), '/work'])
        for n, expected in inputs.items():
            copy = Path(private) / package(n).name
            snapshot(n, expected, copy, directory)
            args.extend(['--ro-bind', str(copy), str(package(n))])
        args.extend(['--ro-bind', str(Path(__file__).resolve()), '/check.py',
                     '--symlink', 'work/tmp', '/tmp',
                     '--remount-ro', '/', '--chdir', '/work', '--',
                     '/usr/bin/python3', '-IB', '/check.py', *namespaces(), *sys.argv[1:]])
        subprocess.run(args, env={}, stdin=subprocess.DEVNULL, close_fds=True, check=True)


def check_sandbox():
    expected = sys.argv[1:1 + len(NAMESPACES)]
    require(len(expected) == len(NAMESPACES) and all(a != b for a, b in zip(expected, namespaces())),
            'missing isolated user/mount/network/PID namespace')
    require(os.getuid() == os.getgid() == 0 and Path.cwd() == WORK and not any(WORK.iterdir()),
            'not a fresh namespaced workspace')
    mapping = Path('/proc/self/uid_map').read_text().split()
    require(len(mapping) == 3 and mapping[0] == '0' and int(mapping[1]) > 0 and mapping[2] == '1',
            'expected one unmapped host user, never host root')
    require(WORK.is_mount() and stat.S_IMODE(WORK.stat().st_mode) == 0o700
            and os.statvfs('/').f_flag & os.ST_RDONLY, 'workspace or mount permissions changed')
    require('CapEff:\t0000000000000000' in Path('/proc/self/status').read_text(),
            'effective capabilities are not empty')
    for name in ('/etc', '/var', '/run'):
        require(not any(Path(name).iterdir()) and os.statvfs(name).f_flag & os.ST_RDONLY,
                'host configuration or state visible')
    require(not Path('/home').exists() and not Path('/opt').exists(), 'unexpected host mount')
    require(set(os.environ) <= {'PATH', 'HOME', 'PWD', 'LC_ALL', 'LC_CTYPE', 'TMPDIR'},
            'unexpected environment')
    for path in [WORK / 'home', WORK / 'tmp', DB / 'updates', DB / 'info', DB / 'triggers']:
        path.mkdir(parents=True)
    (DB / 'status').touch()
    print('PASS separate user/mount/network/PID namespaces, empty private dpkg database', flush=True)


def other_packages():
    query = ['dpkg-query', '--admindir=' + str(DB), '--show',
             '--showformat=${Package}:${Architecture} ${Version} ${Status}\\n']
    return sorted(row for row in subprocess.check_output(query, text=True).splitlines()
                  if not row.startswith('tandem-os:'))


def seed_debian():
    release = Path('/usr/lib/os-release').read_text().splitlines()
    require('ID=debian' in release and 'VERSION_ID="13"' in release, 'expected Debian 13')
    seed = Path('/seed')
    require(all(os.statvfs(seed / name).f_flag & os.ST_RDONLY for name in ('info', 'status')),
            'expected read-only dpkg snapshot')
    status = (seed / 'status').read_bytes()
    require(not re.search(rb'^Package: tandem-os$', status, re.M)
            and not list((seed / 'info').glob('tandem-os*.list')), 'use a clean baseline')
    (DB / 'status').write_bytes(status)
    for src in (seed / 'info').glob('*.list'):
        require(src.is_file() and not src.is_symlink(), 'invalid dpkg file list')
        shutil.copyfile(src, DB / 'info' / src.name)
    # Shared with the Debian base. dpkg correctly leaves it in place after removal.
    (ROOT / 'usr/share/doc').mkdir(parents=True)
    baseline = other_packages()
    require(baseline and any((DB / 'info').glob('*.list')), 'empty Debian snapshot')
    print('PASS Debian 13,', subprocess.check_output(['dpkg', '--version'], text=True).splitlines()[0])
    print('BASE', len(baseline), 'other packages, status SHA-256', digest(DB / 'status'), flush=True)
    return baseline


def check_qt6(n, fields, files):
    depends = {s.strip() for s in fields.get('Depends', '').split(',')}
    require({'libqt6core6t64 (>= 6.8)', 'qt6-wayland', 'qml6-module-qtquick', 'qt6-svg-plugins'}
            <= depends and not any('qt5' in dep for dep in depends), 'expected Debian Qt 6 dependencies')
    if n == QT6[1]:
        require({'python3 (>= 3.11)', 'dbus-bin'} <= depends, 'missing Agent dependencies')
    required = {'tandem-os', 'tandem-indexd', 'tandem-wish-gateway', 'QT6-DEPENDS',
                'LICENSE', 'LICENSE-Go', 'THIRD_PARTY.md'}
    required.update('qml/shaders/' + v + '.frag.qsb' for v in ('blur', 'glass', 'frame'))
    agent = {'LICENSE-ACI', 'tools/wish-model/LICENSE-tandem', 'tandem-windows', 'tandem-tasks',
             'aci-manager', 'aci-cli', 'aci-mcp', 'tools/tandem-agent'}
    names = {key.removeprefix('opt/tandem/') for key in files if key.startswith('opt/tandem/')}
    require(required <= names and agent & names == (agent if n == QT6[1] else set())
            and any(name.startswith('third-party/') for name in names) == (n == QT6[1])
            and 'usr/share/doc/tandem-os/copyright' in files
            and not any(name.startswith('runtime/') for name in names), 'unexpected Qt 6 payload')
    require(all(files['opt/tandem/' + name][1] != hashlib.sha256(b'').hexdigest()
                for name in (required | agent) & names), 'empty Qt 6 payload')


def read_package(n, expected):
    path = package(n)
    require(os.statvfs(path).f_flag & os.ST_RDONLY and path.is_file() and digest(path) == expected,
            'sandbox package mount or digest mismatch')
    with subprocess.Popen(['dpkg-deb', '--ctrl-tarfile', path], stdout=subprocess.PIPE) as proc:
        with proc.stdout:
            data = proc.stdout.read(128 * 1024 + 1)
        require(len(data) <= 128 * 1024 and proc.wait() == 0, 'unexpected control archive size')
    with tarfile.open(fileobj=io.BytesIO(data), mode='r:') as control:
        files = control.getmembers()
        require(len(files) == 2 and files[0].name == '.' and files[0].isdir() and
                files[1].name == './control' and files[1].type == tarfile.REGTYPE and
                files[1].size <= 16 * 1024 and files[1].mode == 0o644,
                'control archive must have no scripts, triggers or other entries')
        fields = email.parser.BytesHeaderParser().parsebytes(control.extractfile(files[1]).read())
        require([fields.get_all(k) for k in ['Package', 'Version', 'Architecture']] ==
                [['tandem-os'], [version(n)], ['amd64']], 'package identity mismatch')
    records = {}
    families = FAMILIES + (('usr/share/doc/tandem-os/',) if n in QT6 else ())
    directories = set()
    size = 0
    with subprocess.Popen(['dpkg-deb', '--fsys-tarfile', path], stdout=subprocess.PIPE) as proc:
        with tarfile.open(fileobj=proc.stdout, mode='r|') as archive:
            for item in archive:
                dst = PurePosixPath(item.name)
                key = str(dst)
                require(len(records) + len(directories) < 4096 and
                        item.name == ('.' if key == '.' else './' + key) and key.isprintable() and
                        not dst.is_absolute() and '..' not in dst.parts and
                        item.uid == item.gid == 0 and key not in records and key not in directories,
                        'unsafe or duplicate entry')
                if item.isdir():
                    require(item.mode == 0o755 and (key == '.' or any(
                        family.startswith(key + '/') or key.startswith(family)
                        for family in families)), 'unexpected directory ' + key)
                    directories.add(key)
                    continue
                require(item.type == tarfile.REGTYPE and key.startswith(families)
                        and item.mode in (0o644, 0o755) and item.size >= 0,
                        'unexpected payload ' + key)
                if key in NEW_TOOLS or (n in WITH_STUDIO and any(key in files for files in CHANGES.values())):
                    require(item.size > 0, 'empty package file ' + key)
                size += item.size
                require(size < 160 * 1024**2, 'unexpected package size')
                records[key] = (item.mode, hashlib.file_digest(archive.extractfile(item), 'sha256').hexdigest())
        with proc.stdout:
            require(len(proc.stdout.read(65537)) <= 65536, 'unexpected archive padding')
        require(proc.wait() == 0, 'broken package payload')
    if n in QT6:
        check_qt6(n, fields, records)
    print(f'PASS preview{n} SHA-256 {expected}, no maintainer scripts, {len(records)} files, {size} bytes')
    return records, directories


def sentinels():
    items = ['home/test/.config/tandem/settings.json', 'home/test/Documents/draft.txt',
             'home/test/.local/share/tandem/state.db', 'etc/sddm.conf',
             'usr/share/wayland-sessions/other.desktop', 'usr/lib/systemd/user/other.service',
             'usr/share/sddm/themes/tandem/local.conf', 'opt/tandem/local-notes.txt']
    for item in items:
        path = ROOT / item
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open('xb') as out:
            out.write(('private fixture ' + item).encode())
    return items


def fingerprint(path):
    st = path.lstat()
    require(stat.S_ISREG(st.st_mode) and st.st_uid == st.st_gid == 0 and st.st_nlink == 1,
            'unexpected file shape ' + str(path))
    return stat.S_IMODE(st.st_mode), digest(path)


def unchanged(items):
    return {name: (fingerprint(ROOT / name), (ROOT / name).stat().st_ino,
                   (ROOT / name).stat().st_ctime_ns) for name in items}


def check_tools(n, files):
    present = NEW_TOOLS.intersection(files)
    require(present == (NEW_TOOLS if n in WITH_STUDIO else set()),
            'wrong studio.mjs or local_wish.py presence for ' + (version(n) if n else 'purge'))


def check_replacements(original, updated, candidate='5'):
    if candidate in ('7', '10'):
        frame = 'opt/tandem/qml/' + ('NativeFrame.qml' if candidate == '7' else 'LayoutRestore.qml')
        require(frame not in original and frame in updated and updated[frame][0] == 0o644
                and updated[frame][1] != hashlib.sha256(b'').hexdigest(), 'new window frame missing or empty')
    # Permission-only changes do not count as a replacement.
    for path, mode in CHANGES[candidate].items():
        require(path in original and path in updated, 'missing upgrade target ' + path)
        require(original[path][0] == updated[path][0] == mode, 'unexpected mode ' + path)
        require(original[path][1] != updated[path][1], 'unchanged content ' + path)


def dpkg(*args):
    cmd = ['dpkg', '--root=' + str(ROOT), '--admindir=' + str(DB), '--log=/work/dpkg.log',
           '--no-triggers', *args]
    completed = subprocess.run(cmd, text=True, capture_output=True)
    if completed.returncode:
        raise RuntimeError(f'dpkg exited {completed.returncode}\n' + completed.stderr[-1600:])


def verify(n, packages, saved, base_dirs, baseline=None):
    query = ['dpkg-query', '--admindir=' + str(DB)]
    status = subprocess.run([*query, '--show', '--showformat=${Status} ${Version}', 'tandem-os'],
                            text=True, capture_output=True)
    expected = {}
    dirs = set()
    if n:
        expected, dirs = packages[n]
        require(status.returncode == 0 and status.stdout == 'install ok installed ' + version(n),
                'wrong installed version')
        listed = subprocess.check_output([*query, '--listfiles', 'tandem-os'], text=True)
        require({str(PurePosixPath(f.lstrip('/'))) for f in listed.splitlines()} ==
                set(expected) | dirs, 'dpkg inventory mismatch')
        for name in dirs - {'.'}:
            st = (ROOT / name).lstat()
            require(stat.S_ISDIR(st.st_mode) and st.st_uid == st.st_gid == 0
                    and stat.S_IMODE(st.st_mode) == 0o755,
                    'directory mismatch ' + name)
    else:
        require(status.returncode == 1 and not status.stdout and not list((DB / 'info').glob('tandem-os.*')),
                'package remained in private database')
    require(saved == unchanged(saved), 'user or non-package files changed')
    entries = {}
    seen_dirs = set()
    for path in ROOT.rglob('*'):
        if path.is_relative_to(DB):
            continue
        require(not path.is_symlink(), 'unexpected symlink')
        name = str(path.relative_to(ROOT))
        if path.is_dir():
            seen_dirs.add(name)
        elif name not in saved:
            entries[name] = fingerprint(path)
    require(seen_dirs == base_dirs | (dirs - {'.'}), 'extra or missing directories')
    require(entries == expected, 'installed bytes, modes or file set differ')
    if baseline is not None:
        require(other_packages() == baseline, 'unrelated package state changed')
    if WITH_STUDIO.intersection(packages):
        check_tools(n, entries)
        print('PASS studio.mjs and local_wish.py', 'installed and verified' if n in WITH_STUDIO else 'absent')
    result = version(n) if n else ('package absent' if baseline is not None else 'purged')
    print(f'PASS {result}, {len(entries)} package files, '
          f'{len(saved)} untouched sentinels', flush=True)
    return entries


def exercise():
    check_sandbox()
    inputs = releases(sys.argv[1 + len(NAMESPACES):])
    baseline = seed_debian() if tuple(inputs) == QT6 else None
    previous, candidate = inputs
    packages = {n: read_package(n, digest) for n, digest in inputs.items()}
    original, updated = (packages[n][0] for n in inputs)
    if candidate in WITH_STUDIO:
        check_tools(previous, original)
        check_tools(candidate, updated)
    if candidate in CHANGES:
        check_replacements(original, updated, candidate)
    print('DELTA', len(updated.keys() - original.keys()), 'added,',
          len(original.keys() - updated.keys()), 'removed,',
          sum(original[name] != updated[name] for name in updated.keys() & original.keys()), 'changed')
    saved = unchanged(sentinels())
    base_dirs = {str(p.relative_to(ROOT)) for p in ROOT.rglob('*')
                 if p.is_dir() and not p.is_relative_to(DB)}
    initial = None
    # Only the legacy Qt 5 previews use an empty database without dependencies.
    flags = ['--force-depends'] if baseline is None else []
    for n in (previous, candidate, previous):
        dpkg(*flags, '--install', package(n))
        entries = verify(n, packages, saved, base_dirs, baseline)
        if initial is None:
            initial = entries
        elif n == candidate and candidate in CHANGES:
            check_replacements(initial, entries, candidate)
            print(f'PASS preview{candidate} replaced {len(CHANGES[candidate])} required files, verified modes and SHA-256 values')
        elif n == previous:
            require(entries == initial, 'rollback differs from the initial installation')
            print('PASS rollback matches all initial package files, modes and SHA-256 values')
    if baseline is not None:
        dpkg('--remove', 'tandem-os')
        verify(None, packages, saved, base_dirs, baseline)
        dpkg('--install', package(candidate))
        verify(candidate, packages, saved, base_dirs, baseline)
    dpkg('--purge', 'tandem-os')
    verify(None, packages, saved, base_dirs, baseline)
    if baseline is not None:
        print(f'PASS install, upgrade, rollback, remove, reinstall and purge. '
              f'Checked dependencies and {len(baseline)} unrelated packages at every step')


if __name__ == '__main__':
    os.umask(0o022)
    if __file__ == '/check.py':
        exercise()
    else:
        launch()
