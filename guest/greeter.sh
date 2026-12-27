#!/bin/sh
# This compositor belongs to sddm. Do not load the user's desktop config,
# notifications, input method, display streamer or assistant before login.
set -eu
export WLR_RENDERER=pixman WLR_NO_HARDWARE_CURSORS=1 LIBGL_ALWAYS_SOFTWARE=1
exec /usr/bin/sway -c /etc/tandem-greeter.sway
