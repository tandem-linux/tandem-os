#!/bin/sh
# This compositor belongs to sddm. Do not load the user's desktop config,
# notifications, input method or assistant before login.
set -eu
export WLR_RENDERER=pixman WLR_NO_HARDWARE_CURSORS=1 LIBGL_ALWAYS_SOFTWARE=1
if [ -c /dev/virtio-ports/org.tandem.login.0 ]; then
    unset LIBGL_ALWAYS_SOFTWARE
    export WLR_RENDERER=gles2
fi
exec /usr/bin/sway -c /etc/tandem-greeter.sway
