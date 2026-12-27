"""BlueZ service acceptance, only inside lab-lock's disposable offline login image.

TANDEM_QA_BT_CONFIRM=1 selects a separate pair of BR/EDR-only btvirt radios.
The initiating agent belongs to the desktop. Only its verified virtual peer
uses the QA agent. No comparison number or challenge frame may be saved.
"""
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
# alive throughout discovery and any pending peer confirmation.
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
interrupt=len(sys.argv)==3 and sys.argv[2]=="interrupt"
confirm=interrupt or (len(sys.argv)==3 and sys.argv[2]=="confirm")
if len(sys.argv)>2 and not confirm:
    raise SystemExit(2)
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
    if not confirm:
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
    call(station,ADAPTER,"SetDiscoveryFilter","(a{sv})",({"Transport":GLib.Variant("s","bredr" if confirm else "le")},))
    call(station,ADAPTER,"StartDiscovery")
    discovering=True
    wait(lambda:objects()[station][ADAPTER]["Discovering"],"discovery active")
    def found():
        tree=objects()
        key,value=("Address",tree[peripheral][ADAPTER]["Address"]) if confirm else ("Name",name)
        hits=[path for path,node in tree.items() if path.startswith(station+"/dev_")
              and node.get(DEVICE,{}).get(key)==value and "RSSI" in node[DEVICE]]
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
              "advertisements",tree[peripheral].get(MANAGER,{}).get("ActiveInstances"),flush=True)
        raise
    call(station,ADAPTER,"StopDiscovery")
    discovering=False
    wait(lambda:not objects()[station][ADAPTER]["Discovering"],"discovery stopped")
    print("PASS BR/EDR discovery, address, RSSI and stop" if confirm else
          "PASS BlueZ discovery, short local name, RSSI and stop",flush=True)
    return peer

