# Shared by prepare.sh and build.sh. Only trusted, disposable build roots
# are supported. Never pass a running system, user profile or guest disk.
set -euo pipefail
umask 022
here=$(cd -- "$(dirname "$0")" && pwd -P)
fail(){ echo "Tandem Live: $*" >&2; exit 1; }

clean_root(){
    [[ $EUID == 0 && $1 == /* && $1 != / && -d $1 && ! -L $1 &&
       -f $1/etc/debian_version && -x $1/usr/bin/dpkg && ! -e $1/opt/tandem &&
       ! -e $1/opt/tandem-ai && ! -e $1/etc/tandem-ai.env ]] || fail 'Expected a fresh Debian build root.'
    grep -q '^13\.' "$1/etc/debian_version" || fail 'Expected Debian 13.'
    awk -F: '$3>=1000 && $3<60000 {exit 1}' "$1/etc/passwd" || fail 'Unexpected local user.'
    if findmnt -rn -o TARGET | awk -v prefix="$1/" 'index($0,prefix)==1 {seen=1} END{exit !seen}'; then
        fail 'Unmount all nested filesystems first.'
    fi
}

# Bind no host directories, accounts, logs or devices into the guest.
# Only the explicitly requested package acquisition can use networking.
inside(){
    local -a flags=(--mount --propagation private --pid --fork)
    if [[ $1 == --online ]]; then shift; else flags+=(--net); fi
    unshare "${flags[@]}" bash -eu -c '
        root=$1; shift
        mount -t proc proc "$root/proc"
        mount -t sysfs -o ro sysfs "$root/sys"
        mount -t devpts -o newinstance,ptmxmode=0666 devpts "$root/dev/pts"
        exec chroot "$root" /usr/bin/env -i LANG=C.UTF-8 HOME=/root \
            PATH=/usr/sbin:/usr/bin:/sbin:/bin DEBIAN_FRONTEND=noninteractive "$@"
    ' -- "$root" "$@"
}
