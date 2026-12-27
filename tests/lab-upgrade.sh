#!/bin/bash
# Isolated VM upgrade, rollback and roll-forward. Inputs are the immutable
# rename and preview artifacts recorded in ACCEPTANCE.md. No session lookup.
set -euo pipefail
cd -- "$(dirname "$0")/.."
(( $# == 0 )) || { echo "Usage: bash tests/lab-upgrade.sh" >&2; exit 2; }
if (( EUID == 0 )); then
    uid=${TANDEM_DEV_UID:-1000}
    [[ $uid =~ ^[1-9][0-9]*$ && -c /dev/kvm ]]
    IFS=: read -r login _ _ gid _ home _ < <(getent passwd "$uid")
    [[ $home == /* && -d $home ]]
    exec setpriv --reuid "$uid" --regid "$gid" --groups "$gid,$(stat -c %g /dev/kvm)" --no-new-privs \
        env HOME="$home" USER="$login" LOGNAME="$login" XDG_RUNTIME_DIR="/run/user/$uid" \
        bash tests/lab-upgrade.sh
fi
[[ -w /dev/kvm ]] || { echo 'Run from Ubuntu WSL as root to grant KVM for this process.' >&2; exit 2; }
mountpoint -q /mnt/h
umask 077
root=/mnt/h/tandem-linux
base=$root/vm-rename/debian13-20261227-184916-D0AKNl/tandem.qcow2
base_sha=6db9d1364e18296d446bc1d19e046499c5ab3fa8e0fb3b317f2b4c65b23fd47f
pkg=$root/vm-preview/debian13-20261227-190259-tBHRBg/tandem-desktop-vm.deb
pkg_sha=d482aa8cb3a4d61d286f7408ed32d300d03ff38f968a916d1cdfc8ed56f04bef
old_version=4.1.0~preview21+vm20261227104928
new_version=4.1.0~preview21+vm20261227110331
lab=$root/vm-tests
mkdir -p "$lab"
[[ $(realpath -e "$lab") == "$lab" && $(realpath -e "$base") == "$base" && $(realpath -e "$pkg") == "$pkg" ]]
out=$(mktemp -d "$lab/upgrade-$(date +%Y%m%d-%H%M%S)-XXXXXXXX")
exec > >(tee "$out/lab.log") 2>&1
echo "Lab: $out"
printf '%s  %s\n' "$base_sha" "$base" "$pkg_sha" "$pkg" >"$out/inputs.sha256"
sha256sum -c "$out/inputs.sha256"
[[ $(dpkg-deb -f "$pkg" Package) == tandem-desktop-vm && $(dpkg-deb -f "$pkg" Version) == "$new_version" ]]
dpkg --compare-versions "$new_version" gt "$old_version"
qemu-img info -f qcow2 --output=json "$base" >"$out/base.json"
python3 -B -c 'import json,sys; assert "backing-filename" not in json.load(sys.stdin)' <"$out/base.json"

original=$out/original
mkdir "$original"
qemu-img create -q -f qcow2 -F qcow2 -b "$base" "$original/session.qcow2"
state=$(mktemp -d /tmp/tandem-lab-XXXXXXXX)
echo "Sockets: $state"
export TANDEM_VM_STATE_DIR="$state" TANDEM_BUILD_DIR="$state" TANDEM_VM_DIR="$out" TANDEM_IMAGE="$base"
export TANDEM_VM_GPU=1 TANDEM_VM_RAM=2560 TANDEM_BOOT_TIMEOUT=180 TANDEM_EXEC_TIMEOUT=180 TANDEM_TCG=0
printf '%s\n' "$original" >"$state/path"

current() {
    local dir
    [[ $state == /tmp/tandem-lab-???????? && $TANDEM_VM_STATE_DIR == "$state" && ! -L $state/path ]] || return 2
    dir=$(cat "$state/path") || return 2
    [[ $dir == "$out"/* && -f $dir/session.qcow2 && $(realpath -e "$dir/session.qcow2") == "$dir/session.qcow2" ]] || return 2
    printf '%s\n' "$dir"
}
ctl() {
    current >/dev/null || return 2
    bash vm.sh "$@"
}
stopped() {
    for _ in {1..40}; do
        if [[ ! -e $state/qemu.pid && ! -S $state/qmp.sock && ! -S $state/qga.sock && ! -S $state/video.sock ]]; then return 0; fi
        sleep .25
    done
    echo "Check private test VM at $state" >&2
    return 1
}
finish() {
    local status=$?
    trap - EXIT
    if [[ -s $state/qemu.pid ]]; then ctl stop || return 1; fi
    stopped || return 1
    # Preserve the test disks and all diagnostics. Remove only this run's
    # short-lived socket directory, including the deliberately bad fixture.
    python3 -B - "$state" <<'PY'
import os, re, shutil, sys
from pathlib import Path
path = Path(sys.argv[1])
assert re.fullmatch(r"/tmp/tandem-lab-[A-Za-z0-9]{8}", str(path))
assert path == path.resolve() and path.stat().st_uid == os.getuid()
assert not any(p.is_socket() or p.name == "qemu.pid" for p in path.rglob("*"))
shutil.rmtree(path)
PY
    return "$status"
}
trap finish EXIT
trap 'exit 130' INT TERM

rejected() {
    local log=$out/$1.log rc
    shift
    if ctl "$@" >"$log" 2>&1; then
        cat "$log"
        echo "Unexpected success: $1" >&2
        exit 1
    else rc=$?; fi
    cat "$log"
    case $log in
        */running-*.log) grep -Fq "VM not confirmed stopped." "$log" ;;
        */wrong-hash.log) grep -Fq "Package SHA-256 mismatch" "$log" ;;
        */install-failure.log) grep -Fq "dpkg --install failed" "$log" ;;
    esac
    echo "PASS expected refusal ($rc): $log"
}
history() {
    [[ $(current) == "$2" ]]
    ctl history >"$out/$1.history.json"
    python3 -B - "$out/$1.history.json" "$2" "$original" "${updated:-}" "$base" "$base_sha" "$pkg_sha" "$old_version" "$new_version" <<'PY'
import json, sys, uuid
from pathlib import Path
src, active, old, new, base, image_sha, pkg_sha, v1, v2 = sys.argv[1:]
data = json.loads(Path(src).read_text())
assert data["active"] == active
if not new:
    assert data["pairs"] == []
else:
    pair, = data["pairs"]
    assert pair["base"] == base and pair["base_sha256"] == image_sha and pair["package_sha256"] == pkg_sha
    for side, path, version in (("before", old, v1), ("after", new, v2)):
        row = pair[side]
        assert row["path"] == path and row["version"] == version
        assert row["inode"] == (Path(path)/"session.qcow2").stat().st_ino
        uuid.UUID(row["boot_id"])
    assert pair["before"]["boot_id"] != pair["after"]["boot_id"]
PY
}
snapshot() {
    local tag=$1 version=$2 after=$3 shot prior
    prior=$(current)
    if [[ $tag == original ]]; then
        ctl resume-headless
    else
        # A broken auto-resume must never create a fresh session next to the
        # shared factory disk. A correct resume only uses the saved overlay.
        [[ -s $state/upgrades.json ]]
        TANDEM_IMAGE="$state/no-fresh-image.qcow2" ctl open-headless
    fi
    [[ $(current) == "$prior" ]]
    ctl check
    ctl info
    ctl verify-desktop | tee "$out/$tag.version"
    [[ $(cat "$out/$tag.version") == "$version" ]]
    ctl exec cat /proc/sys/kernel/random/boot_id | tee "$out/$tag.boot-id"
    grep -Exq '[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}' "$out/$tag.boot-id"
    # Both markers are created by the synthetic guest user. The pre-upgrade
    # marker must be inherited, and the later marker stays on the new disk.
    ctl exec bash -ec '
        set -o noclobber
        cd "$HOME/Documents"
        if [[ $1 == original ]]; then echo "original marker" >before-upgrade.txt; fi
        [[ $(cat before-upgrade.txt) == "original marker" ]]
        if [[ $1 == upgraded ]]; then echo "newer marker" >after-upgrade.txt; fi
        if [[ $2 == yes ]]; then
            [[ $(cat after-upgrade.txt) == "newer marker" ]]
        else
            [[ ! -e after-upgrade.txt && ! -L after-upgrade.txt ]]
        fi
        sha256sum *-upgrade.txt' -- "$tag" "$after" | tee "$out/$tag.markers"
    ctl exec bash -ec 'sha256sum Pictures/*' >"$out/$tag.samples"
    [[ $(wc -l <"$out/$tag.samples") == 3 ]]
    diff -u "$out/original.samples" "$out/$tag.samples"
    shot=$(ctl capture)
    mv -- "$shot" "$out/$tag.png"
}
shutdown_guest() {
    ctl stop
    stopped
    cp -- "$(current)/serial.log" "$out/$1.serial.log"
}

