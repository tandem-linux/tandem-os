#!/bin/bash
# Guest only, on a fresh overlay separate from guest-share.sh. Stage Debian's
# usr/sbin/smbd and usr/bin/smbclient under $qa, plus a root:0600 isolated-boot.
set -euo pipefail
umask 077
ulimit -c 0
export LC_ALL=C PATH=/usr/sbin:/usr/bin:/sbin:/bin
qa=/run/tandem-qa-share
state=$qa/runtime
volume=$state/share
home=/home/tandem
fail() { echo "$1" >&2; exit 1; }
[[ $# == 1 && $1 =~ ^(setup|check|stop)$ ]] || fail 'Usage: guest-smb.sh setup|check|stop'
boot=$(cat /proc/sys/kernel/random/boot_id)
unit=tandem-qa-smb-$boot.service
interfaces=(/sys/class/net/*)
[[ $boot =~ ^[a-f0-9-]{36}$ && $(systemd-detect-virt --vm) =~ ^(kvm|qemu)$ &&
   -c /dev/virtio-ports/org.qemu.guest_agent.0 && ${interfaces[*]} == /sys/class/net/lo &&
   -x /opt/tandem/tandem-os && $(realpath -e "$qa") == "$qa" &&
   $(stat -c %u:%g:%a "$qa") == 0:0:755 ]] && grep -qx 'ID=debian' /etc/os-release &&
   grep -Eq '^VERSION_ID="?13"?$' /etc/os-release || fail 'Expected an isolated Debian 13 Tandem QA guest.'
uid=$(id -u tandem)
[[ $uid != 0 && $(realpath -e "$home") == "$home" && $(stat -c %u "$home") == "$uid" ]] ||
    fail 'Missing QA desktop user.'
own_state() {
    [[ -d $state && ! -L $state && $(stat -c %u:%a "$state") == 0:755 &&
       -f $state/smb-boot && ! -L $state/smb-boot && $(cat "$state/smb-boot") == "$boot" ]]
}
listeners() {
    # Include IPv6 and wildcard listeners in the check. 0x1BD is TCP 445.
    awk '$4=="0A" && $2 ~ /:01BD$/ {print $2}' /proc/net/tcp*
}
if [[ $1 == check && $EUID != 0 ]]; then
    [[ $EUID == "$uid" && ${XDG_RUNTIME_DIR:-} == /run/user/"$uid" && -S $XDG_RUNTIME_DIR/bus ]] &&
        own_state && systemctl is-active --quiet "$unit" && [[ $(listeners) == 0100007F:01BD ]] ||
        fail 'Run check in the disposable desktop session after setup.'
    # The guest may mount /run noexec. Keep the staged client and all of
    # its config/cache files in a fresh, private temporary home.
    scratch=$(mktemp -d "$home/.tandem-qa-smb-XXXXXXXX")
    trap 'rm -rf --one-file-system -- "$scratch"' EXIT
    cd "$scratch"
    install -m700 "$qa/usr/bin/smbclient" ./smbclient
    cat >client.conf <<EOF
[global]
client min protocol = SMB2_02
name resolve order = host
private dir = $scratch
cache directory = $scratch
lock directory = $scratch
state directory = $scratch
EOF
    name=probe-${scratch##*-}.txt
    env -i PATH="$PATH" HOME="$scratch" USER=tandem LOGNAME=tandem LC_ALL=C timeout 15 \
        ./smbclient //127.0.0.1/tandem -I 127.0.0.1 -p 445 -s "$scratch/client.conf" \
        --use-kerberos=off -N -U '%' \
        -c "get README.TXT read; cd Upload; put read $name; get $name copy; del $name"
    cmp read "$volume/README.TXT"
    cmp read copy
    echo 'PASS anonymous SMB read, upload and round trip without a GVFS mount'
    exit
fi
[[ $EUID == 0 && -f $qa/isolated-boot && ! -L $qa/isolated-boot &&
   $(stat -c %u:%g:%a "$qa/isolated-boot") == 0:0:600 &&
   $(cat "$qa/isolated-boot") == "$boot" ]] || fail 'Missing root confirmation for this disposable boot.'
if [[ $1 == check ]]; then
    cd "$home"
    exec runuser -u tandem -- env XDG_RUNTIME_DIR="/run/user/$uid" \
        DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$uid/bus" bash "$qa/guest-smb.sh" check
fi
cleanup() {
    if [[ $(systemctl show "$unit" -p LoadState --value) != not-found ]]; then
        systemctl stop "$unit"
    fi
    rm -rf --one-file-system -- "$state"
}
if [[ $1 == stop ]]; then
    [[ -e $state ]] || exit 0
    own_state || fail 'Unexpected QA SMB state.'
    cleanup
    exit
fi
[[ ! -e $state && ! -L $state && -z $(listeners) &&
   $(systemctl show "$unit" -p LoadState --value) == not-found ]] || fail 'Existing state or SMB listener.'
for exe in "$qa/usr/sbin/smbd" "$qa/usr/bin/smbclient"; do
    [[ -f $exe && $(realpath -e "$exe") == "$exe" && $(stat -c %u "$exe") == 0 ]] ||
        fail "Missing QA executable: $exe"
done
for id in 60437 tdshare; do
    if getent passwd "$id" >/dev/null || getent group "$id" >/dev/null; then fail 'QA identity in use.'; fi
done
mkdir -m755 "$state"
trap cleanup EXIT
install -m644 "$qa/isolated-boot" "$state/smb-boot"
install -d -m755 "$volume" "$state"/{locks,pid,cache,db}
install -d -m700 "$state"/{private,rpc}
install -d -m700 -o 60437 -g 60437 "$volume/Upload"
echo 'Tandem QA loopback SMB' >"$volume/README.TXT"

# Private service-only identities. No guest users, passdb or system Samba
# configuration are created or changed outside the temporary fixture.
printf '%s\n' 'root:x:0:0:root:/root:/bin/sh' 'tdshare:x:60437:60437:QA:/:/usr/sbin/nologin' >"$state/passwd"
printf '%s\n' root:x:0: tdshare:x:60437: >"$state/group"
printf '%s\n' 'root:!:::::::' 'tdshare:!:::::::' >"$state/shadow"
chmod 644 "$state/passwd" "$state/group" "$volume/README.TXT"
cat >"$state/server.conf" <<EOF
[global]
server role = standalone server
netbios name = TDQA
interfaces = 127.0.0.1
bind interfaces only = yes
hosts allow = 127.0.0.1
hosts deny = ALL
smb ports = 445
server min protocol = SMB2_02
disable netbios = yes
name resolve order = host
load printers = no
printing = bsd
printcap name = /dev/null
disable spoolss = yes
usershare max shares = 0
pid directory = $state/pid
lock directory = $state/locks
private dir = $state/private
cache directory = $state/cache
state directory = $state/db
ncalrpc dir = $state/rpc
passdb backend = tdbsam:$state/private/passdb.tdb
guest account = tdshare
map to guest = Bad User
[tandem]
path = $volume
guest ok = yes
guest only = yes
browseable = no
read only = no
follow symlinks = no
wide links = no
EOF
mounts="$state/passwd:/etc/passwd $state/group:/etc/group $state/shadow:/etc/shadow"
executable=$qa/usr
if [[ -d $qa/usr/libexec/samba ]]; then
    mounts+=" $qa/usr/libexec/samba:/usr/libexec/samba"
    executable+=" /usr/libexec/samba"
fi
systemd-run --quiet --collect --unit="$unit" --service-type=exec \
    -p "BindReadOnlyPaths=$mounts" -p "ExecPaths=$executable" \
    -p ProtectHome=yes -p PrivateTmp=yes -p ProtectSystem=strict -p "ReadWritePaths=$state" \
    -p RuntimeMaxSec=1800 -p IPAddressDeny=any -p IPAddressAllow=127.0.0.1/32 \
    "$qa/usr/sbin/smbd" --foreground --no-process-group --debug-stdout --configfile="$state/server.conf"
for _ in {1..60}; do
    if systemctl is-active --quiet "$unit" && [[ $(listeners) == 0100007F:01BD ]]; then
        trap - EXIT
        echo 'Ready: smb://127.0.0.1/tandem  README.TXT  Upload/'
        exit 0
    fi
    sleep .1
done
journalctl -u "$unit" -n 15 --no-pager >&2
fail 'QA SMB service did not bind exclusively to loopback.'
