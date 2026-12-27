#!/bin/bash
# Run under the image builder's private mount namespace against a trusted,
# newly mounted Debian 13 rootfs. Never install packages into the host Python.
set -euo pipefail
[[ $# == 2 && $EUID == 0 ]] || { echo 'usage: bash model/install.sh AI_DIR MOUNTED_ROOT' >&2; exit 2; }
src=$(realpath -e "$1")
root=$(realpath -e "$2")
dest="$root/opt/tandem-ai"
[[ "$root" != / && -x "$root/usr/bin/python3.13" && -d "$root/opt" && ! -L "$root/opt" ]]
[[ ! -e "$dest" && ! -L "$dest" && -f "$src/SHA256SUMS" ]]
umask 022
(
    cd "$src"
    sha256sum --strict --quiet -c SHA256SUMS
    sha256sum --strict --quiet -c - <<'DIGESTS'
ac2d97712095a558e31573f62f466a3f9d93990898b0ec79d7c974c1780d524a  tandem-qwen3/Qwen3-0.6B-Q4_K_M.gguf
a7ec1b37e6ff9d187e4198c5b6df9a4eb1c74dd31804fb3bac55cc4ceca1ac01  node/bin/node
8ee97f25534a2d4cafd7da7a6333717a64690bc0dc86f3a97b02b2a8138968cf  wheelhouse/requirements.lock
DIGESTS
)
install -d -m755 "$dest"
cp -a --no-preserve=ownership "$src"/{node,tandem-qwen3,wheelhouse,SHA256SUMS} "$dest/"
chmod -R u+rwX,go+rX,go-w "$dest"
(cd "$dest" && sha256sum --strict --quiet -c SHA256SUMS)
env -i PATH=/usr/sbin:/usr/bin:/sbin:/bin LANG=C.UTF-8 HOME=/tmp \
    chroot "$root" /bin/sh -eu -c '
        cd /opt/tandem-ai
        /usr/bin/python3.13 -m venv agent
        agent/bin/python -IB -m pip --isolated install --disable-pip-version-check \
            --no-index --no-cache-dir --only-binary=:all: --find-links=wheelhouse \
            --require-hashes -r wheelhouse/requirements.lock
        agent/bin/python -IB -m pip --isolated check
    '
# Resolve the account and drop groups inside Debian. Some hosts resolve
# chroot --userspec against the host account database instead.
env -i PATH=/usr/sbin:/usr/bin:/sbin:/bin LANG=C.UTF-8 HOME=/home/tandem \
    chroot "$root" /usr/sbin/runuser -u tandem -- /opt/tandem-ai/agent/bin/python -IB -c '
import mcp, sys, os, pwd
assert os.geteuid() != 0 and pwd.getpwuid(os.geteuid()).pw_name == "tandem"
from importlib.metadata import version
assert sys.version_info[:2] == (3, 13) and version("mcp") == "1.29.0"
print("PASS Debian 13 Python 3.13 and MCP 1.29.0 as tandem")
'
echo 'PASS verified Qwen3-0.6B Q4_K_M, CPU runtime and offline MCP dependencies'
