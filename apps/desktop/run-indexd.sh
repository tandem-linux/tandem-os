#!/bin/sh
# fd 3 stays owned by systemd across exec. No graphical session is required.
set -eu
cd "$(dirname "$0")"
base=$PWD
runtime=${TANDEM_QT_RUNTIME:-"$base/runtime"}
if [ -d "$runtime/lib" ]; then
    export LD_LIBRARY_PATH="$runtime/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    export QT_PLUGIN_PATH="$runtime/plugins"
fi
exec "$base/tandem-indexd"
