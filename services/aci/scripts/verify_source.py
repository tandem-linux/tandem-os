"""Offline verification of the standalone Rust ACI workspace and its dependency boundary."""
from pathlib import Path
import argparse
import json
import subprocess

ROOT = Path(__file__).resolve().parents[1]
CORE = {
    'aci-protocol': set(),
    'aci-uds': {'aci-protocol'},
    'aci-sdk': {'aci-protocol', 'aci-uds'},
    'aci-manager': {'aci-protocol', 'aci-uds'},
    'aci-cli': {'aci-sdk'},
    'aci-mcp': {'aci-sdk'},
}


def verify(tandem):
    meta = json.loads(subprocess.check_output(
        ['cargo', 'metadata', '--offline', '--locked', '--format-version', '1', '--no-deps'], cwd=ROOT))
    license_path = ROOT / 'LICENSE'
    if not license_path.is_file() or 'SPDX-License-Identifier: LicenseRef-MITNC-1.0' not in license_path.read_text().splitlines():
        raise ValueError('Missing ACI MITNC-1.0 license')
    names = {p['name'] for p in meta['packages']}
    if not CORE.keys() <= names:
        raise ValueError('Incomplete ACI core')
    for p in meta['packages']:
        name = p['name']
        manifest = Path(p['manifest_path'])
        if p['license'] or (manifest.parent / (p['license_file'] or '')).resolve() != license_path:
            raise ValueError(f'Check license-file for {name}')
        folder = manifest.relative_to(ROOT).parts[0]
        expected = CORE[name] if folder == 'crates' else {'aci-sdk'}
        refs = {d['name'] for d in p['dependencies']}
        if refs & names != expected:
            raise ValueError(f'Check dependencies of {name}')
    print('PASS 6 independent Rust ACI packages, application dependencies use aci-sdk')
    if tandem:
        raw = (tandem / 'experiments/aci/app-functions.json').read_bytes()
        if raw != (ROOT / 'providers/tandem-catalog/app-functions.json').read_bytes():
            raise ValueError('Review and sync the catalog declarations')
        print('PASS tandem declaration copy matches the desktop prototype')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--tandem', type=Path, help='Path to the tandem-os source tree')
    opts = parser.parse_args()
    verify(opts.tandem)
