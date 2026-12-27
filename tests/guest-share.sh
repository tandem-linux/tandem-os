#!/bin/bash
# Guest only. Stage the Debian server files under /run/tandem-qa-share/usr
# and this boot's ID in isolated-boot (root:0600) on a disposable overlay.
set -euo pipefail
umask 077
ulimit -c 0
export LC_ALL=C PATH=/usr/sbin:/usr/bin:/sbin:/bin
qa=/run/tandem-qa-share
state=$qa/runtime
client=$state/client
volume=$state/share
home=/home/tandem
fail() { echo "$1" >&2; exit 1; }
[[ $# == 1 && $1 =~ ^(setup|check|stop)$ ]] || fail 'Usage: guest-share.sh setup|check|stop'
boot=$(cat /proc/sys/kernel/random/boot_id)
unit=tandem-qa-share-$boot.service
interfaces=(/sys/class/net/*)
[[ $boot =~ ^[a-f0-9-]{36}$ && $(systemd-detect-virt --vm) =~ ^(kvm|qemu)$ &&
   -c /dev/virtio-ports/org.qemu.guest_agent.0 && ${interfaces[*]} == /sys/class/net/lo &&
   -x /opt/tandem/tandem-os && $(realpath -e "$qa") == "$qa" &&
   $(stat -c %u:%g:%a "$qa") == 0:0:755 ]] && grep -qx 'ID=debian' /etc/os-release &&
   grep -Eq '^VERSION_ID="?13"?$' /etc/os-release || fail 'Expected an isolated Debian 13 Tandem QA guest.'
uid=$(id -u tandem)
[[ $uid != 0 && $(realpath -e "$home") == "$home" && $(stat -c %u "$home") == "$uid" ]] ||
    fail 'Missing QA desktop user.'
if [[ $1 == check && $EUID != 0 ]]; then
    [[ $EUID == "$uid" && -d $state && ! -L $state && $(stat -c %u:%a "$state") == 0:755 &&
       $(cat "$state/boot") == "$boot" && $(readlink "$home/.ssh") == "$client" &&
       ${XDG_RUNTIME_DIR:-} == /run/user/"$uid" && -S $XDG_RUNTIME_DIR/bus ]] ||
        fail 'Run check in the QA desktop session after setup.'
    systemctl is-active --quiet "$unit"
    scratch=$(mktemp -d "$XDG_RUNTIME_DIR/td-share-XXXXXXXX")
    trap 'rm -f -- "$scratch/read" "$scratch/copy"; rmdir "$scratch"' EXIT
    cd "$scratch"
    timeout 15 sftp -q -F "$client/config" -P 22222 -b - tdshare@127.0.0.1 <<EOF
get /README.TXT read
put read /Upload/${scratch##*/}
get /Upload/${scratch##*/} copy
rm /Upload/${scratch##*/}
EOF
    cmp read "$volume/README.TXT"
    cmp read copy
    echo 'PASS tandem login session SFTP read, upload, round trip and cleanup'
    exit
fi
[[ $EUID == 0 && -f $qa/isolated-boot && ! -L $qa/isolated-boot &&
   $(stat -c %u:%g:%a "$qa/isolated-boot") == 0:0:600 &&
   $(cat "$qa/isolated-boot") == "$boot" ]] || fail 'Missing root confirmation for this disposable boot.'
if [[ $1 == check ]]; then
    cd "$home"
    exec runuser -u tandem -- env XDG_RUNTIME_DIR="/run/user/$uid" \
        DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$uid/bus" bash "$qa/guest-share.sh" check
fi

cleanup() {
    if [[ $(systemctl show "$unit" -p LoadState --value) != not-found ]]; then
        systemctl stop "$unit"
    fi
    if [[ -L $home/.ssh && $(readlink "$home/.ssh") == "$client" ]]; then
        runuser -u tandem -- unlink "$home/.ssh"
    fi
    rm -rf --one-file-system -- "$state"
}
if [[ $1 == stop ]]; then
    [[ -e $state ]] || exit 0
    [[ ! -L $state && $(stat -c %u:%a "$state") == 0:755 && $(cat "$state/boot") == "$boot" ]] ||
        fail 'Unexpected QA service state.'
    cleanup
    exit
fi
[[ ! -e $state && ! -L $state && ! -e $home/.ssh && ! -L $home/.ssh &&
   $(systemctl show "$unit" -p LoadState --value) == not-found ]] || fail 'Refusing to replace existing state.'
if grep -Eq ' [[:xdigit:]]+:56CE [^ ]+ 0A ' /proc/net/tcp; then fail 'QA listener port already in use.'; fi
for exe in "$qa/usr/sbin/sshd" "$qa/usr/lib/openssh/"sshd-{session,auth}; do
    [[ -f $exe && $(realpath -e "$exe") == "$exe" && $(stat -c %u "$exe") == 0 ]] ||
        fail "Missing QA executable: $exe"
done
for id in 60436 60437 tdshare; do
    if getent passwd "$id" >/dev/null || getent group "$id" >/dev/null; then fail 'QA identity in use.'; fi
done
mkdir -m755 "$state"
trap cleanup EXIT
install -m644 "$qa/isolated-boot" "$state/boot"
install -d -m755 "$client" "$volume" "$state/privsep"
install -d -m700 -o 60437 -g 60437 "$volume/Upload"
echo 'Tandem QA loopback SFTP' >"$volume/README.TXT"

# These accounts, the privsep directory and the helper executables are visible
# only inside this transient service. No guest accounts or SSH units are edited.
cat >"$state/passwd" <<'EOF'
root:x:0:0:root:/root:/bin/sh
sshd:x:60436:60436:privsep:/run/sshd:/usr/sbin/nologin
tdshare:x:60437:60437:QA share:/:/bin/sh
EOF
printf '%s\n' root:x:0: sshd:x:60436: tdshare:x:60437: >"$state/group"
printf '%s\n' 'root:!:::::::' 'sshd:!:::::::' 'tdshare:NP:::::::' >"$state/shadow"
ssh-keygen -q -t ed25519 -N '' -f "$state/host"
ssh-keygen -q -t ed25519 -N '' -f "$client/id_ed25519"
chown "$uid" "$client/id_ed25519"
printf '[127.0.0.1]:22222 ' >"$client/known_hosts"
cat "$state/host.pub" >>"$client/known_hosts"
cat >"$client/config" <<EOF
Host 127.0.0.1
    IdentityFile $client/id_ed25519
    IdentitiesOnly yes
    IdentityAgent none
    BatchMode yes
    StrictHostKeyChecking yes
    GlobalKnownHostsFile /dev/null
    UserKnownHostsFile $client/known_hosts
    UpdateHostKeys no
EOF
chmod 644 "$state/passwd" "$state/group" "$client/config" "$client/known_hosts" \
    "$client/id_ed25519.pub" "$volume/README.TXT"
cat >"$state/config" <<EOF
AddressFamily inet
ListenAddress 127.0.0.1:22222
HostKey $state/host
PidFile none
AllowUsers tdshare@127.0.0.1
PermitRootLogin no
UsePAM no
PasswordAuthentication no
KbdInteractiveAuthentication no
AuthenticationMethods publickey
AuthorizedKeysFile $client/id_ed25519.pub
DisableForwarding yes
PermitTTY no
PermitUserRC no
ChrootDirectory $volume
Subsystem sftp internal-sftp
ForceCommand internal-sftp -d /
EOF
runuser -u tandem -- ln -sT "$client" "$home/.ssh"
mounts="$state/passwd:/etc/passwd $state/group:/etc/group $state/shadow:/etc/shadow"
mounts+=" $state/privsep:/run/sshd $qa/usr/lib/openssh:/usr/lib/openssh"
systemd-run --quiet --collect --unit="$unit" --service-type=exec \
    -p "BindReadOnlyPaths=$mounts" \
    -p "ExecPaths=$qa/usr /usr/lib/openssh" -p ProtectHome=yes -p RuntimeMaxSec=1800 \
    -p IPAddressDeny=any -p IPAddressAllow=127.0.0.1/32 \
    --setenv="LD_LIBRARY_PATH=$qa/usr/lib/x86_64-linux-gnu" "$qa/usr/sbin/sshd" -D -e -f "$state/config"
for _ in {1..40}; do
    if systemctl is-active --quiet "$unit" && grep -Eq ' 0100007F:56CE [^ ]+ 0A ' /proc/net/tcp; then
        trap - EXIT
        echo 'Ready: sftp://tdshare@127.0.0.1:22222/  README.TXT  Upload/'
        exit 0
    fi
    sleep .1
done
journalctl -u "$unit" -n 10 --no-pager >&2
fail 'QA SFTP service did not bind the loopback listener.'
