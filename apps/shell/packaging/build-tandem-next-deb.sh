#!/bin/bash
# Build a clean Debian 13 .deb package for the standalone native Rust Wayland
# TandemOS desktop environment (tandem-compositor + tandem-shell, zero Sway).
#
# Usage:
#   build-tandem-next-deb.sh OUTPUT_DIR [--compositor-bin PATH] [--shell-bin PATH] [--replace-default]
set -euo pipefail

fail() { printf 'build-tandem-next-deb: %s\n' "$*" >&2; exit 1; }
[[ $# -ge 1 ]] || fail 'Usage: build-tandem-next-deb.sh OUTPUT_DIR [--compositor-bin PATH] [--shell-bin PATH] [--replace-default]'

OUT_DIR=$(realpath -m -s -- "$1")
shift

HERE=$(cd -- "$(dirname "$0")" && pwd -P)
SHELL_ROOT=$(cd -- "$HERE/.." && pwd -P)
COMP_BIN=""
SHELL_BIN=""
LOCK_BIN=""
REPLACE_DEFAULT=0
PKG_VERSION=${TANDEM_NEXT_VERSION:-5.0.0~next1}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --compositor-bin) COMP_BIN=$(realpath -e -- "$2"); shift 2 ;;
        --shell-bin) SHELL_BIN=$(realpath -e -- "$2"); shift 2 ;;
        --lock-bin) LOCK_BIN=$(realpath -e -- "$2"); shift 2 ;;
        --replace-default) REPLACE_DEFAULT=1; shift ;;
        *) fail "Unknown option: $1" ;;
    esac
done

export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_PROFILE_RELEASE_LTO=${CARGO_PROFILE_RELEASE_LTO:-thin}
if [[ -d "$HOME/.local/dev-sysroot/usr/lib/x86_64-linux-gnu/pkgconfig" ]]; then
    export PKG_CONFIG_PATH="$HOME/.local/dev-sysroot/usr/lib/x86_64-linux-gnu/pkgconfig:${PKG_CONFIG_PATH:-}"
    export LIBRARY_PATH="$HOME/.local/dev-sysroot/usr/lib/x86_64-linux-gnu:${LIBRARY_PATH:-}"
fi

if [[ -z $COMP_BIN ]]; then
    if [[ -n ${TANDEM_COMPOSITOR_SRC:-} ]]; then
        COMP_DIR=$TANDEM_COMPOSITOR_SRC
    elif [[ -f "$HOME/workspace/tandem-compositor/Cargo.toml" ]]; then
        COMP_DIR="$HOME/workspace/tandem-compositor"
    elif [[ -f "$HOME/workspace/cosmic-comp/Cargo.toml" ]]; then
        COMP_DIR="$HOME/workspace/cosmic-comp"
    else
        COMP_DIR="$SHELL_ROOT/target/tandem-compositor-src"
        if [[ ! -f "$COMP_DIR/Cargo.toml" ]]; then
            echo "==> Cloning tandem-linux/tandem-compositor..."
            git clone --depth=1 https://github.com/tandem-linux/tandem-compositor.git "$COMP_DIR"
        fi
    fi
    [[ -f $COMP_DIR/Cargo.toml ]] || fail "Missing tandem-compositor source at $COMP_DIR"
    echo "==> Building tandem-compositor (release)..."
    (cd "$COMP_DIR" && cargo build --release)
    COMP_BIN="$COMP_DIR/target/release/cosmic-comp"
fi

if [[ -z $SHELL_BIN ]]; then
    echo "==> Building tandem-shell (release)..."
    (cd "$SHELL_ROOT" && cargo build --release -p tandem-shell)
    SHELL_BIN="$SHELL_ROOT/target/release/tandem-shell"
fi

if [[ -z $LOCK_BIN && -x "$SHELL_ROOT/target/release/tandem-next-lock" ]]; then
    LOCK_BIN="$SHELL_ROOT/target/release/tandem-next-lock"
fi

[[ -x $COMP_BIN ]] || fail "Missing compositor executable: $COMP_BIN"
[[ -x $SHELL_BIN ]] || fail "Missing shell executable: $SHELL_BIN"

TMP=$(mktemp -d /tmp/tandem-next-deb.XXXXXX)
trap 'rm -rf -- "$TMP"' EXIT

PKG_NAME=tandem-desktop-next
DESKTOP_FILE=tandem-next.desktop
if (( REPLACE_DEFAULT )); then
    PKG_NAME=tandem-desktop
    DESKTOP_FILE=tandem.desktop
fi