def verified_peer(tree=None):
    if tree is None:
        tree=adapters()
    d=tree.get(peer,{}).get(DEVICE,{})
    addr=tree[peripheral][ADAPTER].get("Address","")
    # An LE name may be updated by GATT after connection. Only allow that
    # after binding the advertised name to both the exact path and address.
    if ((advertising or confirm) and d.get("Adapter")==station and (confirm or attempted or d.get("Name")==name) and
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

def prepare_comparison():
    # No LE advertising, no alternative pairing or non-emulated endpoint.
    require(not any(DEVICE in node for node in adapters().values()),"unexpected cached device")
    for path,key,kind,value in ((peripheral,"Alias","s","MAPLE"),(peripheral,"Pairable","b",True),
                                (peripheral,"Discoverable","b",True)):
        if adapters()[path][ADAPTER].get(key)!=value:
            call(path,dbus+".Properties","Set","(ssv)",(ADAPTER,key,GLib.Variant(kind,value)))
        wait(lambda:adapters()[path][ADAPTER].get(key)==value,"peer "+key)

def compare_panel(identity):
    import pwd
    manager="org.bluez.AgentManager1"
    endpoint="/org/tandem/QA/Comparison"
    reverse=peripheral+"/dev_"+identity[0].replace(":","_")
    require(all(re.fullmatch(r"(?:[0-9A-F]{2}:){5}[0-9A-F]{2}",v)
                and v!="00:00:00:00:00:00" for v in identity),"invalid virtual address")
    pending=[]
    failed=[]
    accepted=False
    user=pwd.getpwnam("tandem")
    runtime=Path("/run/user",str(user.pw_uid))
    sockets=[p for p in runtime.glob("wayland-*") if p.is_socket() and p.stat().st_uid==user.pw_uid]
    require(len(sockets)==1 and user.pw_uid!=0,"ambiguous Wayland test session")
    env=dict(XDG_RUNTIME_DIR=str(runtime),WAYLAND_DISPLAY=sockets[0].name,LANG="C.UTF-8",OMP_THREAD_LIMIT="1")
    def read_number(scale):
        # Keep the crop and OCR text in memory inside this guest, never in
        # argv, the marker directory, the QGA response, logs or screenshots.
        def pipe(args,data=b""):
            return sp.run(args,input=data,stdout=sp.PIPE,stderr=sp.DEVNULL,check=True,
                          timeout=3,env=env,user=user.pw_uid,group=user.pw_gid,extra_groups=[]).stdout
        image=pipe(["/usr/bin/grim","-g","600,409 240x64","-s",str(scale),"-"])
        raw=pipe(["/usr/bin/tesseract","stdin","stdout","-l","eng","--psm","7",
                  "-c","tessedit_char_whitelist=0123456789"],image)
        return b"".join(raw.split())
    def state(require_reverse=True):
        require(not failed and not (panel/"abort").exists(),"cancelled or unsupported comparison")
        tree=adapters()
        require(tuple(tree[p][ADAPTER]["Address"] for p in (station,peripheral))==identity and
                all(tree[p][ADAPTER]["Powered"] and not tree[p][ADAPTER]["Discovering"]
                    for p in (station,peripheral)),"pairing radio changed")
        paths={p for p,n in tree.items() if DEVICE in n}
        require(peer in paths and paths<={peer,reverse} and (not require_reverse or reverse in paths),
                "ambiguous pairing endpoints")
        for path,parent,address in ((peer,station,identity[1]),(reverse,peripheral,identity[0])):
            if path not in paths:
                continue
            d=tree[path][DEVICE]
            require(d.get("Adapter")==parent and d.get("Address")==address and d.get("Trusted") is False
                    and not d.get("Blocked") and (path!=peer or d.get("Alias")=="MAPLE"),
                    "pairing identity or trust changed")
        return [tree[p][DEVICE] for p in paths]
    def unpaired(both=True):
        require(not any(d.get("Paired") or d.get("Bonded") for d in state(both)),"premature pairing")
    def reject(invocation):
        invocation.return_dbus_error("org.bluez.Error.Rejected","No matching test comparison")
    def request(conn,sender,path,iface,method,args,invocation):
        if sender!=service or path!=endpoint:
            reject(invocation)
            return
        if method in ("Release","Cancel"):
            failed.append(True)
            invocation.return_value(None)
            return
        if method=="RequestConfirmation" and not accepted and not pending and not failed and (panel/"armed").exists():
            device,number=args.unpack()
            if device==reverse and 0<=number<=999999:
                pending.append((invocation,number))
                return  # Delayed reply, including when the comparison value is zero.
        if method!="AuthorizeService":
            failed.append(True)
        reject(invocation)
    info=Gio.DBusNodeInfo.new_for_xml("""
      <node><interface name="org.bluez.Agent1">
        <method name="RequestConfirmation"><arg type="o"/><arg type="u"/></method>
        <method name="RequestAuthorization"><arg type="o"/></method>
        <method name="AuthorizeService"><arg type="o"/><arg type="s"/></method>
        <method name="RequestPasskey"><arg type="o"/><arg type="u" direction="out"/></method>
        <method name="RequestPinCode"><arg type="o"/><arg type="s" direction="out"/></method>
        <method name="DisplayPasskey"><arg type="o"/><arg type="u"/><arg type="q"/></method>
        <method name="DisplayPinCode"><arg type="o"/><arg type="s"/></method>
        <method name="Cancel"/><method name="Release"/>
      </interface></node>""")
    handle=bus.register_object(endpoint,info.interfaces[0],request,None,None)
    registered=False
    try:
        unpaired(False)
        call("/org/bluez",manager,"RegisterAgent","(os)",(endpoint,"DisplayYesNo"))
        registered=True
        call("/org/bluez",manager,"RequestDefaultAgent","(o)",(endpoint,))
        (panel/"armed").touch()
        def prompted():
            unpaired(False)
            return pending and (panel/"clicked").exists()
        wait(prompted,"incoming DisplayYesNo RequestConfirmation",18)
        unpaired()
        (panel/"prompted").touch()
        def marker(key):
            unpaired()
            return (panel/key).exists()
        wait(lambda:marker("compare"),"visible MAPLE confirmation",9)
        for scale in (3,5):
            number=read_number(scale)
            require(re.fullmatch(rb"[0-9]{6}",number) and number==b"%06d"%pending[0][1],
                    "unreadable or mismatched comparison")
            unpaired()
        print("PASS matching virtual peer and desktop comparison",flush=True)
        (panel/"matched").touch()
        if interrupt:
            # This mode never answers the peer positively. Verify the state
            # before the simulated peer or its controller is torn down.
            wait(lambda:(panel/"locked").exists(),"native lock",12)
            def disconnected():
                tree=adapters()
                require(tuple(tree[p][ADAPTER]["Address"] for p in (station,peripheral))==identity,
                        "unexpected adapter change during lock")
                devices={p:n[DEVICE] for p,n in tree.items() if DEVICE in n}
                require(set(devices)<={peer,reverse} and not any(
                    d.get("Trusted") or d.get("Paired") or d.get("Bonded") for d in devices.values()),
                    "unexpected device or pairing during lock")
                return not any(d.get("Connected") for d in devices.values())
            wait(disconnected,"unpaired original radios to disconnect during lock",9)
            print("PASS native lock ended pending comparison, neither peer paired or trusted",flush=True)
            return
        wait(lambda:marker("approved"),"desktop approval",5)
        unpaired()
        accepted=True
        pending[0][0].return_value(None)
        pending.clear()
        wait(lambda:all(d.get("Paired") is True for d in state()),"both virtual endpoints paired",18)
        (panel/"paired").touch()
        wait(lambda:(panel/"finish").exists() and all(d.get("Paired") for d in state()),"desktop pair result",13)
        print("PASS both virtual peers paired after matching comparison, Trusted=false",flush=True)
        for path,parent in ((peer,station),(reverse,peripheral)):
            if path in adapters():
                call(parent,ADAPTER,"RemoveDevice","(o)",(path,))
    finally:
        if pending:
            reject(pending[0][0])
        if registered:
            call("/org/bluez",manager,"UnregisterAgent","(o)",(endpoint,))
        bus.unregister_object(handle)

def panel_action():
    # The desktop is the only caller of Pair or panel Disconnect.
    linked=not confirm
    require(connected()==linked,"unexpected initial panel link")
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
        require(link==linked,"link changed during discovery")
        return scanning==expected
    require(state()==(linked,False),"initial panel state")
    (panel/"ready").touch()
    await_host("scan",linked)
    (panel/"scan-ready").touch()
    wait(lambda:scan_is(True),"desktop StartDiscovery",8)
    started=time.monotonic()
    wait(lambda:scan_is(False),"desktop StopDiscovery",13)
    require(time.monotonic()-started>5,"short desktop discovery")
    print("PASS desktop discovered the unpaired BR/EDR peer" if confirm else
          "PASS desktop discovery started and stopped, MAPLE still connected",flush=True)
    (panel/"scanned").touch()
    await_host("arm",linked,25)
    if confirm:
        return compare_panel(identity)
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
        panel_action()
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
        if confirm:
            require(all(os.access("/usr/bin/"+name,os.X_OK) for name in ("grim","tesseract"))
                    and b"eng" in sp.check_output(["/usr/bin/tesseract","--list-langs"],
                                                     stderr=sp.STDOUT,timeout=3).splitlines(),"OCR unavailable")
        process=sp.Popen(["/usr/bin/btvirt","-l2"]+(["-B"] if confirm else []),stdin=sp.DEVNULL,stdout=sp.DEVNULL,stderr=sp.DEVNULL)
        setup()
        stage="pairable" if confirm else "advertise"
        if confirm:
            prepare_comparison()
        else:
            advertise()
        stage="scan"
        peer=scan()
        stage="comparison" if confirm else "link"
        if confirm:
            panel_action()
        else:
            link()
        stage="cleanup"
    finally:
        try:
            cleanup()
        finally:
            if panel:
                for marker in ("ready","scan","scan-ready","scanned","arm","armed","clicked",
                               "disconnected","finish","abort","prompted","compare","matched","approved","paired","locked"):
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
    after={"scan":"ready","arm":"scanned","clicked":"armed","finish":"disconnected","abort":"",
           "compare":"prompted","approved":"matched","done":"paired","locked":"matched"}
    if step:
        if step not in after or (after[step] and not (root/after[step]).exists()):
            raise SystemExit(3)
        (root/("finish" if step=="done" else step)).touch(exist_ok=False)
        print("ok")
    else:
        print(" ".join(k for k in ("ready","scan-ready","scanned","armed","disconnected","prompted","matched","paired") if (root/k).exists()))
"""


def _exercise_panel(vm, frame, save, click, chord, lock_during_prompt=None):
    require_fixture(vm)
    confirm = os.environ.get("TANDEM_QA_BT_CONFIRM")=="1"
    interrupt=os.environ.get("TANDEM_QA_BT_LOCK")=="1"
    if interrupt and not (confirm and lock_during_prompt):
        raise RuntimeError("Lock test requires the isolated numeric comparison fixture")
    if not confirm and os.environ.get("TANDEM_QA_BT_PANEL")!="1":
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
               arg=["-k","12","135" if confirm else "110","/usr/bin/python3","-IBc",GUEST,token]+(["interrupt" if interrupt else "confirm"] if confirm else []),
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

    def action_text():
        # Crop the two-character WishButton label without the row description.
        for box in ("1334,277 48x27","1338,280 40x22"):
            try:
                verify_text(box,"配对" if confirm else "断开","chi_sim",7)
                return
            except RuntimeError:
                pass
        raise RuntimeError("Expected visible single-device action")

    try:
        wait_marker("ready",48)
        click(1327,19)
        click(1197,196)  # Bluetooth detail text, away from its radio button.
        if not confirm:
            capture("01-details")
        sync("scan")
        wait_marker("scan-ready",5)
        click(1363,216)
        wait_marker("scanned",17)  # Wait for a real discovery interval and StopDiscovery.
        if confirm:
            time.sleep(.9)
        else:
            capture("02-connected",.9)
        verify_text("1044,264 230x30","MAPLE",psm=7)
        action_text()
        sync("arm")
        wait_marker("armed",5)
        click(1358,291)
        sync("clicked")
        if confirm:
            # Host receives only status markers. The independent peer agent
            # verifies both the virtual endpoints and the actual desktop digits.
            wait_marker("prompted",19)
            time.sleep(.75)
            verify_text("534,350 370x29","MAPLE",psm=7)
            sync("compare")
            wait_marker("matched",9)
            if interrupt:
                def check_locked():
                    sync("locked")
                    wait_exit(20)
                    required={"PASS matching virtual peer and desktop comparison",
                              "PASS native lock ended pending comparison, neither peer paired or trusted",
                              "PASS temporary controllers removed"}
                    if status.get("exitcode")!=0 or not required.issubset(output(status)):
                        raise RuntimeError("Bluetooth comparison did not stop on lock")
                lock_during_prompt(check_locked)
                print("PASS original login session unlocked after interrupted comparison",flush=True)
                return
            click(813,562)
            sync("approved")
            wait_marker("paired",19)
            deadline=time.monotonic()+8
            while True:
                time.sleep(.5)
                try:
                    verify_text("1044,237 260x30","已配对","chi_sim",7)
                    break
                except RuntimeError:
                    if time.monotonic()>=deadline:
                        raise
            sync("done")
        else:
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
    if confirm:
        required = {"PASS desktop discovered the unpaired BR/EDR peer",
                    "PASS matching virtual peer and desktop comparison",
                    "PASS both virtual peers paired after matching comparison, Trusted=false",
                    "PASS temporary controllers removed"}
    if status.get("exitcode")!=0 or not required.issubset(output(status)):
        raise RuntimeError("Missing verified Bluetooth panel result or cleanup")


def output(status):
    return base64.b64decode(status.get("out-data","")).decode(errors="replace").splitlines()


def exercise(vm, frame, save, click, chord, lock_during_prompt=None):
    if os.environ.get("TANDEM_QA_BT_CONFIRM")=="1":
        # Keep old lab-lock runners from automatically saving a challenge
        # screenshot on exception. No screenshots in this entire mode.
        try:
            return _exercise_panel(vm, frame, save, click, chord, lock_during_prompt)
        except Exception as exc:
            label = str(exc) if type(exc) is RuntimeError else type(exc).__name__
            raise SystemExit("FAIL virtual Bluetooth comparison: "+label) from None
    if lock_during_prompt or os.environ.get("TANDEM_QA_BT_LOCK")=="1":
        raise RuntimeError("Bluetooth lock test requires TANDEM_QA_BT_CONFIRM=1")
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
