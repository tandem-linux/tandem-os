#!/usr/bin/python3 -IB
"""Observe local Wayland state transitions without initiating any of them."""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import time
from typing import NamedTuple

spec = importlib.util.spec_from_file_location("preflight", Path(__file__).with_name("preflight.py"))
diag = importlib.util.module_from_spec(spec)
spec.loader.exec_module(diag)

UNKNOWN, OPEN, LOCKED = "unknown", "unlocked", "locked"
LABELS = {
    "active": "本地 Wayland 用户会话已激活，登录服务提示已解锁",
    "lock_cycle": "锁定提示从解锁变为锁定，再回到解锁",
    "sleep": "内核挂起成功计数与睡眠时钟差相符",
    "locked_resume": "挂起前后均提示锁定，随后提示解锁",
    "multiple": "至少两个活动输出",
    "changed": "多屏配置变化",
    "restored": "回到初始显示配置",
}
HINTS = {
    "missing_login": "无法连续确认本机交互式用户会话、锁定提示或电源状态稳定",
    "missing_counter": "缺少内核挂起成功计数",
    "missing_display": "缺少连续有效的输出模式",
    "break": "检测到会话变化或采样中断，前后证据不合并",
    "weak_sleep": "计数与时钟证据不完整，无法确认单次挂起恢复",
    "unlocked_after": "恢复后首个样本已解锁，无法确认唤醒时是否锁定",
    "not_locked": "缺少挂起前后的连续锁定样本",
    "interrupted": "采样提前结束，仅保留已观测到的记录",
}


class Point(NamedTuple):
    awake: float        # monotonic clock, excludes suspend
    gap: float          # boottime minus monotonic
    success: int | None
    owner: tuple | None  # private continuity check only
    state: str
    outputs: tuple | None


def socket_identity():
    try:
        path = Path(os.environ["XDG_RUNTIME_DIR"]) / os.environ["WAYLAND_DISPLAY"]
        info = path.lstat()
        return info.st_dev, info.st_ino
    except (KeyError, OSError):
        return None


def summarize_outputs(display):
    if not display or not display["protocols_advertised"]["xdg_shell"]:
        return None
    modes = []
    for item in display["outputs"]:
        mode = item["current_mode"]
        if not mode or item["integer_scale"] <= 0:
            return None
        modes.append((mode["width_px"], mode["height_px"], item["integer_scale"],
                      round((mode["refresh_hz"] or 0) * 1000)))
    return tuple(sorted(modes)) or None


def local_state(login, display):
    if (display and display["protocols_advertised"]["xdg_shell"] and login
            and login["active"] is True and login["remote"] is False
            and login["wayland_login"] is True and login.get("interactive_user") is True
            and diag.power_stable(login) is True):
        if login["locked_hint"] is True:
            return LOCKED
        if login["locked_hint"] is False:
            return OPEN
    return UNKNOWN


def clock_gap():
    return time.clock_gettime(time.CLOCK_BOOTTIME) - time.monotonic()


def capture(headless):
    before = clock_gap()
    owner = socket_identity()
    display = diag.wayland()
    login = None if headless else diag.login_state()
    count = "" if headless else diag.read(Path("/sys/power/suspend_stats/success")).strip()
    gap = clock_gap()
    awake = time.monotonic()
    # A sample straddling resume, or two compositors, has ambiguous ordering.
    if owner is None or owner != socket_identity() or abs(gap - before) >= .1:
        return Point(awake, gap, None, None, UNKNOWN, None)
    return Point(awake, gap, int(count) if count.isdecimal() and len(count) <= 20 else None,
                 owner, local_state(login, display), summarize_outputs(display))


