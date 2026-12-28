#!/bin/bash
# Compare a release with a fresh package made from the same trusted inputs.
# Example: SOURCE_DATE_EPOCH=$(git log -1 --format=%ct) scripts/check-reproducible.sh DIST --system-qt NOTICES
set -euo pipefail
[[ ( $# == 2 || $# == 3 ) && $2 == --system-qt ]] ||
    { echo 'usage: check-reproducible.sh RELEASE_DIR --system-qt [AGENT_NOTICES]' >&2;exit 2; }
: "${SOURCE_DATE_EPOCH:?provide the original release SOURCE_DATE_EPOCH}"
[[ $SOURCE_DATE_EPOCH =~ ^(0|[1-9][0-9]{0,9})$ ]] || { echo 'Invalid SOURCE_DATE_EPOCH' >&2;exit 2; }
release=$(realpath -e -- "$1")
[[ -d "$release" && "$release" != / ]] || exit 2
here=$(cd -- "$(dirname -- "$0")" && pwd -P)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
args=(--system-qt)
if [[ $# == 3 ]]; then
    notices=$(realpath -e -- "$3")
    [[ -d "$notices" && "$notices" != / && "$tmp/" != "$notices/"* ]] || exit 2
    cp -a -- "$notices" "$tmp/notices"
    find "$tmp/notices" -exec touch -h -d @946684800 {} +
    args+=("$tmp/notices")
fi
umask 077
TZ=Pacific/Auckland "$here/package.sh" "$tmp/new" "${args[@]}"
for suffix in deb tar.gz;do
    batch=("$tmp/new/"*."$suffix")
    [[ ${#batch[@]} == 1 && -f ${batch[0]} ]] || exit 1
    artifact=${batch[0]##*/}
    cmp "$release/$artifact" "${batch[0]}"
    (cd "$release";sha256sum "$artifact")
done
echo 'PASS identical system Qt 6 archives and Debian packages under different paths, time zone and umask'
