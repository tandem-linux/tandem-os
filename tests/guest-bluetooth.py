"""BlueZ service acceptance, only inside lab-lock's disposable offline login image."""
import base64
from contextlib import closing
import os
from pathlib import Path
import re
import runpy
import secrets
import time


def require_fixture(vm):
    state = vm.get("state")
    if not (vm.get("action") == "qa-lock-only" and os.environ.get("TANDEM_VM_LOGIN") == "sddm"
            and os.environ.get("TANDEM_VM_NETWORK") == "none"
            and os.environ.get("TANDEM_QA_DESKTOP") == "bluetooth"
            and re.fullmatch(r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}", str(state))
            and os.environ.get("TANDEM_VM_STATE_DIR") == str(state) and state.resolve() == state
            and state.stat().st_uid == os.geteuid() and state.stat().st_mode & 0o777 == 0o700
            and (state/"path").read_text() == str(state/"run")+"\n"):
        raise RuntimeError("Expected lab-lock's disposable offline SDDM fixture")
    pid = (state/"qemu.pid").read_text().strip()
    if not re.fullmatch(r"[1-9][0-9]*", pid):
        raise RuntimeError("Missing test QEMU")
    proc = Path("/proc")/pid
    if proc.stat().st_uid != os.geteuid() or (proc/"exe").resolve().name != "qemu-system-x86_64":
        raise RuntimeError("Unexpected test process")
    args = (proc/"cmdline").read_bytes().decode().split("\0")
    if (args.count("-nic") != 1 or args[args.index("-nic")+1] != "none"
            or any(a in ("-net", "-netdev", "-bt") or a.startswith(("vfio-", "usb-host", "usb-bt")) for a in args)
            or f"unix:{state}/qmp.sock,server=on,wait=off" not in args
            or not any(a.startswith(f"file={state}/run/session.qcow2,") for a in args)):
        raise RuntimeError("Expected only the disposable -nic none guest")


