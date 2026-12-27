#!/bin/sh
# Usage: sh install.sh /path/to/staging-root
# Explicitly passing / installs a new theme only. Never select or rebuild here.
set -eu
cd "$(dirname "$0")"
if [ "$#" -ne 1 ] || [ -z "$1" ]; then
    printf '%s\n' 'Provide an absolute staging root. Use / only for an explicit system installation.' >&2
    exit 2
fi
case "$1" in /*) ;; *) echo 'Expected an absolute path' >&2; exit 2 ;; esac
parent="${1%/}/usr/share/plymouth/themes"
dest="$parent/tandem"
if [ -e "$dest" ] || [ -L "$dest" ]; then
    echo "Refusing to replace an existing theme at $dest" >&2
    exit 1
fi
for file in tandem.script tandem.plymouth stroke.png lock.png dot.png track.png fill.png; do
    test -s "tandem/$file"
done
umask 022
mkdir -p "$parent"
mkdir "$dest"
for file in tandem.script tandem.plymouth stroke.png lock.png dot.png track.png fill.png; do
    install -m 0644 "tandem/$file" "$dest/$file"
done
printf 'Installed theme files in %s. Selection and initramfs are unchanged.\n' "$dest"
