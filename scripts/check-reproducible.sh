#!/bin/bash
# Compare a release with a fresh package made from the same trusted inputs.
# Example: SOURCE_DATE_EPOCH=$(git log -1 --format=%ct) scripts/check-reproducible.sh DIST QT NOTICES
set -euo pipefail
(( $# == 3 )) || { echo 'usage: check-reproducible.sh RELEASE_DIR QT_RUNTIME AGENT_NOTICES' >&2;exit 2; }
: "${SOURCE_DATE_EPOCH:?provide the original release SOURCE_DATE_EPOCH}"
[[ $SOURCE_DATE_EPOCH =~ ^(0|[1-9][0-9]{0,9})$ ]] || { echo 'Invalid SOURCE_DATE_EPOCH' >&2;exit 2; }
release=$(realpath -e -- "$1")
runtime=$(realpath -e -- "$2")
notices=$(realpath -e -- "$3")
for path in "$release" "$runtime" "$notices";do
    [[ -d "$path" && "$path" != / ]] || { echo 'Expected three non-root directories' >&2;exit 2; }
done
here=$(cd -- "$(dirname -- "$0")" && pwd -P)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
[[ "$tmp/" != "$runtime/"* && "$tmp/" != "$notices/"* ]] || exit 2
# Do not change any metadata of the original dependencies.
cp -a -- "$runtime" "$tmp/qt"
cp -a -- "$notices" "$tmp/notices"
find "$tmp/qt" "$tmp/notices" -exec touch -h -d @946684800 {} +
umask 077
TZ=Pacific/Auckland "$here/package.sh" "$tmp/new" "$tmp/qt" "$tmp/notices"
for suffix in deb tar.gz;do
    batch=("$tmp/new/"*."$suffix")
    [[ ${#batch[@]} == 1 && -f ${batch[0]} ]] || exit 1
    artifact=${batch[0]##*/}
    cmp "$release/$artifact" "${batch[0]}"
    (cd "$release";sha256sum "$artifact")
done
echo 'PASS identical Debian and portable packages after varying paths, dependency timestamps and umask'
