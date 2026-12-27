#!/bin/bash
# Stage uninstalled test binaries from the same signed Debian repository as the image.
set -euo pipefail
umask 022
root=/var/tmp/tandem-login-build/root
[[ $EUID == 0 && $# == 1 && $(realpath -e "$root") == "$root" ]]
case $1 in
    sftp)
        packages=(openssh-server libwrap0 libwtmpdb0)
        include=(usr/sbin/sshd usr/lib/openssh/sshd-{auth,session}
                 usr/lib/x86_64-linux-gnu/{libwrap,libwtmpdb}.so.0) ;;
    smb)
        packages=(samba smbclient)
        include=(usr/sbin/smbd usr/bin/smbclient usr/libexec/samba/samba-bgqd) ;;
    *) echo 'Usage: sudo bash tests/stage-share.sh {sftp|smb}' >&2; exit 2 ;;
esac
grep -q '^13\.' "$root/etc/debian_version"
exec 9>/var/tmp/tandem-login-build/.build.lock
flock -n 9 || { echo 'Login build in progress.' >&2; exit 2; }
work=$(mktemp -d "$root/var/tmp/qa-$1-XXXXXXXX")
trap 'cd /; rm -rf --one-file-system -- "$work"' EXIT
chroot "$root" bash -ec '
    cd "$1"
    chown _apt:root .
    shift
    apt-get -o Acquire::Retries=3 download "$@"
    chown root:root .
' bash "${work#"$root"}" "${packages[@]}"
cd "$work"
mkdir payload
for package in "${packages[@]}"; do
    files=("${package}"_*_amd64.deb)
    [[ ${#files[@]} == 1 && -f ${files[0]} && ! -L ${files[0]} ]]
    version=$(dpkg-deb -f "${files[0]}" Version)
    expected=$(chroot "$root" apt-cache show "$package=$version" | awk '/^SHA256: / {print $2}')
    [[ $expected =~ ^[0-9a-f]{64}$ ]]
    printf '%s  %s\n' "$expected" "${files[0]}" | sha256sum -c -
    dpkg-deb -x "${files[0]}" payload
done
# Do not transfer packaging scripts, service units or default server configuration.
out=$(mktemp -d "/var/tmp/tandem-qa-$1-XXXXXXXX")
tar -C payload -chf "$out/server.tar" "${include[@]}"
chmod 755 "$out"
sha256sum "$out/server.tar"
printf 'TANDEM_QA_SHARE=%s\n' "$out/server.tar"
