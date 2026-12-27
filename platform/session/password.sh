#!/bin/bash
# The Debian login image supplies foot and passwd. Keep this terminal outside
# the desktop, with no shell prompt, no recording and no inherited input.
set -eu
[[ $EUID -ne 0 && ${TANDEM_SDDM_SESSION:-} == 1 && ${XDG_SESSION_TYPE:-} == wayland &&
   -S ${SWAYSOCK:-} && ${TANDEM_SESSION_DIR:-} == /opt/tandem/session ]] || exit 1

if [[ ${1:-} == terminal ]]; then
    [[ -t 0 && -t 1 ]] || exit 1
    # Sway may still resize the first surface after the PTY is ready.
    sleep .4
    export LANG=C.UTF-8 LC_ALL=C.UTF-8
    if /usr/bin/locale -a | /usr/bin/grep -iqx 'zh_CN\.utf8'; then
        export LC_ALL=zh_CN.UTF-8 LANGUAGE=zh_CN
    fi
    printf '\033[2J\033[H\n\033[1;38;2;150;196;255m更改登录密码\033[0m\n\n'
    printf '请依次输入当前密码、新密码，再重复新密码。\n'
    printf '每次输入后按回车。输入时屏幕上不会出现字符。\n'
    printf '\033[38;2;162;177;199m按 Esc 取消，返回设置。\033[0m\n\n'
    # Only passwd reads from the terminal. Even after an error, the shell
    # never asks for input or launches an interactive command interpreter.
    if /usr/bin/passwd; then
        printf '\n\033[1;38;2;141;218;192m密码已更新。下次登录和解锁请使用新密码。\033[0m\n'
    else
        printf '\n密码未更新。请核对当前密码和两次输入的新密码。\n'
    fi
    sleep 3
    exit 0
fi

[[ $# == 0 && -x /usr/bin/passwd && -x /usr/bin/foot ]] || exit 1
workspaces() {
    /usr/bin/swaymsg -r -t get_workspaces | /usr/bin/python3 -IBc '
import json,sys
current,=[w for w in json.load(sys.stdin) if w["focused"]]
if sys.argv[1]=="previous":
    assert current["name"]!="tandem-password"
    print(current["num"])
else:
    if current["name"]!="tandem-password":sys.exit(1)
    rect=current["rect"]
    print("%dx%d" % (max(16,(rect["width"]-620)//2),max(12,(rect["height"]-440)//2)))
' "$1"
}
previous=$(workspaces previous)
restore_workspace() {
    # Leave the user's current workspace alone if they already switched.
    if workspaces active >/dev/null; then
        if [[ $previous =~ ^[0-9]+$ ]]; then
            /usr/bin/swaymsg -q workspace number "$previous" || :
        else
            /usr/bin/swaymsg -q workspace back_and_forth || :
        fi
    fi
}
trap restore_workspace EXIT
/usr/bin/swaymsg -q workspace tandem-password
pad=$(workspaces active)
/usr/bin/foot -c /dev/null -F -W 56x19 --app-id=org.tandem.Password --title='更改登录密码' \
    -f 'monospace:size=14' -o "pad=$pad center" -o 'colors.background=142235' \
    -o 'key-bindings.quit=Escape Control+c' -o 'key-bindings.spawn-terminal=none' \
    -o 'colors.foreground=e5edf9' -o 'scrollback.lines=0' \
    /opt/tandem/session/password.sh terminal
