"""Called only from the verified, isolated Firefox login fixture."""
import json
import time


def check_media(run, capture, click, chord, verify_text, inspect, wait, check, loaded, desk):
    last=[]
    def player():
        snapshot=json.loads(run(r"""
            python3 -IB - "$1" <<'PY'
from gi.repository import Gio, GLib
import json,sys
bus=Gio.bus_get_sync(Gio.BusType.SESSION)
def query(name,obj,iface,method,params=None):
    return bus.call_sync(name,obj,iface,method,params,None,Gio.DBusCallFlags.NO_AUTO_START,2000,None).unpack()[0]
dbus="org.freedesktop.DBus"
def lookup(method,params=None):
    return query(dbus,"/org/freedesktop/DBus",dbus,method,params)
names=[n for n in lookup("ListNames") if n.startswith("org.mpris.MediaPlayer2.")]
if not names:
    print('null')
else:
    name,=names
    assert lookup("GetConnectionUnixProcessID",GLib.Variant("(s)",(name,)))==int(sys.argv[1])
    data=query(name,"/org/mpris/MediaPlayer2","org.freedesktop.DBus.Properties","GetAll",
               GLib.Variant("(s)",("org.mpris.MediaPlayer2.Player",)))
    print(json.dumps([data.get("PlaybackStatus"),data.get("CanPlay"),data.get("CanPause"),
                      data.get("Metadata",{}).get("xesam:title")=="TANDEM MAPLE"]))
PY
        """,str(loaded["browser"]["pid"])))
        if last != [snapshot]:
            print("MPRIS status, controls, fixture title match:",snapshot,flush=True)
            last[:]=[snapshot]
        return snapshot

    check(loaded)
    run('test "$(pactl get-default-sink)" = auto_null')
    chord("tab")
    time.sleep(.3)
    chord("spc")
    capture("media-03-playing",1.5)
    active=["Playing",True,True,True]
    wait(player,lambda p:p==active,"Firefox MPRIS player and title",10)
    check(loaded)
    chord("ctrl","alt","pgup")
    hidden=dict(loaded,desk=desk,browser=dict(loaded["browser"],focused=False))
    wait(inspect,lambda s:s==hidden,"desktop with Firefox still playing")
    capture("media-04-desktop",1)
    verify_text("40,433 164x25","TANDEMMAPLE","eng",7)
    for index, status in enumerate(("Paused","Playing","Paused"),5):
        check(hidden)
        click(165,503)
        wait(player,lambda p:p==[status,True,True,True],"media card → "+status,7)
        capture("media-%02d-%s"%(index,status))
    check(hidden)
    chord("ctrl","alt","pgdn")
    wait(inspect,lambda s:s==loaded,"original Firefox window with paused player")
    print("PASS desktop media card showed Firefox title, paused, resumed and paused the same player",flush=True)
