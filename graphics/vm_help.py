"""Show the running image's initial password locally, only on request."""
import re
import subprocess
import sys
import tkinter as tk


EDITIONS = {"preview": ("preview", "集成预览版"), "demo": ("preview", "新版体验"),
            "login": ("login", "独立登录版"), "login-gpu": ("login", "GPU 独立登录版")}
BUILD = r"debian13-[0-9]{8}-[0-9]{6}-[A-Za-z0-9]{6}"


def split_edition(edition):
    if edition in EDITIONS:
        return edition, ""
    match = re.fullmatch(r"(login(?:-gpu)?)-(" + BUILD + ")", edition)
    if not match:
        raise ValueError("Unknown edition")
    return match.groups()


def wsl(*args, admin=False):
    user = ["--user", "root"] if admin else []
    return subprocess.check_output(
        ["wsl.exe", "-d", "Ubuntu", *user, "--exec", *args],
        stderr=subprocess.DEVNULL, creationflags=subprocess.CREATE_NO_WINDOW,
        timeout=8, text=True, encoding="utf-8",
    ).strip()


def image_id(edition):
    # Always bind to the running session, never the most recently built image.
    base, build = split_edition(edition)
    storage = EDITIONS[base][0]
    folder = wsl("sh", "-ec",
                 's="$HOME/.local/state/tandem-vm-$1"; '
                 'test ! -L "$s" && test ! -L "$s/qmp.sock" && test -S "$s/qmp.sock" && '
                 'test ! -L "$s/path" && test -f "$s/path" && cat "$s/path"', "sh", edition)
    match = re.fullmatch("/mnt/h/tandem-linux/vm-" + storage + "/(" + BUILD +
                         r")/run-[0-9]{8}-[0-9]{6}-[A-Za-z0-9]{6}", folder)
    if not match or (build and build != match[1]):
        raise ValueError("Unknown image")
    return match[1]


def reveal(expected, edition):
    if expected != image_id(edition):
        raise ValueError("The current session has changed")
    # This is the build's dedicated local unlock file, not a guest login query.
    storage = EDITIONS[split_edition(edition)[0]][0]
    value = wsl("sh", "-ec", 'test -f "$1" && test ! -L "$1" && '
                'test "$(realpath -e "$1")" = "$1" && '
                'test "$(stat -c %u:%a "$1")" = 0:600 && cat "$1"',
                "sh", "/var/tmp/tandem-" + storage + "-build/" + expected + ".unlock", admin=True)
    if not re.fullmatch("[0-9a-f]{16}", value):
        raise ValueError("No local demo password")
    return value


def main():
    edition = sys.argv[1] if len(sys.argv) > 1 else "preview"
    try:
        base, build = split_edition(edition)
    except ValueError:
        raise SystemExit(2) from None
    login = EDITIONS[base][0] == "login"
    root = tk.Tk()
    root.withdraw()
    root.title("Tandem OS  ·  " + EDITIONS[base][1] + ("  ·  " + build if build else ""))
    root.configure(bg="#f3f6fb")
    root.resizable(False, False)
    font = "Microsoft YaHei UI"
    def label(value, size, color, **kwargs):
        widget = tk.Label(root, text=value, font=(font, size), fg=color,
                          bg="#f3f6fb", **kwargs)
        widget.pack(anchor="w", padx=26)
        return widget

    root.geometry("+%d+%d" % (max(0, root.winfo_screenwidth()//2-220),
                              max(0, root.winfo_screenheight()//2-155)))
    tk.Frame(root, height=21, bg="#f3f6fb").pack()
    label("登录虚拟机" if login else "虚拟机解锁", 16, "#172940")
    if build:
        label(("GPU" if base == "login-gpu" else "CPU") + "  ·  " + build, 10, "#455b78")
    try:
        expected = image_id(edition)
    except (OSError, ValueError, subprocess.SubprocessError):
        expected = None
    label("账号  tandem    ·    初始密码" if expected else "未能确认当前运行的镜像", 11, "#455b78")
    password = tk.Label(root, width=23, font=("Consolas", 18), text="•" * 16,
                        bg="white", fg="#102749", pady=9)
    password.pack(fill="x", padx=26, pady=12)
    hint = label("用户名填 tandem，输入密码后按回车。" if login else
                 "点一下虚拟机画面，直接输入密码，再按回车。", 11, "#172940")
    label("若已改过密码，请使用新密码。", 10, "#556881")
    controls = tk.Frame(root, bg="#f3f6fb")
    controls.pack(fill="x", padx=26, pady=18)
    hide_timer = None
    def hide():
        nonlocal hide_timer
        if hide_timer:
            root.after_cancel(hide_timer)
        hide_timer = None
        password.configure(text="•" * 16)
        toggle.configure(text="显示密码")
    def show():
        nonlocal hide_timer
        if hide_timer:
            hide()
            return
        try:
            password.configure(text=reveal(expected, edition))
        except (OSError, ValueError, subprocess.SubprocessError):
            hint.configure(text="未找到匹配的本地密码，请检查当前会话。")
            return
        toggle.configure(text="隐藏密码")
        hide_timer = root.after(45000, hide)
    toggle = tk.Button(controls, text="显示密码", command=show, width=12, font=(font, 11),
                       bg="#2055a2", fg="white", relief="flat", pady=5)
    toggle.pack(side="left")
    if not expected:
        toggle.configure(state="disabled")
    tk.Button(controls, text="关闭", command=root.destroy, width=8, font=(font, 11),
              bg="#e1e8f3", fg="#172940", relief="flat", pady=5).pack(side="right")
    root.bind("<Escape>", lambda e: root.destroy())
    root.after(600000, root.destroy)
    root.deiconify()
    root.lift()
    root.attributes("-topmost", True)
    root.after(1500, lambda: root.attributes("-topmost", False))
    root.mainloop()


if __name__ == "__main__":
    main()
