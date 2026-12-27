#!/bin/bash
# Only a new Debian test overlay. Index grants and revocation use the real desktop UI.
set -euo pipefail
umask 077
ulimit -c 0
cd -- "$(dirname -- "$0")/.."
if [[ $# -lt 2 || $# -gt 3 || ! ${3:-basic} =~ ^(basic|semantic|photos)$ ||
      ! $1 =~ ^/mnt/h/tandem-linux/vm-preview/debian13-[[:alnum:]_-]+/tandem\.qcow2$ ||
      ! $2 =~ ^[[:xdigit:]]{64}$ ]]; then
    echo 'Usage: bash tests/lab-index.sh /mnt/h/tandem-linux/vm-preview/debian13-.../tandem.qcow2 SHA256 [basic|semantic|photos]' >&2
    exit 2
fi
if (( EUID == 0 )); then
    uid=${TANDEM_DEV_UID:-1000}
    [[ $uid =~ ^[1-9][0-9]*$ && -c /dev/kvm ]]
    IFS=: read -r login _ _ gid _ home _ < <(getent passwd "$uid")
    [[ $home == /* && -d $home ]]
    exec setpriv --reuid "$uid" --regid "$gid" --groups "$gid,$(stat -c %g /dev/kvm)" --no-new-privs \
        env HOME="$home" USER="$login" LOGNAME="$login" XDG_RUNTIME_DIR="/run/user/$uid" \
        bash tests/lab-index.sh "$@"
fi
image=$1 expected=${2,,}
mode=${3:-basic}
count=3
if [[ $mode == photos ]]; then
    : "${TANDEM_TEST_PHOTOS:?Provide a folder created with tests/photo-fixtures.py}"
    count=10
fi
mountpoint -q /mnt/h
[[ -w /dev/kvm && -f $image && $(realpath -e "$image") == "$image" ]]
verify() { local hash; hash=$(sha256sum < "$image"); [[ ${hash%% *} == "$expected" ]]; }
verify || { echo 'Factory SHA-256 mismatch' >&2; exit 1; }
qemu-img info --output=json -f qcow2 "$image" | python3 -IB -c '
import json, sys
i=json.load(sys.stdin)
assert i["format"]=="qcow2" and "backing-filename" not in i and "data-file" not in i["format-specific"]["data"]'

lab=/mnt/h/tandem-linux/vm-tests
mkdir -p "$lab"
[[ $(realpath -e "$lab") == "$lab" ]]
evidence=$(mktemp -d "$lab/index-$(date +%Y%m%d-%H%M%S)-XXXXXXXX")
exec > >(tee "$evidence/lab.log") 2>&1
printf 'Evidence: %s\n' "$evidence"
printf '%s  %s\n' "$expected" "$image" | tee "$evidence/verified-image.txt"
state=$(mktemp -d /tmp/tandem-qa-index-XXXXXXXX)
run=$state/run
mkdir "$run"
printf '%s\n' "$run" >"$state/path"
export TANDEM_VM_STATE_DIR="$state" TANDEM_BUILD_DIR="$state" TANDEM_VM_DIR="$run" TANDEM_IMAGE="$image"
export TANDEM_VM_GPU=0 TANDEM_TCG=0 TANDEM_VM_RAM=3072 TANDEM_BOOT_TIMEOUT=150 TANDEM_EXEC_TIMEOUT=85
export TANDEM_VM_AUDIO=none TANDEM_VM_NETWORK=none PYTHONDONTWRITEBYTECODE=1
ctl() {
    [[ $state == /tmp/tandem-qa-index-???????? && -O $state && ! -L $state &&
       $TANDEM_VM_STATE_DIR == "$state" && $(cat "$state/path") == "$run" ]] || return 2
    bash vm.sh "$@"
}
cleanup() {
    local rc=$?
    trap - EXIT
    trap '' INT TERM HUP
    if [[ -e $state/qemu.pid || -S $state/qmp.sock || -S $state/qga.sock ]]; then ctl stop || exit 1; fi
    [[ ! -e $state/qemu.pid && ! -e $state/qmp.sock && ! -e $state/qga.sock ]] || exit 1
    for f in "$run"/desktop-*.png "$run/session.qcow2" "$run/serial.log" "$state/path"; do
        if [[ -f $f && ! -L $f ]]; then unlink "$f"; fi
    done
    rmdir "$run" "$state"
    verify || { echo 'Factory SHA-256 changed' >&2; exit 1; }
    echo 'PASS disposable files removed, factory SHA-256 unchanged'
    if (( rc == 0 )); then
        (cd "$evidence" && sha256sum *.png *.json samples-*.sha256 *.txt > SHA256SUMS)
        echo "PASS desktop index service. Evidence: $evidence"
    else
        echo "FAIL service checks (exit $rc). Partial evidence: $evidence" >&2
    fi
    exit "$rc"
}
trap cleanup EXIT
trap 'exit 130' INT TERM HUP
qemu-img create -q -f qcow2 -F qcow2 -b "$image" "$run/session.qcow2"
qemu-img info --output=json -f qcow2 "$run/session.qcow2" >"$evidence/overlay.json"
ctl resume-headless
ctl check
ctl info
ctl exec dpkg-query -W tandem-desktop-vm
shot() {
    local pic
    sleep .6
    pic=$(ctl capture)
    [[ $pic == "$run"/desktop-*.png && -s $pic && ! -L $pic ]]
    python3 -IB -c 'import struct,sys; assert struct.unpack(">II",open(sys.argv[1],"rb").read(24)[16:])==(1440,900)' "$pic"
    install -m600 "$pic" "$evidence/$1.png"
    unlink "$pic"
    echo "Captured $1.png"
}

click() { ctl click "$1" "$2"; sleep "${3:-.65}"; }
finder() {
    local query='几时开会商量技术开发安排'
    if [[ $mode == photos ]]; then query='一只猫的脸部特写'; fi
    ctl key ctrl k
    sleep .6
    ctl exec bash -ec 'printf %s "$1" | wl-copy >/dev/null 2>&1' -- "$query"
    ctl key ctrl v
    sleep 1
    shot "$1"
    if [[ $mode == photos && $1 == 05a-semantic-search ]]; then
        # The actual thumbnail is auburn. A generic blue Files icon or
        # a placeholder must not count as showing the selected scene.
        ctl exec python3 -IB -c '
import subprocess
pixels = subprocess.check_output(["grim","-g","447,248 34x34","-t","ppm","-"])[-34*34*3:]
warm = sum(r>g+12 and g>b+5 for r,g,b in zip(pixels[::3],pixels[1::3],pixels[2::3]))
assert warm > 160, ("missing photo thumbnail", warm)
print("PASS photo thumbnail in Ctrl+K")'
    fi
    ctl exec bash -ec '
        set -o pipefail
        grim -g "486,234 530x64" -s 3 - | tesseract stdin stdout -l chi_sim+eng --psm 7' >"$evidence/$1.txt"
    cat "$evidence/$1.txt"
    ctl key esc
    sleep .7
}
samples() {
    ctl exec bash -ec 'test "$(find Pictures -type f | wc -l)" -eq "$1"
        sha256sum Pictures/*' -- "$count" >"$evidence/samples-$1.sha256"
}

# Inspect the accepted connection before requesting read-only status. The
# desktop limits access to its own /proc metadata, including client FDs.
previous=
check_index() {
    ctl exec systemctl --user is-active --quiet tandem-indexd.socket
    ctl exec systemctl --user is-active --quiet tandem-indexd.service
    ctl exec python3 -IB -c '
from pathlib import Path
from contextlib import closing
import hashlib, json, os, socket, sqlite3, stat, subprocess, sys, time

stage, prior, mode = sys.argv[1:]
photos = mode == "photos"
before = json.loads(prior) if prior else {}
def output(*args):
    return subprocess.check_output(args, text=True).strip()

desktop = int(output("pgrep","-xu","tandem","tandem-os"))
assert "TANDEM_INDEX_MODE=service" in output("systemctl","show","tandem-vm.service","-p","Environment","--value").split()
worker = int(output("systemctl","--user","show","-p","MainPID","--value","tandem-indexd.service"))
assert worker != desktop and Path(f"/proc/{worker}/exe").samefile("/opt/tandem/tandem-indexd")
sock = Path(os.environ["XDG_RUNTIME_DIR"])/"tandem/index.sock"
st = sock.lstat()
assert stat.S_ISSOCK(st.st_mode) and st.st_uid == os.getuid() and stat.S_IMODE(st.st_mode) == 0o600
if before:
    assert desktop == before["desktop"], "desktop replaced"
    if stage != "reconnected":
        assert st.st_ino == before["socket"], "unexpected socket replacement"
    assert (worker != before["worker"]) == (stage in ("restored","reconnected")), "unexpected worker PID"

cache = Path(".cache/tandem")
db = cache/"file-index/local-v1.sqlite"
config = Path(".config/tandem/file-index.ini")
expected = {str(p.absolute()) for p in Path("Pictures").iterdir()}
assert len(expected) == (10 if photos else 3)
hello = dict(op="hello",version=2,store=str(Path.home()/".cache"),config=str(Path.home()/".config"))
deadline = time.monotonic() + 60
while True:
    try:
        peers = [line.split() for line in output("ss","-xnpH").splitlines() if "ESTAB" in line]
        connected = [p for p in peers if len(p)>8 and p[4]==str(sock) and f"pid={worker}," in p[8]]
        assert any(p[5]==q[7] and p[7]==q[5] for p in connected for q in peers if len(q)>=8), "missing active index connection"
        assert int((cache/"file-index.owner").read_text().splitlines()[0]) == worker, "wrong index writer"
        fields = dict(line.split("=",1) for line in config.read_text().splitlines() if "=" in line) if config.exists() else {}
        result = dict(stage=stage,desktop=desktop,worker=worker,socket=st.st_ino,connected=True,images=0)
        if stage in ("indexed","restored","confirm-clear","reconnected"):
            assert fields.get("selectedRoot") == str(Path("Pictures").absolute())
            assert (fields.get("ocr") == "true") == (not photos), "unexpected OCR grant"
            assert fields.get("grantId") and fields.get("rootIdentity"), "missing folder grant"
            result["grant_sha256"] = hashlib.sha256(fields["grantId"].encode()).hexdigest()
            if stage != "indexed":
                assert result["grant_sha256"] == before["grant_sha256"], "grant changed"
            with closing(sqlite3.connect(db.absolute().as_uri()+"?mode=ro",uri=True)) as con:
                rows = dict(con.execute("select path, length(body) from files where kind = ?",("photo",)))
                result["ocr_vectors"] = con.execute("select count(*) from files where length(ocr_vec)>0").fetchone()[0]
                if photos:
                    vectors = dict(con.execute("select path,vec from files where kind=?",("photo",)))
                    assert all(v and len(v)==528 and v[:4]==b"TIM2" for v in vectors.values()), "waiting for visual vectors"
                    assert not any(rows.values()) and not result["ocr_vectors"], "unexpected OCR data"
                    result.update(visual_vectors=len(vectors))
                else:
                    assert all(rows.values()), ("waiting for three OCR results",rows)
            assert set(rows) == expected
            result.update(images=len(rows),ocr_lengths=sorted(n or 0 for n in rows.values()))
        else:
            assert not fields.keys() & {"root","selectedRoot","rootIdentity","grantId","ocr","purgePending"}, "unexpected persisted grant"
            assert not any(db.parent.glob("local-v1.sqlite*")), "unexpected index database"
        with socket.socket(socket.AF_UNIX) as client:
            client.settimeout(4)
            client.connect(str(sock))
            client.sendall(json.dumps(hello).encode()+b"\n")
            with client.makefile("rb") as stream:
                live = json.loads(stream.readline(65536))
        assert live["op"] == "state" and not live["busy"], "worker still indexing"
        assert live["count"] == result["images"] and live["ocr"] == (bool(result["images"]) and not photos), "unexpected live index state"
        assert live["root"] == fields.get("selectedRoot","") and live["grantId"] == fields.get("grantId",""), "grant mismatch"
        result.update(status=live["status"],model=live["modelStatus"])
        print(json.dumps(result))
        break
    except (OSError,sqlite3.OperationalError,AssertionError):
        if time.monotonic() >= deadline:
            raise
        time.sleep(.5)
' "$1" "$previous" "$mode" >"$evidence/$1.json"
    previous=$(cat "$evidence/$1.json")
    echo "PASS $previous"
}

if [[ $mode == photos ]]; then
    python3 -IB tests/stage-photos.py "$TANDEM_TEST_PHOTOS" "$state" >"$evidence/queries.json"
fi
samples before
shot 01-boot
check_index clean
ctl key ctrl shift j
shot 02-task-center
# Cancel the suggested HOME, select Pictures. The vision run leaves OCR off.
click 455 536 1.3
click 837 599
click 238 661
click 258 743
if [[ $mode == photos ]]; then
    shot 03-pictures-no-ocr
else
    click 547 482
    shot 03-pictures-ocr
fi
check_index pre-grant
click 906 599
check_index indexed
shot 04-indexed
ctl exec systemctl --user restart tandem-indexd.service
check_index restored
shot 05-restored
if [[ $mode == photos ]]; then
    ctl exec python3 -IB -c "$(cat tests/guest-photos.py)" "$previous" "$(cat "$evidence/queries.json")" >"$evidence/photos.json"
    python3 -IB - "$evidence/photos.json" <<'PY'
import json,sys
for kind, rows in json.load(open(sys.argv[1])).items():
    print(f"{kind}: {sum(row['top1'] for row in rows)}/{len(rows)} correct first result or expected empty")
PY
    finder 05a-semantic-search
elif [[ $mode == semantic ]]; then
    ctl exec python3 -IB -c "$(cat tests/guest-semantic.py)" "$previous" >"$evidence/semantic.json"
    python3 -IB - "$evidence/semantic.json" <<'PY'
import json,sys
for kind, rows in json.load(open(sys.argv[1])).items():
    print(f"{kind}: {sum(row['top1'] for row in rows)}/{len(rows)} paraphrases matched first")
PY
    finder 05a-semantic-search
fi

# Exercise the reconnected desktop, without writing a note or a checklist.
ctl key ctrl shift j
sleep .8
if [[ $mode == photos ]]; then
    click 554 394
    ctl exec bash -ec 'printf %s "找出一只猫的脸部特写的照片，整理成手记" | wl-copy >/dev/null 2>&1'
    ctl key ctrl v
    sleep .5
else
    click 469 452
fi
click 1002 533
shot 06-approval
ctl exec bash -ec '
    set -o pipefail
    scope=$(grim -g "435,370 190x33" -s 3 - | tesseract stdin stdout -l eng --psm 7)
    echo "Visible request folder: $scope"
    [[ $scope == *Pictures* ]]'
click 990 537
# A single visual suggestion must start unchecked. Its preview button
# only becomes active after an explicit selection in the focused list.
if [[ $mode == photos ]]; then
    sleep 1
    shot 06a-unselected
    ctl exec python3 -IB -c '
import subprocess
band = subprocess.check_output(["grim","-g","965,536 50x52","-t","ppm","-"])[-50*52*3:]
assert sum(band.count(bytes.fromhex(c)) for c in ("326cb5","225ca8")) < 40, "unexpected preselection"'
    ctl key spc
fi
ctl exec python3 -IB -c '
import subprocess, sys, time
top = 536 if sys.argv[1]=="photos" else 620
for _ in range(60):
    band = subprocess.check_output(["grim","-g",f"965,{top} 50x95","-t","ppm","-"])[-50*95*3:]
    if sum(band.count(bytes.fromhex(c)) for c in ("326cb5","225ca8")) > 200:
        break
    time.sleep(.5)
else:
    raise AssertionError("missing search results")' "$mode"
shot 07-results
ctl key esc
sleep .8
click 258 743
shot 08-index-settings
click 643 482
shot 09-review-clear
check_index confirm-clear
# A socket outage must invalidate the pending, unconfirmed clear. On
# reconnection, only a fresh pair of user actions should purge the index.
ctl exec systemctl --user stop tandem-indexd.socket tandem-indexd.service
sleep 1
shot 09a-disconnected
ctl exec bash -ec '
    test ! -S "$XDG_RUNTIME_DIR/tandem/index.sock"
    systemctl --user start tandem-indexd.socket
    for _ in {1..40}; do
        if systemctl --user is-active --quiet tandem-indexd.service; then exit 0; fi
        sleep .5
    done
    exit 1'
check_index reconnected
shot 09b-reconnected
click 643 482
shot 09c-confirm-again
click 906 599
check_index cleared
shot 10-cleared
if [[ $mode != basic ]]; then
    finder 11-search-after-clear
    python3 -IB - "$evidence" "$mode" <<'PY'
from pathlib import Path
import sys
def compact(name):
    return "".join((Path(sys.argv[1])/name).read_text().split())
target = "02.png" if sys.argv[2] == "photos" else "会议通知"
assert target in compact("05a-semantic-search.txt")
assert "没有找到匹配" in compact("11-search-after-clear.txt")
print("PASS semantic result in the desktop search, absent after revocation")
PY
fi
samples after
diff -u "$evidence/samples-before.sha256" "$evidence/samples-after.sha256"
echo 'PASS Pictures unchanged after UI grant, service restart, search and revocation'
