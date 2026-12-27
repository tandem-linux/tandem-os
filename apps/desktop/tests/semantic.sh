#!/bin/sh
set -eu
cd "$(dirname -- "$0")/.."
tmp=$(mktemp -d "${TMPDIR:-/tmp}/tandem-test-XXXXXXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
python3 -B tests/semantic-graphs.py "$tmp"
export TANDEM_SEMANTIC_DIR="$tmp"
export TANDEM_SEMANTIC_WORKER="$tmp/semantic-worker"
../../workers/semantic/semantic-build.sh "$TANDEM_SEMANTIC_WORKER"
if pkg-config --exists Qt5Gui; then
    set -- $(pkg-config --cflags --libs Qt5Gui)
else
    base=${QT_BASE_INCLUDE:?Install qtbase5-dev}
    set -- -I"$base" -I"$base/QtCore" -I"$base/QtGui" -l:libQt5Gui.so.5 -l:libQt5Core.so.5
fi
"${CXX:-c++}" -std=c++17 -O2 -Wall -Wextra -fPIC -I. -I../../services/indexd tests/semantic-test.cpp \
    -o "$tmp/semantic-test" "$@"
"$tmp/semantic-test"
python3 -B tests/semantic-resources.py "$TANDEM_SEMANTIC_WORKER" "$tmp"