snapshot original "$old_version" no
updated=''
rejected running-stage stage-upgrade "$pkg" "$pkg_sha"
[[ $(current) == "$original" ]]
ctl exec cat /proc/sys/kernel/random/boot_id | cmp - "$out/original.boot-id"
shutdown_guest original
sha256sum "$original/session.qcow2" >"$out/original.sha256"
rejected wrong-hash stage-upgrade "$pkg" "$(printf '%064d' 0)"
stopped
history wrong-hash "$original"
sha256sum -c "$out/original.sha256"

# A valid local package with one intentional configure error. It is used
# exclusively by the stopped staging command, never by a live installation.
canary=$state/canary.deb
python3 -B - "$pkg" "$canary" <<'PY'
from pathlib import Path
import subprocess, sys, tempfile
with tempfile.TemporaryDirectory(prefix="tandem-failing-deb-") as tmp:
    subprocess.run(["dpkg-deb", "--raw-extract", sys.argv[1], tmp], check=True)
    script = Path(tmp) / "DEBIAN/postinst"
    assert not script.exists() and not script.is_symlink()
    script.write_text("#!/bin/sh\necho TANDEM_LAB_POSTINST_FAILURE >&2\nexit 41\n")
    script.chmod(0o755)
    subprocess.run(["dpkg-deb", "-Zzstd", "-z3", "--root-owner-group", "--build", tmp, sys.argv[2]], check=True)
