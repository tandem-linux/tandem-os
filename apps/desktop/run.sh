#!/bin/sh
# Start tandem in the current desktop session. Explicit Qt platform/backend
# settings (e.g. QT_QUICK_BACKEND=software) override platform detection.
set -eu
app_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
binary="$app_dir/tandem-os"
if [ ! -x "$binary" ]; then
    echo "Missing executable: $binary. Build it with ./build.sh or unpack the Linux application." >&2
    exit 1
fi

runtime=${TANDEM_QT_RUNTIME:-}
if [ -z "$runtime" ] && [ -d "$app_dir/runtime" ]; then runtime="$app_dir/runtime"; fi
if [ -n "$runtime" ]; then
    for part in lib plugins qml; do
        if [ ! -d "$runtime/$part" ]; then
            echo "Incomplete Qt 5 runtime: $runtime/$part is missing." >&2
            exit 1
        fi
    done
    export LD_LIBRARY_PATH="$runtime/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    export QT_PLUGIN_PATH="$runtime/plugins${QT_PLUGIN_PATH:+:$QT_PLUGIN_PATH}"
    export QML2_IMPORT_PATH="$runtime/qml${QML2_IMPORT_PATH:+:$QML2_IMPORT_PATH}"
fi

if [ -z "${QT_QPA_PLATFORM:-}" ]; then
    socket_name=${WAYLAND_DISPLAY:-wayland-0}
    case "$socket_name" in /*) socket_path=$socket_name;; *) socket_path="${XDG_RUNTIME_DIR:-}/$socket_name";; esac
    if [ -n "${WAYLAND_SOCKET:-}" ] || [ -S "$socket_path" ]; then
        export QT_QPA_PLATFORM=wayland
    else
        echo "No active Wayland display. Start tandem from a Wayland session." >&2
        exit 1
    fi
fi
# Allow Qt's non-windowed test backends, never a fallback to XWayland.
case "$QT_QPA_PLATFORM" in
    wayland|wayland-egl|offscreen|minimal) ;;
    *) echo "Use the Wayland Qt platform for tandem." >&2;exit 1 ;;
esac
for arg in "$@";do
    case "$arg" in
        -platform|--platform|-platform=*|--platform=*)
            echo "Select Wayland using QT_QPA_PLATFORM." >&2;exit 1 ;;
    esac
done
exec "$binary" "$@"
