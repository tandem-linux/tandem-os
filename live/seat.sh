#!/bin/sh
set -eu
export WLR_RENDERER=pixman WLR_NO_HARDWARE_CURSORS=1 LIBGL_ALWAYS_SOFTWARE=1
case "$0" in
    */tandem-live-greeter)
        exec /usr/bin/sway -c /etc/tandem-greeter.sway ;;
    */tandem-live-session)
        [ "$(id -u)" = 1000 ] && [ "${XDG_SESSION_TYPE:-}" = wayland ] || exit 1
        export QT_QPA_PLATFORM=wayland QT_IM_MODULE=fcitx TANDEM_INDEX_MODE=embedded
        exec /opt/tandem/session/start.sh ;;
    *) exit 1 ;;
esac
