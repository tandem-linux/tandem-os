"""Copy only the numbered fixtures into a new lab-index overlay as tandem."""
from base64 import b64encode
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import sys


source, state = map(Path, sys.argv[1:])
if (not re.fullmatch(r"/tmp/tandem-qa-index-[A-Za-z0-9]{8}", str(state))
        or state != state.resolve(strict=True) or state.stat().st_uid != os.getuid()
        or str(state) != os.environ["TANDEM_VM_STATE_DIR"]
        or (state / "path").read_text().strip() != str(state / "run")
        or os.environ["TANDEM_VM_NETWORK"] != "none"):
    sys.exit("Only use this test inside lab-index")
manifest = (source / "manifest.json").read_bytes()
if sha256(manifest).hexdigest() != "bc7bd1c56c916af99abf2e89503b0120c958073bc9592b77c7d4140bac148fd6":
    sys.exit("Wrong photo suite")

# Bound the base64 argument below Linux MAX_ARG_STRLEN. Refuse to
# overwrite or follow an existing file, including on subsequent chunks.
receive = """
from pathlib import Path
import base64, os, sys
name, offset, data = sys.argv[1:]
assert os.getuid() and Path.cwd() == Path("/home/tandem")
assert Path("Pictures").resolve(strict=True) == Path.cwd() / "Pictures"
flags = os.O_NOFOLLOW | os.O_WRONLY | os.O_APPEND
if not int(offset):
    flags |= os.O_CREAT | os.O_EXCL
with os.fdopen(os.open(Path("Pictures") / name, flags, 0o600), "ab") as f:
    assert os.fstat(f.fileno()).st_size == int(offset)
    f.write(base64.b64decode(data, validate=True))
"""
cases = json.loads(manifest)
for row in cases:
    path = source / "images" / row["file"]
    image = path.read_bytes()
    if sha256(image).hexdigest() != row["sha256"]:
        sys.exit("Bad photo " + path.name)
    for start in range(0, len(image), 90000):
        subprocess.run(["bash", "vm.sh", "exec", "python3", "-IB", "-c", receive, path.name,
                        str(start), b64encode(image[start:start+90000]).decode("ascii")],
                       stdout=sys.stderr, check=True)
print(json.dumps(cases, ensure_ascii=False, indent=2))