# Executed as a single bounded guest process. Its Gio connection must stay
# alive throughout advertising and discovery. No GUI, pairing or trust changes.
GUEST = r'''
import os,re,secrets,signal,socket,subprocess as sp,sys,time
from pathlib import Path
try:
    from gi.repository import Gio,GLib
except ImportError:
    print("FAIL preflight missing Gio",flush=True)
    raise SystemExit(1)

ADAPTER="org.bluez.Adapter1"
DEVICE="org.bluez.Device1"
MANAGER="org.bluez.LEAdvertisingManager1"
AD="/org/tandem/QA/Maple"
name="TD"+secrets.token_hex(3)
panel=None
if len(sys.argv)>1:
    if not re.fullmatch(r"[a-f0-9]{16}",sys.argv[1]):
        raise SystemExit(2)
    panel=Path("/run/tandem-qa-bt-"+sys.argv[1])
controllers=Path("/sys/class/bluetooth")
dbus="org.freedesktop.DBus"
flags=Gio.DBusCallFlags.NO_AUTO_START

def require(condition,label):
    if not condition:
        raise RuntimeError(label)

def quiet(*args,timeout=4):
    return sp.run(args,stdin=sp.DEVNULL,stdout=sp.DEVNULL,stderr=sp.DEVNULL,timeout=timeout).returncode==0

def wait(test,label,seconds=6):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        ctx=GLib.MainContext.default()
        while ctx.pending():
            ctx.iteration(False)
        result=test()
        if result:
            return result
        time.sleep(.12)
    raise RuntimeError(label+" timeout")

def no_external():
    require(os.listdir("/sys/class/net")==["lo"] and not list(Path("/sys/class/ieee80211").glob("phy*")),
            "unexpected interface")
    for protocol,field in (("-4","ipv4/ip_forward"),("-6","ipv6/conf/all/forwarding")):
        require(Path("/proc/sys/net",field).read_text().strip()=="0" and
                not sp.check_output(["ip",protocol,"route","show","default"],timeout=2).strip(),
                "unexpected forwarding or route")

def radios():
    return sorted(p for p in controllers.glob("hci*") if re.fullmatch("hci[0-9]+",p.name))

def owner():
    return bus.call_sync(dbus,"/org/freedesktop/DBus",dbus,"GetNameOwner",GLib.Variant("(s)",("org.bluez",)),
                         None,flags,2000,None).unpack()[0]

def call(path,interface,method,signature=None,args=()):
    value=GLib.Variant(signature,args) if signature else None
    return bus.call_sync(service,path,interface,method,value,None,flags,3000,None).unpack()

def objects():
    return call("/",dbus+".ObjectManager","GetManagedObjects")[0]

def verify_virtual():
    no_external()
    require(process.poll() is None and owner()==service,"emulator or BlueZ owner changed")
    paths=radios()
    require(len(paths)==2,"unexpected controller count")
    for p in paths:
        require(re.fullmatch(r"/sys/devices/virtual/(?:bluetooth/|misc/vhci/(?:bluetooth/)?)"+p.name,
                             str(p.resolve(strict=True))),"non-virtual controller")
    fds=Path("/proc",str(process.pid),"fd")
    require(sum(p.resolve()==Path("/dev/vhci") for p in fds.iterdir())==2,"unexpected VHCI ownership")
    return ["/org/bluez/"+p.name for p in paths]

def adapters():
    tree=objects()
    actual=sorted(path for path,ifaces in tree.items() if ADAPTER in ifaces)
    require(actual==verify_virtual(),"controller identity changed")
    return tree

def setup():
    global station,peripheral
    def ready():
        require(process.poll() is None,"btvirt exited before setup")
        return len(radios())==2
    wait(ready,"two virtual controllers")
    station,peripheral=verify_virtual()
    wait(lambda:all(ADAPTER in objects().get(p,{}) for p in (station,peripheral)),"BlueZ adapter enumeration")
    for path in (station,peripheral):
        if not adapters()[path][ADAPTER]["Powered"]:
            try:
                call(path,dbus+".Properties","Set","(ssv)",(ADAPTER,"Powered",GLib.Variant("b",True)))
            except GLib.Error as e:
                if Gio.DBusError.get_remote_error(e)!="org.bluez.Error.InProgress":
                    raise
        wait(lambda:objects()[path][ADAPTER]["Powered"],"power on")
    wait(lambda:MANAGER in objects()[peripheral],"LEAdvertisingManager1")
    print("PASS two virtual controllers powered",flush=True)

def advertise():
    global registration,advertising
    info=Gio.DBusNodeInfo.new_for_xml("""
      <node><interface name="org.bluez.LEAdvertisement1">
        <method name="Release"/>
        <property name="Type" type="s" access="read"/>
        <property name="LocalName" type="s" access="read"/>
        <property name="Discoverable" type="b" access="read"/>
      </interface></node>""")
    props={"Type":GLib.Variant("s","peripheral"),"LocalName":GLib.Variant("s",name),
           "Discoverable":GLib.Variant("b",True)}
    def release(conn,sender,path,iface,method,params,invocation):
        global advertising
        if sender==service and method=="Release":
            advertising=False
        invocation.return_value(None)
    def prop(conn,sender,path,iface,key):
        return props[key]
    registration=bus.register_object(AD,info.interfaces[0],release,prop,None)
    require(registration and adapters()[peripheral][MANAGER]["SupportedInstances"]>0,"no advertising slot")
    # BlueZ calls GetAll on this very connection while handling RegisterAdvertisement.
    result=[]
    def registered(conn,reply,data):
        result.append(reply)
    bus.call(service,peripheral,MANAGER,"RegisterAdvertisement",GLib.Variant("(oa{sv})",(AD,{})),
             None,flags,5000,None,registered,None)
    wait(lambda:result,"advertisement registration")
    bus.call_finish(result[0])
    advertising=True
    print("PASS synthetic LE advertisement registered",flush=True)

def scan():
    global discovering
    adapters()
    call(station,ADAPTER,"SetDiscoveryFilter","(a{sv})",({"Transport":GLib.Variant("s","le")},))
    call(station,ADAPTER,"StartDiscovery")
    discovering=True
    wait(lambda:objects()[station][ADAPTER]["Discovering"],"discovery active")
    def found():
        hits=[path for path,node in objects().items() if path.startswith(station+"/dev_")
              and node.get(DEVICE,{}).get("Name")==name and "RSSI" in node[DEVICE]]
        require(len(hits)<=1,"ambiguous synthetic peer")
        return hits[0] if hits else None
    try:
        peer=wait(found,"synthetic name and RSSI",10)
    except RuntimeError:
        tree=adapters()
        nodes=[n[DEVICE] for p,n in tree.items() if p.startswith(station+"/dev_") and DEVICE in n]
        print("FAIL synthetic discovery",len(nodes),"RSSI",sum("RSSI" in n for n in nodes),
              "name",sum(n.get("Name")==name for n in nodes),
              "address",sum(n.get("Address")==tree[peripheral][ADAPTER]["Address"] for n in nodes),
              "advertisements",tree[peripheral][MANAGER].get("ActiveInstances"),flush=True)
        raise
    call(station,ADAPTER,"StopDiscovery")
    discovering=False
    wait(lambda:not objects()[station][ADAPTER]["Discovering"],"discovery stopped")
    print("PASS BlueZ discovery, short local name, RSSI and stop",flush=True)
    return peer

def verified_peer(tree=None):
    if tree is None:
        tree=adapters()
    d=tree.get(peer,{}).get(DEVICE,{})
    addr=tree[peripheral][ADAPTER].get("Address","")
    # An LE name may be updated by GATT after connection. Only allow that
    # after binding the advertised name to both the exact path and address.
    if (advertising and d.get("Adapter")==station and (attempted or d.get("Name")==name) and
            re.fullmatch(r"(?:[0-9A-F]{2}:){5}[0-9A-F]{2}",addr) and addr!="00:00:00:00:00:00"
            and addr!=tree[station][ADAPTER]["Address"] and d.get("Address")==addr
            and peer==station+"/dev_"+addr.replace(":","_")
            and not any(d.get(k) for k in ("Blocked","Paired","Bonded","Trusted"))):
        return d
    return None

def connected():
    d=verified_peer()
    require(d is not None,"peer identity changed")
    return d["Connected"]

def action(method):
    # Keep the same Gio client alive throughout the connection, including
    # callbacks for the test peripheral. No transient busctl owner.
    results=[]
    def complete(_bus,reply,_data):
        results.append(reply)
    bus.call(service,peer,DEVICE,method,None,None,flags,8000,None,complete,None)
    wait(lambda:results,"test "+method,10)
    try:
        bus.call_finish(results[0])
    except GLib.Error:
        return False
    return True

def panel_disconnect():
    # The emulator and its Gio session stay alive while Control Center uses
    # its own BlueZ client. The only Disconnect in this path is the UI's.
    require(connected(),"expected original connected peer")
    call(peer,dbus+".Properties","Set","(ssv)",(DEVICE,"Alias",GLib.Variant("s","MAPLE")))
    wait(lambda:(verified_peer() or {}).get("Alias")=="MAPLE","test alias")
    identity=tuple(objects()[p][ADAPTER]["Address"] for p in (station,peripheral))
    def state():
        require(not (panel/"abort").exists(),"host cancelled panel test")
        tree=adapters()
        require(identity==tuple(tree[p][ADAPTER]["Address"] for p in (station,peripheral)),
                "virtual controller changed during panel test")
        d=verified_peer(tree)
        require(d and d.get("Alias")=="MAPLE" and
                [p for p,n in tree.items() if DEVICE in n and p.startswith(station+"/")]==[peer],
                "panel peer changed or ambiguous")
        require(all(tree[p][ADAPTER]["Powered"] for p in (station,peripheral)),"radio switched off")
        return d["Connected"],tree[station][ADAPTER]["Discovering"]
    def await_host(command,link,seconds=18):
        def poll():
            require(state()==(link,False),"unexpected link or discovery before "+command)
            return (panel/command).exists()
        wait(poll,"host "+command,seconds)
    def scan_is(expected):
        link,scanning=state()
        require(link,"early disconnect during discovery")
        return scanning==expected
    require(state()==(True,False),"initial panel state")
    (panel/"ready").touch()
    await_host("scan",True)
    (panel/"scan-ready").touch()
    wait(lambda:scan_is(True),"desktop StartDiscovery",8)
    started=time.monotonic()
    wait(lambda:scan_is(False),"desktop StopDiscovery",13)
    require(time.monotonic()-started>5,"short desktop discovery")
    print("PASS desktop discovery started and stopped, MAPLE still connected",flush=True)
    (panel/"scanned").touch()
    await_host("arm",True,25)
    (panel/"armed").touch()
    def dropped():
        link,scanning=state()
        require(not scanning,"discovery leaked after action")
        return not link
    wait(dropped,"desktop Disconnect",10)
    await_host("clicked",False,5)
    (panel/"disconnected").touch()
    await_host("finish",False,18)
    print("PASS panel MAPLE Connected=false Powered=true Discovering=false",flush=True)

def link():
    global attempted
    d=verified_peer()
    if not d or d.get("Connected") is not False:
        require(not panel,"no exact unpaired virtual peer binding for panel")
        print("SKIP connection: no exact unpaired virtual peer binding",flush=True)
        return
    attempted=True
    if not action("Connect"):
        if not connected():
            require(not panel,"no unpaired link for panel")
            print("SKIP connection: BlueZ did not establish an unpaired link",flush=True)
            return
        raise RuntimeError("ambiguous Connect result")
    wait(connected,"Connected=true")
    print("PASS Connected=true, unpaired",flush=True)
    if panel:
        panel_disconnect()
    else:
        require(action("Disconnect"),"Disconnect failed")
        wait(lambda:not connected(),"Connected=false")
    attempted=False
    print("PASS Connected=false",flush=True)

def cleanup():
    try:
        if discovering:
            call(station,ADAPTER,"StopDiscovery")
        if attempted and connected():
            require(action("Disconnect"),"cleanup disconnect")
        if advertising:
            call(peripheral,MANAGER,"UnregisterAdvertisement","(o)",(AD,))
    finally:
        if registration:
            bus.unregister_object(registration)
        if process is not None and process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=3)
            except sp.TimeoutExpired:
                process.kill()
                process.wait(timeout=2)
        wait(lambda:not radios() and not any(ADAPTER in i for i in objects().values()),"controller removal")
        if loaded:
            require(quiet("modprobe","-r","hci_vhci"),"VHCI module cleanup")
        no_external()
        print("PASS temporary controllers removed",flush=True)

def stop(*args):
    raise RuntimeError("guest test deadline")

stage="preflight"
process=None
loaded=registration=advertising=discovering=attempted=False
try:
    require(os.geteuid()==0 and socket.gethostname()=="tandem-vm" and Path("/etc/tandem-vm-login.conf").is_file()
            and os.access("/usr/bin/btvirt",os.X_OK),"guest or btvirt missing")
    no_external()
    for unit in ("sddm","bluetooth"):
        require(quiet("systemctl","is-active","--quiet",unit),"missing "+unit)
    require(not radios(),"existing Bluetooth controller")
    require(not any(p.read_text().strip()=="bluetooth" for p in Path("/sys/class/rfkill").glob("*/type")),
            "pre-existing Bluetooth radio")
    # Debian can preload the virtual HCI driver without creating a radio.
    # Leave pre-existing support loaded. No devices are allowed at entry.
    preloaded=Path("/sys/module/hci_vhci").exists()
    if preloaded:
        print("PASS virtual HCI module preloaded, no controllers",flush=True)
    bus=Gio.bus_get_sync(Gio.BusType.SYSTEM,None)
    service=owner()
    require(not any(ADAPTER in i or DEVICE in i for i in objects().values()),"pre-existing BlueZ devices")
    print("PASS offline SDDM, no controllers, no routing",flush=True)
    signal.signal(signal.SIGTERM,stop)
    if panel:
        panel.mkdir(mode=0o700)
    try:
        stage="VHCI"
        if not preloaded:
            loaded=quiet("modprobe","hci_vhci")
        require((preloaded or loaded) and not radios(),"unexpected VHCI setup")
        wait(lambda:Path("/dev/vhci").is_char_device(),"VHCI")
        require(Path("/sys/class/misc/vhci").resolve()==Path("/sys/devices/virtual/misc/vhci") and
                os.stat("/dev/vhci").st_rdev==os.makedev(*map(int,Path("/sys/class/misc/vhci/dev").read_text().split(":"))),
                "expected guest virtual HCI node")
        process=sp.Popen(["/usr/bin/btvirt","-l2"],stdin=sp.DEVNULL,stdout=sp.DEVNULL,stderr=sp.DEVNULL)
        setup()
        stage="advertise"
        advertise()
        stage="scan"
        peer=scan()
        stage="link"
        link()
        stage="cleanup"
    finally:
        try:
            cleanup()
        finally:
            if panel:
                for marker in ("ready","scan","scan-ready","scanned","arm","armed","clicked",
                               "disconnected","finish","abort"):
                    (panel/marker).unlink(missing_ok=True)
                panel.rmdir()
except Exception as error:
    reason=str(error) if type(error) is RuntimeError else type(error).__name__
    if isinstance(error,OSError):
        reason+=" errno="+str(error.errno)
    if isinstance(error,GLib.Error):
        reason=Gio.DBusError.get_remote_error(error) or "D-Bus error"
    print("FAIL",stage,reason,flush=True)
    raise SystemExit(1)
'''


