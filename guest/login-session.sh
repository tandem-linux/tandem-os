#!/bin/bash
# SDDM owns PAM, the VT, seat and runtime directory. Only set VM options
# which the automatic test session would otherwise receive from systemd.
set -eu
(( EUID != 0 )) && [[ ${XDG_SESSION_TYPE:-} == wayland ]] || exit 1
export WLR_RENDERER=pixman WLR_NO_HARDWARE_CURSORS=1 LIBGL_ALWAYS_SOFTWARE=1
if [[ -c /dev/virtio-ports/org.tandem.login.0 ]]; then
    unset LIBGL_ALWAYS_SOFTWARE
    export WLR_RENDERER=gles2 QSG_INFO=1
fi
export QT_QPA_PLATFORM=wayland
set -a
source /etc/tandem-vm-login.conf
if [[ -f /etc/tandem-ai.env ]]; then source /etc/tandem-ai.env; fi
set +a
export TANDEM_LOGIN_VIEWER=1
unset TANDEM_VM_PAUSE
if [[ -c /dev/virtio-ports/org.tandem.pause.0 ]]; then
    export TANDEM_VM_PAUSE=1
fi
exec /usr/local/libexec/tandem-vm-session
