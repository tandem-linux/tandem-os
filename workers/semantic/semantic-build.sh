#!/bin/sh
# Optional helper only. The desktop itself does not link against ONNX Runtime.
set -eu
src=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
output=${1:-"$src/semantic-worker"}
inc=${ORT_INCLUDE:-/usr/include/onnxruntime}
[ -r "$inc/onnxruntime_cxx_api.h" ] || { echo "Missing libonnxruntime-dev" >&2; exit 1; }
if pkg-config --exists Qt6Core; then
    set -- $(pkg-config --cflags --libs Qt6Core)
else
    base=${QT_BASE_INCLUDE:?Install qt6-base-dev}
    set -- -I"$base" -I"$base/QtCore" -l:libQt6Core.so.6
fi
"${CXX:-c++}" -std=c++17 -DQT_NO_KEYWORDS -O2 -fPIC -Wall -Wextra -I"$inc" \
    "$src/semantic-worker.cpp" -o "$output" "$@" "${ORT_LIB:--l:libonnxruntime.so.1.21}"
