"""Check every installed projection via the actual unprivileged guest worker."""
import base64
import json
from pathlib import Path
import struct
import sys


def probes(root):
    if (root / "text").is_dir():
        yield "query", "出差凭证"
    if (root / "image").is_dir():
        yield "imageQuery", "傍晚的海岸"
        yield "image", base64.b64encode(bytes((25, 107, 162)) * 224 * 224).decode()


mode, root = sys.argv[1:]
cases = list(probes(Path(root)))
if not cases or mode not in ("requests", "responses"):
    sys.exit("Expected at least one configured encoder and a probe mode")
for op, data in cases:
    if mode == "requests":
        print(json.dumps({"operation": op, "value": data}))
    else:
        response = json.loads(sys.stdin.readline())
        values = struct.unpack("<512f", base64.b64decode(response["vector"], validate=True))
        if not .99 < sum(x*x for x in values) < 1.01:
            sys.exit(f"Invalid {op} embedding")
        print(f"PASS local {op} encoder, 512 dimensions as tandem")
if mode == "responses" and sys.stdin.read():
    sys.exit("Unexpected extra response")
