#!/bin/bash
# Only the virgl launcher attaches this dedicated display device. The same
# image also supports the standard CPU-only launcher and independent QEMU.
set -eu
# The user manager can outlive a desktop package upgrade. If its index
# worker still runs the previous executable, start the matching one before
# the new desktop connects. A normal login relies on socket activation.
if [[ ${TANDEM_INDEX_MODE:-} == service ]]; then
    pid=$(systemctl --user show tandem-indexd.service -p MainPID --value 2>/dev/null || :)
    if [[ $pid =~ ^[1-9][0-9]*$ && ! /proc/$pid/exe -ef /opt/tandem/tandem-indexd ]]; then
        systemctl --user try-restart tandem-indexd.service || echo 'Tandem VM: index worker refresh failed' >&2
    fi
fi
port=/dev/virtio-ports/org.tandem.display.0
for _ in {1..10}; do
    # SDDM has a separate, system-managed port across both seats.
    [[ -c /dev/virtio-ports/org.tandem.login.0 ]] && break
    if [[ -c $port && -w $port ]]; then
        unset LIBGL_ALWAYS_SOFTWARE
        export WLR_RENDERER=gles2 QSG_INFO=1
        echo 'Tandem VM: virgl display transport enabled'
        break
    fi
    sleep .1
done
exec /opt/tandem/session/start.sh
