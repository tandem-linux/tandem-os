"""Small live sender for notification QA. Run --demo only in a test desktop."""
import argparse
import time

from gi.repository import Gio, GLib

SERVICE = "org.freedesktop.Notifications"
PATH = "/org/freedesktop/Notifications"
BUTTONS = ["default", "", "open", "查看清单", "later", "稍后提醒"]


def connect(address=None):
    if not address:
        address = Gio.dbus_address_get_for_bus_sync(Gio.BusType.SESSION)
    flags = Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION
    bus = Gio.DBusConnection.new_for_address_sync(address, flags, None, None)
    events = []
    bus.signal_subscribe(SERVICE, SERVICE, None, PATH, None, Gio.DBusSignalFlags.NONE,
                         lambda *args: events.append((args[4], *args[5].unpack())))
    return bus, events


def call(bus, method, args=None):
    return bus.call_sync(SERVICE, PATH, SERVICE, method, args, None,
                         Gio.DBusCallFlags.NO_AUTO_START, 2000).unpack()


def post(bus, buttons=BUTTONS, replacement=0, timeout=0, hints=None, title="旅行清单"):
    args = ("通知演示", replacement, "", title, "还有两项未完成", buttons, hints or {}, timeout)
    return call(bus, "Notify", GLib.Variant("(susssasa{sv}i)", args))[0]


def pump():
    context = GLib.MainContext.default()
    while context.pending():
        context.iteration(False)


def demo():
    parser = argparse.ArgumentParser()
    parser.add_argument("--demo", action="store_true", required=True)
    parser.add_argument("--resident", action="store_true")
    parser.add_argument("--expire", type=int, default=0, help="notification timeout in milliseconds")
    parser.add_argument("--replace", type=int, default=0, help="replace the notification after N milliseconds")
    args = parser.parse_args()
    bus, events = connect()
    if "actions" not in call(bus, "GetCapabilities")[0]:
        raise SystemExit("No action support")
    hints = {"resident": GLib.Variant("b", True)} if args.resident else {}
    number = post(bus, timeout=args.expire, hints=hints)
    print("Ready", number, flush=True)
    started = time.monotonic()
    while time.monotonic() - started < 45:
        if args.replace and 1000 * (time.monotonic() - started) >= args.replace:
            assert number == post(bus, ["default", "", "detail", "查看详情"], number,
                                  args.expire, hints, "旅行清单已更新")
            print("Replaced", number, flush=True)
            args.replace = 0
        pump()
        while events:
            event = events.pop(0)
            print(*event, flush=True)
            if event[0] == "NotificationClosed":
                return
        time.sleep(.03)
    raise SystemExit("Timed out waiting for the user")


if __name__ == "__main__":
    demo()