# Short guest-agent calls coordinate with the independent timed fixture.
# A command is accepted only when the guest has reached its preceding step.
SYNC = """
import os,re,sys
from pathlib import Path
token,step=sys.argv[1:]
if os.geteuid()!=0 or not re.fullmatch("[a-f0-9]{16}",token):
    raise SystemExit(2)
root=Path("/run/tandem-qa-bt-"+token)
if root.is_dir() and root.resolve()==root and root.stat().st_uid==0 and root.stat().st_mode & 0o777==0o700:
    after={"scan":"ready","arm":"scanned","clicked":"armed","finish":"disconnected","abort":""}
    if step:
        if step not in after or (after[step] and not (root/after[step]).exists()):
            raise SystemExit(3)
        (root/step).touch(exist_ok=False)
        print("ok")
    else:
        print(" ".join(k for k in ("ready","scan-ready","scanned","armed","disconnected") if (root/k).exists()))
"""


def _exercise_panel(vm, frame, save, click, chord):
    require_fixture(vm)
    if os.environ.get("TANDEM_QA_BT_PANEL")!="1":
        raise RuntimeError("Explicit Bluetooth panel opt-in required")
    if len(frame()) != 1440*900*3:
        raise RuntimeError("Expected 1440x900 login guest")
    helpers = runpy.run_path("tests/guest-review.py")["desktop_checks"]
    _, capture, verify_text, _, _ = helpers(vm, frame, save, click, chord, "bluetooth")
    token = secrets.token_hex(8)

    def qga(method, **kwargs):
        # QEMU accepts only one QGA client. Release it before OCR or sync.
        agent = vm["Channel"]("qga")
        with closing(agent.s), closing(agent.f):
            return agent.call(method, **kwargs)

    def sync(step=""):
        rc, out, _ = vm["execute"](["/usr/bin/python3","-IBc",SYNC,token,step],user=False)
        if rc or (step and step!="abort" and not out.strip()):
            raise RuntimeError("Bluetooth panel handshake failed at "+(step or "poll"))
        return out.decode().split()

    task = qga("guest-exec", path="/usr/bin/timeout",
               arg=["-k","12","110","/usr/bin/python3","-IBc",GUEST,token],
               **{"capture-output":True})
    status = None

    def exited():
        nonlocal status
        if status is None:
            result = qga("guest-exec-status",pid=task["pid"])
            if result["exited"]:
                status = result
                for line in output(status):
                    if line.startswith(("PASS ","FAIL ","SKIP ")):
                        print(line[:120],flush=True)
        return status is not None

    def wait_marker(marker, seconds):
        deadline = time.monotonic()+seconds
        while time.monotonic()<deadline:
            if exited():
                raise RuntimeError("Bluetooth fixture exited before "+marker)
            if marker in sync():
                return
            time.sleep(.18)
        raise RuntimeError("Timeout waiting for Bluetooth "+marker)

    def wait_exit(seconds):
        deadline = time.monotonic()+seconds
        while not exited():
            if time.monotonic()>deadline:
                raise RuntimeError("Bluetooth panel cleanup timeout")
            time.sleep(.25)

    def disconnect_text():
        # Crop the two-character WishButton label without the row description.
        for box in ("1334,277 48x27","1338,280 40x22"):
            try:
                verify_text(box,"断开","chi_sim",7)
                return
            except RuntimeError:
                pass
        raise RuntimeError("Expected visible single-device disconnect button")

    try:
        wait_marker("ready",48)
        click(1327,19)
        click(1197,196)  # Bluetooth detail text, away from its radio button.
        capture("01-details")
        sync("scan")
        wait_marker("scan-ready",5)
        click(1363,216)
        wait_marker("scanned",17)  # Wait for a real discovery interval and StopDiscovery.
        capture("02-connected",.9)
        verify_text("1044,264 230x30","MAPLE",psm=7)
        disconnect_text()
        sync("arm")
        wait_marker("armed",5)
        click(1358,291)
        sync("clicked")
        wait_marker("disconnected",12)
        capture("03-disconnected",1)
        verify_text("1044,237 260x30","已断开","chi_sim",7)
        sync("finish")
        wait_exit(20)
    except BaseException:
        if status is None:
            try:
                sync("abort")
                wait_exit(20)
            except Exception as error:
                print("Panel abort:",type(error).__name__,flush=True)
        raise
    required = {"PASS panel MAPLE Connected=false Powered=true Discovering=false",
                "PASS desktop discovery started and stopped, MAPLE still connected",
                "PASS temporary controllers removed"}
    if status.get("exitcode")!=0 or not required.issubset(output(status)):
        raise RuntimeError("Missing verified Bluetooth panel result or cleanup")


