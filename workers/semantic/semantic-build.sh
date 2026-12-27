#!/bin/sh
# Optional helper only. The desktop itself does not link against ONNX Runtime.
set -eu
src=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
output=${1:-"$src/semantic-worker"}
inc=${ORT_INCLUDE:-/usr/include/onnxruntime}
[ -r "$inc/onnxruntime_cxx_api.h" ] || { echo "Missing libonnxruntime-dev" >&2; exit 1; }
if pkg-config --exists Qt5Core; then
    set -- $(pkg-config --cflags --libs Qt5Core)
else
    base=${QT_BASE_INCLUDE:?Install qtbase5-dev}
    set -- -I"$base" -I"$base/QtCore" -l:libQt5Core.so.5
fi
"${CXX:-c++}" -std=c++17 -DQT_NO_KEYWORDS -O2 -fPIC -Wall -Wextra -I"$inc" \
    "$src/semantic-worker.cpp" -o "$output" "$@" "${ORT_LIB:--l:libonnxruntime.so.1.21}"