STAGE="$TMP/pkg"
install -d "$STAGE/DEBIAN" \
    "$STAGE/etc/sddm.conf.d" \
    "$STAGE/usr/local/bin" \
    "$STAGE/usr/local/libexec" \
    "$STAGE/usr/local/share/wayland-sessions" \
    "$STAGE/usr/share/sddm/themes/tandem-glass/wallpapers" \
    "$STAGE/usr/share/xdg-desktop-portal" \
    "$STAGE/usr/share/tandem-desktop/protocols"

install -m 0755 "$COMP_BIN" "$STAGE/usr/local/bin/tandem-compositor"
install -m 0755 "$SHELL_BIN" "$STAGE/usr/local/bin/tandem-shell"
if [[ -n $LOCK_BIN && -x $LOCK_BIN ]]; then
    install -m 0755 "$LOCK_BIN" "$STAGE/usr/local/bin/tandem-next-lock"
fi
install -m 0755 "$SHELL_ROOT/session/tandem-next-session" "$STAGE/usr/local/libexec/tandem-next-session"
install -m 0755 "$SHELL_ROOT/session/tandem-next-bootstrap" "$STAGE/usr/local/libexec/tandem-next-bootstrap"
install -m 0755 "$SHELL_ROOT/session/tandem-next-lock" "$STAGE/usr/local/libexec/tandem-next-lock"
install -m 0644 "$SHELL_ROOT/session/tandem-next.desktop" "$STAGE/usr/local/share/wayland-sessions/$DESKTOP_FILE"
install -m 0644 "$SHELL_ROOT/session/sddm-theme/Main.qml" "$STAGE/usr/share/sddm/themes/tandem-glass/Main.qml"
install -m 0644 "$SHELL_ROOT/session/sddm-theme/metadata.desktop" "$STAGE/usr/share/sddm/themes/tandem-glass/metadata.desktop"
install -m 0644 "$SHELL_ROOT/session/sddm-theme/theme.conf" "$STAGE/usr/share/sddm/themes/tandem-glass/theme.conf"
install -m 0644 "$SHELL_ROOT/assets/wallpapers/"*.jpg "$STAGE/usr/share/sddm/themes/tandem-glass/wallpapers/"
cat >"$STAGE/etc/sddm.conf.d/20-tandem-next-theme.conf" <<'EOF'
[Theme]
Current=tandem-glass
EnableAvatars=false
EOF
install -m 0644 "$SHELL_ROOT/session/tandem-portals.conf" "$STAGE/usr/share/xdg-desktop-portal/tandem-portals.conf"
install -m 0644 "$SHELL_ROOT/protocols/tandem-glass-v1.xml" "$STAGE/usr/share/tandem-desktop/protocols/tandem-glass-v1.xml"

if (( REPLACE_DEFAULT )); then
    sed -i 's/^Name=.*/Name=TandemOS/' "$STAGE/usr/local/share/wayland-sessions/$DESKTOP_FILE"
fi

INSTALLED_KB=$(du -sk "$STAGE" | awk '{print $1}')
cat >"$STAGE/DEBIAN/control" <<EOF
Package: ${PKG_NAME}
Version: ${PKG_VERSION}
Section: x11
Priority: optional
Architecture: amd64
Installed-Size: ${INSTALLED_KB}
Depends: libc6, libwayland-server0, libwayland-client0, libgbm1, libinput10, libseat1, libdisplay-info2, libpixman-1-0, libxkbcommon0, libudev1, libglib2.0-0t64 | libglib2.0-0, libfontconfig1, libvulkan1, xwayland, dbus-user-session, wl-clipboard
Recommends: fcitx5, gnome-keyring, xdg-desktop-portal, xdg-desktop-portal-gtk, swayidle, swaylock, network-manager, bluez, pipewire-pulse, qml6-module-qtquick-effects
Maintainer: TandemOS Contributors <dev@tandem-linux.local>
Description: TandemOS Native Rust Wayland Liquid Glass Desktop Environment
 Standalone next-generation TandemOS desktop environment built on
 tandem-compositor (Smithay/cosmic-comp with niri-style JSON IPC and
 physical Snell-refraction tandem_glass_v1 GLES shader) and tandem-shell
 (single-process multi-layer-shell GPUI desktop with built-in Files,
 Settings, Global Launcher, SNI Tray, and Freedesktop Notifications).
 Zero Sway or legacy Qt desktop dependencies.
EOF

mkdir -p "$OUT_DIR"
DEB_PATH="$OUT_DIR/${PKG_NAME}_${PKG_VERSION}_amd64.deb"
dpkg-deb --root-owner-group --build "$STAGE" "$DEB_PATH"
dpkg-deb --info "$DEB_PATH" >"$OUT_DIR/${PKG_NAME}.deb.info"
(
    cd "$OUT_DIR"
    sha256sum "$(basename "$DEB_PATH")" >SHA256SUMS
    sha256sum -c --strict SHA256SUMS
)
echo "SUCCESS: Built $DEB_PATH"