def analyze(points, interval, headless, interrupted=False):
    checks = dict.fromkeys(LABELS, "unverified")
    hints = {"interrupted"} if interrupted else set()
    events = []
    first = prior = previous_mode = baseline = None
    normal = resume = same_state = same_mode = 0
    changed = False
    for point in points:
        if first is None:
            first = point
        active = point.state
        mode = point.outputs
        if active == UNKNOWN:
            hints.add("missing_login")
        if point.success is None:
            hints.add("missing_counter")
        if mode is None:
            hints.add("missing_display")
        delta = point.gap - prior.gap if prior else 0
        awake = point.awake - prior.awake if prior else 0
        step = (point.success - prior.success if prior and prior.success is not None
                and point.success is not None else None)
        broken = prior is not None and (point.owner is None or point.owner != prior.owner
                                        or not 0 < awake <= max(2.5, 3 * interval) or delta < -.1)
        sleep_signal = delta >= .1 or step not in (None, 0)
        confirmed = sleep_signal and not broken and step == 1 and delta >= 2
        if broken:
            hints.add("break")
        if sleep_signal and not confirmed:
            hints.add("weak_sleep")
        if not prior or broken or sleep_signal or (active, mode) != (prior.state, prior.outputs):
            events.append({
                "elapsed_s": round(point.awake - first.awake + point.gap - first.gap, 2),
                "login": active, "outputs": mode, "sampling_break": broken,
                "sleep_gap_s": round(delta, 2) if sleep_signal else None,
                "one_kernel_success": step == 1 if sleep_signal and step is not None else None,
                "sleep_confirmed": confirmed,
            })
        if broken or sleep_signal:
            if confirmed:
                checks["sleep"] = "observed"
                if active == OPEN:
                    hints.add("unlocked_after")
                if normal != 2 or same_state < 2 or prior.state != LOCKED or active != LOCKED:
                    hints.add("not_locked")
            # Require a stable pre-lock, locked samples immediately after
            # resume and an observed unlock. Never stitch across missing data.
            resume = int(confirmed and normal == 2 and same_state >= 2
                         and prior.state == LOCKED and active == LOCKED)
            normal = same_state = same_mode = 0
            baseline = previous_mode = None
            changed = False

        same_state = same_state + 1 if prior and prior.state == active else 1
        if active == UNKNOWN:
            normal = resume = 0
        elif active == OPEN and same_state >= 2:
            checks["active"] = "observed"
            if normal == 2:
                checks["lock_cycle"] = "observed"
            if resume == 2:
                checks["locked_resume"] = "observed"
            normal, resume = 1, 0
        elif active == LOCKED and same_state >= 2:
            if normal == 1:
                normal = 2
            if resume == 1:
                resume = 2
        elif active == OPEN and resume == 1:
            resume = 0
            hints.add("not_locked")

        same_mode = same_mode + 1 if prior and prior.outputs == mode else 1
        if not mode:
            previous_mode = baseline = None
            changed = False
        elif same_mode >= 2:
            if len(mode) >= 2:
                checks["multiple"] = "observed"
            if baseline is None:
                baseline = mode
            if previous_mode and previous_mode != mode and max(len(mode), len(previous_mode)) >= 2:
                checks["changed"] = "observed"
                changed = True
            if changed and mode == baseline:
                checks["restored"] = "observed"
            previous_mode = mode
        prior = point

    if not points:
        hints.add("break")
    if headless:
        for key in ("active", "lock_cycle", "sleep", "locked_resume"):
            checks[key] = "unverified"
    return {"run_kind": "isolated_headless" if headless else "target_requested",
            "hardware_verified": False, "samples": len(points), "checks": checks,
            "warnings": sorted(hints), "transitions": events}


def readable(report):
    header = "无头虚拟双屏" if report["run_kind"] == "isolated_headless" else "目标会话采样"
    lines = [f"# tandem OS · {header}", "",
             f"共 {report['samples']} 个样本。实机验收仍需人工核对。", "",
             "| 检查 | 证据 |", "| --- | --- |"]
    for key, title in LABELS.items():
        state = "已观测" if report["checks"][key] == "observed" else "未验"
        lines.append(f"| {title} | {state} |")
    if report["warnings"]:
        lines += ["", "## 需要复核", ""]
        lines.extend("- " + HINTS[code] for code in report["warnings"])
    lines += ["", "## 状态变化", "", "| 经过 | 登录服务的锁定提示 | 屏幕模式与整数缩放 | 备注 |",
              "| --- | --- | --- | --- |"]
    for event in report["transitions"]:
        status = {OPEN: "已解锁", LOCKED: "锁定", UNKNOWN: "未知"}[event["login"]]
        screens = []
        for w, h, scale, refresh in event["outputs"] or []:
            hz = f" · {refresh/1000:g} Hz" if refresh else ""
            screens.append(f"{w}×{h} · {scale} 倍{hz}")
        note = "采样中断" if event["sampling_break"] else ""
        if event["sleep_gap_s"] is not None:
            label = "挂起已观测" if event["sleep_confirmed"] else "挂起未验"
            kernel = {True: "成功计数增加 1", False: "成功计数不符", None: "计数未知"}
            note += f" {label}，时钟差 {event['sleep_gap_s']:g} 秒，{kernel[event['one_kernel_success']]}"
        lines.append(f"| {event['elapsed_s']:g} 秒 | {status} | {' / '.join(screens) or '未验'} | {note} |")
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--target", action="store_true")
    mode.add_argument("--headless", action="store_true")
    parser.add_argument("--seconds", type=int, default=120)
    parser.add_argument("--interval", type=float, default=1)
    parser.add_argument("--json", action="store_true")
    opts = parser.parse_args()
    if not 2 <= opts.seconds <= 1800 or not .5 <= opts.interval <= 5:
        parser.error("Use 2–1800 seconds and an interval between 0.5 and 5 seconds.")
    headless = "headless" in os.getenv("WLR_BACKENDS", "").split(",")
    if headless != opts.headless or os.geteuid() == 0:
        parser.error("Run as a regular user and select the matching output mode.")
    end = time.monotonic() + opts.seconds
    points = []
    interrupted = False
    try:
        while time.monotonic() < end:
            start = time.monotonic()
            points.append(capture(headless))
            time.sleep(max(0, min(end, start + opts.interval) - time.monotonic()))
    except KeyboardInterrupt:
        interrupted = True
    report = analyze(points, opts.interval, headless, interrupted)
    print(json.dumps(report, indent=2) if opts.json else readable(report))


if __name__ == "__main__":
    main()