PY
canary_sha=$(sha256sum "$canary" | cut -d' ' -f1)
rejected install-failure stage-upgrade "$canary" "$canary_sha"
stopped
history install-failure "$original"
sha256sum -c "$out/original.sha256"

ctl stage-upgrade "$pkg" "$pkg_sha" 2>&1 | tee "$out/stage.log"
stopped
updated=$(current)
[[ $updated != "$original" && ! $updated/session.qcow2 -ef $original/session.qcow2 ]]
qemu-img info -f qcow2 --output=json "$updated/session.qcow2" >"$out/staged-image.json"
python3 -B -c '
import json, sys
disk = json.load(sys.stdin)
if "backing-filename" in disk:
    assert disk["full-backing-filename"] == sys.argv[1], "Staged disk is not independent of the original session"
' "$base" <"$out/staged-image.json"
history staged "$updated"
sha256sum -c "$out/original.sha256"
snapshot upgraded "$new_version" yes
rejected running-rollback rollback
[[ $(current) == "$updated" ]]
ctl exec cat /proc/sys/kernel/random/boot_id | cmp - "$out/upgraded.boot-id"
shutdown_guest upgraded
history upgraded "$updated"
sha256sum "$updated/session.qcow2" >"$out/upgraded.sha256"

ctl rollback
history rolled-back "$original"
sha256sum -c "$out/original.sha256" "$out/upgraded.sha256"
snapshot rollback "$old_version" no
shutdown_guest rollback
diff -u "$out/original.markers" "$out/rollback.markers"
sha256sum -c "$out/upgraded.sha256"
sha256sum "$original/session.qcow2" >"$out/rollback.sha256"

ctl rollback
history rolled-forward "$updated"
sha256sum -c "$out/rollback.sha256" "$out/upgraded.sha256"
snapshot forward "$new_version" yes
shutdown_guest forward
diff -u "$out/upgraded.markers" "$out/forward.markers"
sha256sum -c "$out/rollback.sha256"
[[ $(sort -u "$out"/*.boot-id | wc -l) == 4 ]]
for disk in "$original/session.qcow2" "$updated/session.qcow2"; do
    qemu-img check -f qcow2 "$disk"
    qemu-img info -f qcow2 --output=json "$disk" >"$(dirname "$disk")/final-image.json"
done
sha256sum "$original/session.qcow2" "$updated/session.qcow2" >"$out/SHA256SUMS"
sha256sum -c "$out/SHA256SUMS" "$out/inputs.sha256"
echo 'PASS: isolated upgrade, refused live changes, failed staging, rollback and roll-forward.'
