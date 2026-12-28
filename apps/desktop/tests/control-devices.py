"""Wayland pointer and keyboard regression using a private D-Bus device model."""
import argparse
from contextlib import ExitStack
import json
import os
from pathlib import Path
import subprocess as sp
import time

from headless_pointer import connect_pointer, private_key_events
from private_record import Recorder


def backend(method="State", value=None):
    command = ["dbus-send", "--session", "--print-reply=literal", "--reply-timeout=1500",
               "--dest=org.tandem.Test.Devices", "/test", "org.tandem.Test.Devices."+method]
    if value is not None:
        command.append("boolean:"+str(value).lower())
    response = sp.check_output(command, text=True, timeout=3)
    if method == "State":
        return json.loads(response)


def exercise(args):
    runtime = Path(os.environ["XDG_RUNTIME_DIR"])
    assert runtime.parent.parent == Path("/tmp") and runtime.parent.name.startswith("td-devices.")
    assert os.environ["DBUS_SESSION_BUS_ADDRESS"] == os.environ["DBUS_SYSTEM_BUS_ADDRESS"]
    assert os.environ["TANDEM_WINDOW_TEST"] == "isolated" and Path.home() == runtime.parent/"home"
    app = Path(os.environ["TANDEM_DESKTOP_DIR"])
    tag = f"{args.width}-{args.theme}"
    record = os.environ.get("TANDEM_RECORD_DEVICES") == "1"
    assert not record or (args.width, args.height) == (1440, 810)
    before = backend()
    assert before["wifi"] and before["bluetooth"] and not before["locked"]

    with ExitStack() as stack:
        pointer = connect_pointer(args.width, args.height)
        stack.callback(pointer.close)
        press_key = private_key_events(stack, pointer)
        # Inspector supplies positions/state only. All input goes through Sway.
        desktop = stack.enter_context(sp.Popen(
            [app/"run.sh", "--offline", "--inspect", "--"+args.theme],
            stdin=sp.PIPE, stdout=sp.PIPE, text=True))

        def query(action="state"):
            desktop.stdin.write(json.dumps(dict(action=action))+"\n")
            desktop.stdin.flush()
            if action != "quit":
                return json.loads(desktop.stdout.readline())

        def item(name):
            return next((r for r in reversed(query("items")) if r[0]==name), None)

        def wait(test, desc, seconds=6):
            deadline = time.monotonic()+seconds
            while time.monotonic() < deadline and desktop.poll() is None:
                val = test()
                if val:
                    return val
                time.sleep(.09)
            raise AssertionError((desc, backend(), [(i[:4]) for i in query("items")
                                  if i[0].startswith(("control", "device-"))]))

        def click(name, delay=.34):
            _, _, x, y, w, h = wait(lambda:item(name), name)
            assert 0 <= x < args.width and 0 <= y < args.height, (name, x, y)
            if name.startswith("control-"):
                assert 0 <= x-w/2 and x+w/2 <= args.width+1 and y-h/2>0 and y+h/2 < args.height-10
            pointer.click(x, y)
            time.sleep(delay)

        def snap(key):
            pointer.move(args.width-9, args.height-15)
            time.sleep(.7 if record else .26)
            path = args.output / f"{key}-{tag}.png"
            with path.open("xb") as file:
                file.write(sp.check_output(["grim", "-t", "png", "-"], timeout=5))
            if record:
                time.sleep(.75)

        def scan():
            click("control-scan")
            wait(lambda:item("control-device-choose-0"), "device list", 12)
            time.sleep(.28)

        def bt_discovery():
            click("control-bluetooth-details")
            old = backend()["btStarts"]
            click("control-scan")
            wait(lambda:backend()["btStarts"]==old+1, "StartDiscovery")

        def stopped(count):
            wait(lambda:backend()["btStops"]==count, "StopDiscovery")
            assert backend()["btStarts"]==count and not item("control-device-choose-0")

        movie = None
        try:
            wait(lambda:query()["devices"]["wifi"] and query()["devices"]["bluetooth"],"devices ready", 14)
            time.sleep(.8)
            assert not item("local-assistant")
            if record:
                movie = Recorder(args.output/f"center-{args.theme}.mp4")
                movie.start()
                time.sleep(.8)
            click("status-controls")
            assert query()["panel"]=="controls"
            snap("controls")
            click("control-wifi-details")
            assert item("control-back") and item("control-scan") and backend()==before
            snap("wifi-idle")
            scan()
            assert backend()["scans"]==1 and backend()["activations"]==0
            assert any(r[1]=="Tandem guest" for r in query("items"))
            snap("wifi")
            click("control-device-choose-0")
            wait(lambda:backend()["activations"]==1, "volatile wifi connection")
            wait(lambda:"已连接" in item("control-device-status")[1], "connection status")
            wait(lambda:any(r[1]=="Tandem guest" for r in query("items")) and
                 not any(r[1]=="Test Wi-Fi" for r in query("items")), "active network name")
            assert item("control-device-choose-0")[1]=="断开" and not backend()["deactivations"]
            snap("wifi-connected")
            click("control-back")
            assert query()["panel"]=="controls" and not item("control-scan")
            print("PASS",tag,"details neither scan nor toggle, explicit Wi-Fi scan and volatile connect",flush=True)

            click("control-bluetooth-details")
            assert not backend()["btStarts"] and not backend()["btSets"]
            scan()
            assert backend()["btStarts"]==backend()["btStops"]==1 and not backend()["paired"]
            snap("bluetooth")
            click("control-device-choose-0")
            wait(lambda:backend()["paired"], "pairing")
            snap("paired")
            press_key(0,1)
            assert item("control-bluetooth-details") and query()["panel"]=="controls"
            assert query()["focus"]=="control-bluetooth-details"
            if movie:
                time.sleep(.9)
                finished,movie=movie,None
                finished.finish()
            print("PASS",tag,"explicit Bluetooth discovery, pair, Escape returns to focused detail button",flush=True)
            press_key(0,28)
            assert item("control-back")
            scan()
            assert item("control-device-choose-0")[1]=="连接"
            click("control-device-choose-0")
            wait(lambda:backend()["connected"], "Bluetooth connect")
            press_key(0,1)
            assert backend()["wifiSets"]==backend()["btSets"]==0

            for key, op in (("wifi","wifiSets"), ("bluetooth","btSets")):
                click("control-"+key)
                wait(lambda:not backend()[key] and backend()[op]==1, "toggle off")
                click("control-"+key+"-details")
                assert not item("control-scan")
                click("control-detail-switch")
                wait(lambda:backend()[key] and backend()[op]==2 and item("control-scan"), "toggle on")
                click("control-back")
            backend("Deny", True)
            click("control-wifi-details")
            click("control-scan")
            wait(lambda:backend()["denied"]==1 and "失败" in item("control-device-status")[1], "denied")
            assert not item("control-device-choose-0")
            snap("wifi-denied")
            click("control-detail-switch")
            wait(lambda:backend()["denied"]==2,"switch denied")
            assert backend()["wifi"] and backend()["wifiSets"]==2
            backend("Deny", False)
            click("control-back")
            print("PASS",tag,"keyboard entry, paired connect, both radio switches, denied scan and switch",flush=True)
            bt_discovery()
            click("control-back")
            stopped(3)
            bt_discovery()
            pointer.click(140,130)
            wait(lambda:not query()["panel"],"outside dismissal")
            stopped(4)
            click("status-controls")
            bt_discovery()
            backend("Lock",True)
            wait(lambda:query()["locked"] and not query()["panel"], "lock")
            stopped(5)
            backend("Lock",False)
            wait(lambda:not query()["locked"], "unlock")
            time.sleep(.6)
            click("status-controls")
            click("control-bluetooth-details")
            assert not item("control-device-choose-0") and not item("control-device-status")
            assert backend()["btStarts"]==backend()["btStops"]==5
            press_key(0,1)
            press_key(0,1)
            assert not query()["panel"]
            print("PASS",tag,"back, outside click and lock stop discovery, no stale rows on reopen",flush=True)
            # A background settings list belongs to its own view. Opening a
            # control detail must not expose, consume or release that session.
            if args.width==1440:
                click("status-wifi")
                assert item("control-scan") and backend()["scans"]==1
            else:
                click("status-controls")
                click("control-wifi-details")
            click("control-open-settings",.7)
            pane=wait(lambda:item("settingsPane_settings"),"settings")
            pointer.move(pane[2]+45,pane[3])
            time.sleep(.2)
            for _ in range(12):
                row=item("device-scan-wifi")
                if row and row[3]<pane[3]+pane[5]/2-20:
                    break
                pointer.scroll_vertical(110)
                time.sleep(.18)
            time.sleep(.4)
            click("device-scan-wifi")
            def settings_result():
                return item("device-status") and any(r[1]=="Tandem guest" for r in query("items"))
            wait(settings_result, "active network in settings")
            assert item("device-choose-0")[1]=="断开", "must not reconnect to the current network"
            click("status-controls")
            click("control-wifi-details")
            assert not item("control-scan") and not item("control-device-choose-0")
            assert settings_result() and not item("control-device-status")
            click("control-back")
            press_key(0,1)
            assert settings_result() and backend()["scans"]==2
            click("device-close")
            assert not settings_result()
            click("status-controls")
            click("control-wifi-details")
            assert item("control-scan") and not item("control-device-choose-0")
            print("PASS",tag,"settings retains its list; Control Center never reuses another scan",flush=True)
            scan()
            assert item("control-device-choose-0")[1]=="断开" and not backend()["deactivations"]
            click("control-device-choose-0")
            wait(lambda:"已断开" in item("control-device-status")[1], "disconnect readback")
            assert backend()["deactivations"]==backend()["activations"]==1
            assert backend()["wifi"] and backend()["wifiSets"]==2 and not item("control-device-choose-0")
            snap("wifi-disconnected")
            print("PASS",tag,"disconnect current Wi-Fi only and leave radio enabled",flush=True)
            print("STATE",json.dumps(backend(),sort_keys=True),flush=True)
        except BaseException:
            if desktop.poll() is None:
                snap("failed")
            raise
        finally:
            if desktop.poll() is None:
                try:
                    query("quit")
                    desktop.wait(timeout=4)
                except (BrokenPipeError, sp.TimeoutExpired):
                    desktop.kill()
            if movie:
                movie.finish()


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Tests require Python assertions")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--width", type=int, required=True)
    parser.add_argument("--height", type=int, required=True)
    parser.add_argument("--theme", choices=("light", "dark"), required=True)
    parser.add_argument("--output", type=Path, required=True)
    exercise(parser.parse_args())
