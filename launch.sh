#!/bin/bash
# Limit privilege to resolving the build path and granting the KVM group for
# the lifetime of this process. No changes to accounts or to /dev/kvm.
set -euo pipefail
cd -- "$(dirname "$0")"
uid=$1
shift
[[ $uid =~ ^[1-9][0-9]*$ && $EUID == 0 ]] || exit 2
IFS=: read -r login _ _ gid _ home _ < <(getent passwd "$uid")
[[ $home == /* && -d $home ]] || exit 2
image=
state=${TANDEM_VM_STATE_DIR:-$home/.local/state/tandem-vm}
case $1 in
    start|smoke|task-test|pinyin-test) fresh=1 ;;
    gui|open-headless) if [[ -e $state/upgrades.json ]]; then fresh=0; else fresh=1; fi ;;
    *) fresh=0 ;;
esac
if (( fresh )); then
    image=$(realpath -e "${TANDEM_IMAGE:-/var/tmp/tandem-distro/current/tandem.qcow2}")
fi
groups=$gid
if [[ -c /dev/kvm ]]; then groups=$groups,$(stat -c %g /dev/kvm); fi
exec setpriv --reuid "$uid" --regid "$gid" --groups "$groups" --no-new-privs \
    env HOME="$home" USER="$login" LOGNAME="$login" XDG_RUNTIME_DIR="/run/user/$uid" \
    TANDEM_IMAGE="$image" bash ./vm.sh "$@"