def output(status):
    return base64.b64decode(status.get("out-data","")).decode(errors="replace").splitlines()


def exercise(vm, frame, save, click, chord):
    if os.environ.get("TANDEM_QA_BT_PANEL")=="1":
        return _exercise_panel(vm, frame, save, click, chord)
    require_fixture(vm)
    # A complete round trip can exceed the default 15s guest command limit.
    # Limit the guest process itself, including failed or stalled discovery.
    agent = vm["Channel"]("qga")
    with closing(agent.s), closing(agent.f):
        task = agent.call("guest-exec", path="/usr/bin/timeout",
                          arg=["-k", "12", "65", "/usr/bin/python3", "-IBc", GUEST],
                          **{"capture-output": True})
        deadline = time.monotonic()+85
        while time.monotonic() < deadline:
            status = agent.call("guest-exec-status", pid=task["pid"])
            if status["exited"]:
                break
            time.sleep(.35)
        else:
            raise RuntimeError("Bluetooth fixture timeout")
    lines = output(status)
    for line in lines:
        if line.startswith(("PASS ", "SKIP ", "FAIL ")):
            print(line[:120],flush=True)
    if status.get("exitcode") != 0 or "PASS temporary controllers removed" not in lines:
        raise RuntimeError("Bluetooth fixture failed or cleanup incomplete")
