#!/bin/bash
# bash tests/login-workspaces.sh — no desktop build or login session required.
set -euo pipefail
ulimit -c 0
cd "$(dirname "$0")/.."
(( UID > 0 )) || exit 2
tmp=$(mktemp -d /tmp/td-login-apps.XXXXXXXX)
trap 'rm -rf -- "$tmp"' EXIT
# Compile the real launch paths, substituting only the session and feed APIs.
cp LoginPreferences.h BrowserWorkspace.h DisplayModes.h PlanningPreference.h "$tmp/"
touch "$tmp"/{SystemServices,WidgetsBackend}.h
moc=${QT_MOC:-/usr/lib/qt6/libexec/moc}
"$moc" "$tmp/LoginPreferences.h" -o "$tmp/moc_login.cpp"
"$moc" tests/login-workspaces.cpp -o "$tmp/login-workspaces.moc"
c++ -std=c++17 -fPIC -I"$tmp" tests/login-workspaces.cpp -o "$tmp/session" \
    $(pkg-config --cflags --libs Qt6Quick)
cat >"$tmp/sway.conf" <<'EOF'
xwayland disable
focus_follows_mouse no
output HEADLESS-1 mode 1280x800 pos 0 0
output HEADLESS-2 mode 1920x1200 pos 1280 0 scale 2
EOF
# Only fake application binaries exist inside this private mount/PID/network namespace.
args=()
for command in bash sleep sway swaymsg; do
    args+=(--ro-bind "/usr/bin/$command" "/usr/bin/$command")
done
for path in /session /opt/tandem/session/password.sh /usr/bin/{foot,firefox-esr,passwd,python3}; do
    args+=(--ro-bind "$tmp/session" "$path")
done
bwrap --unshare-all --die-with-parent --new-session --cap-drop ALL --clearenv \
    --ro-bind /usr/lib /usr/lib --ro-bind /usr/lib64 /usr/lib64 --ro-bind /usr/share /usr/share \
    --ro-bind /etc/fonts /etc/fonts \
    --symlink usr/lib /lib --symlink usr/lib64 /lib64 --symlink usr/bin /bin \
    --dev /dev --proc /proc --tmpfs /tmp --dir /home --perms 0700 --dir /runtime \
    --ro-bind "$tmp/sway.conf" /sway.conf "${args[@]}" \
    --setenv HOME /home --setenv PATH /usr/bin --setenv LANG C.UTF-8 --chdir /home \
    --setenv XDG_RUNTIME_DIR /runtime --setenv XDG_SESSION_TYPE wayland \
    --setenv WLR_BACKENDS headless --setenv WLR_HEADLESS_OUTPUTS 2 --setenv WLR_RENDERER pixman \
    --setenv WLR_LIBINPUT_NO_DEVICES 1 --setenv QT_QPA_PLATFORM wayland --setenv QT_QUICK_BACKEND software \
    --setenv TANDEM_SESSION_DIR /opt/tandem/session --setenv TANDEM_LOGIN_VIEWER 1 --setenv TANDEM_BROWSER 1 \
    -- /bin/bash -eu -c '
        sway -c /sway.conf >/tmp/sway.log 2>&1 & pid=$!
        trap "kill $pid 2>/dev/null || true" EXIT
        export SWAYSOCK=/runtime/sway-ipc.$UID.$pid.sock
        for _ in {1..100}; do
            for display in /runtime/wayland-*; do
                if [[ -S $SWAYSOCK && -S $display ]]; then
                    swaymsg -q focus output HEADLESS-1
                    WAYLAND_DISPLAY=${display##*/} /session
                    exit
                fi
            done
            sleep .05
        done
        while read -r line; do echo "$line" >&2; done </tmp/sway.log
        exit 1
    '
