#!/bin/bash
# Non-destructive parallel SDDM installer for host 174 validation.
# Leaves existing /usr/local/share/wayland-sessions/tandem.desktop and
# /etc/tandem/sway.conf 100% untouched so you can switch back at any login.
set -euo pipefail

(( EUID == 0 )) || { echo "Run with sudo: sudo bash $0 [DEB_PATH]" >&2; exit 1; }

HERE=$(cd -- "$(dirname "$0")" && pwd -P)
SHELL_ROOT=$(cd -- "$HERE/.." && pwd -P)

if [[ $# -ge 1 && -f $1 ]]; then
    dpkg -i "$1"
else
    COMP_BIN="${TANDEM_COMPOSITOR_BIN:-$HOME/workspace/cosmic-comp/target/release/cosmic-comp}"
    [[ -x $COMP_BIN ]] || COMP_BIN="$HOME/workspace/cosmic-comp/target/debug/cosmic-comp"
    SHELL_BIN="${TANDEM_SHELL_BIN:-$SHELL_ROOT/target/release/tandem-shell}"
    [[ -x $SHELL_BIN ]] || SHELL_BIN="$SHELL_ROOT/target/debug/tandem-shell"
    [[ -x $COMP_BIN ]] || { echo "Missing tandem-compositor binary: $COMP_BIN" >&2; exit 1; }
    [[ -x $SHELL_BIN ]] || { echo "Missing tandem-shell binary: $SHELL_BIN" >&2; exit 1; }

    install -m 0755 "$COMP_BIN" /usr/local/bin/tandem-compositor
    install -m 0755 "$SHELL_BIN" /usr/local/bin/tandem-shell
    install -m 0755 "$SHELL_ROOT/session/tandem-next-session" /usr/local/libexec/tandem-next-session
    install -m 0755 "$SHELL_ROOT/session/tandem-next-bootstrap" /usr/local/libexec/tandem-next-bootstrap
    install -m 0644 "$SHELL_ROOT/session/tandem-next.desktop" /usr/local/share/wayland-sessions/tandem-next.desktop
fi

echo "Installed parallel SDDM session: /usr/local/share/wayland-sessions/tandem-next.desktop"
echo "Existing session untouched:      /usr/local/share/wayland-sessions/tandem.desktop"
echo "Log out and choose 'TandemOS (Native Wayland Liquid Glass)' in SDDM to test."
