#!/bin/bash
# Only the virgl launcher attaches this dedicated display device. The same
# image also supports the standard CPU-only launcher and independent QEMU.
set -eu
port=/dev/virtio-ports/org.tandem.display.0
for _ in {1..10}; do
    if [[ -c $port && -w $port ]]; then
        unset LIBGL_ALWAYS_SOFTWARE
        export WLR_RENDERER=gles2 QSG_INFO=1
        echo 'Tandem VM: virgl display transport enabled'
        break
    fi
    sleep .1
done
exec /opt/tandem/session/start.sh
