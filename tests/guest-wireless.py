"""Control Center on two synthetic radios in lab-lock's offline SDDM fixture."""
import base64
from contextlib import closing
import os
from pathlib import Path
import re
import runpy
import secrets
import string
import time


def require_fixture(vm):
    state = vm.get("state")
    if not (vm.get("action") == "qa-lock-only" and os.environ.get("TANDEM_VM_LOGIN") == "sddm"
            and os.environ.get("TANDEM_VM_NETWORK") == "none"
            and os.environ.get("TANDEM_QA_DESKTOP") == "wireless"
            and re.fullmatch(r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}", str(state))
            and os.environ.get("TANDEM_VM_STATE_DIR") == str(state) and state.resolve() == state
            and state.stat().st_uid == os.geteuid() and state.stat().st_mode & 0o777 == 0o700
            and (state/"path").read_text() == str(state/"run")+"\n"):
        raise RuntimeError("Expected lab-lock's disposable offline SDDM fixture")
    # lab-lock already checked the QMP overlay and KVM. Also check the
    # actual launch arguments of this one QEMU, not just the requested mode.
    pid = (state/"qemu.pid").read_text().strip()
    if not re.fullmatch(r"[1-9][0-9]*", pid):
        raise RuntimeError("Missing test QEMU")
    proc = Path("/proc")/pid
    if proc.stat().st_uid != os.geteuid() or (proc/"exe").resolve().name != "qemu-system-x86_64":
        raise RuntimeError("Unexpected test process")
    args = (proc/"cmdline").read_bytes().decode().split("\0")
    if (args.count("-nic") != 1 or args[args.index("-nic")+1] != "none"
            or any(arg in ("-net", "-netdev") or arg.startswith(("vfio-", "usb-host")) for arg in args)
            or f"unix:{state}/qmp.sock,server=on,wait=off" not in args
            or not any(arg.startswith(f"file={state}/run/session.qcow2,") for arg in args)):
        raise RuntimeError("Expected only the disposable -nic none guest")


# These snippets are passed only to lab-lock's root guest-exec helper. Never
# run a network tool on the host or use a configured network as a fixture.
BASE = r"""
    set -o pipefail
    export LC_ALL=C
    test "$(id -u)" = 0
    test "$(hostname)" = tandem-vm
    test -f /etc/tandem-vm-login.conf
    systemctl is-active --quiet sddm.service
    grep -qx 'enabled=false' /etc/NetworkManager/conf.d/90-tandem-vm.conf
    test "$(cat /proc/sys/net/ipv4/ip_forward)" = 0
    test "$(cat /proc/sys/net/ipv6/conf/all/forwarding)" = 0
    test -z "$(ip -4 route show default)"
    test -z "$(ip -6 route show default)"
    nm=org.freedesktop.NetworkManager
    manager=/org/freedesktop/NetworkManager
    get() {
        busctl --system --timeout=2 get-property "$nm" "$1" "$nm$2" "$3" | cut -d' ' -f2- | tr -d '"'
    }
"""

RADIOS = r"""
    tmp=$1
    tag=${tmp##*/}
    conf=/run/systemd/network/10-$tag.network
    test -d "$tmp" && test ! -L "$tmp" || exit 1
    test "$(stat -c %u:%a "$tmp")" = 0:700
    phys=(/sys/class/ieee80211/phy*)
    test "${#phys[@]}" = 2
    for phy in "${phys[@]}"; do
        [[ $(readlink -f "$phy") == */mac80211_hwsim/hwsim*/ieee80211/phy* ||
           $(readlink -f "$phy/device/driver/module") == /sys/module/mac80211_hwsim ]] || exit 1
    done
    for nic in /sys/class/net/*; do
        case "${nic##*/}" in
            lo) ;;
            hwsim0) test "$(cat "$nic/type")" = 803 ;;
            *) [[ $nic/phy80211 -ef ${phys[0]} || $nic/phy80211 -ef ${phys[1]} ]] || exit 1 ;;
        esac
    done
"""


def configure_personal(vm, tmp):
    # Use only a fresh fixture. Do not pass it in argv, return it from the
    # guest, or include it in errors or screenshots.
    sample = "".join(secrets.choice(string.ascii_lowercase) for _ in range(20))
    setup = BASE+RADIOS+r"""
        umask 077
        IFS= read -r sample
        [[ $sample =~ ^[a-z]{20}$ ]]
        cat >"$tmp/ap.conf" <<EOF
ctrl_interface=$tmp
p2p_disabled=1
freq_list=2412
ap_scan=2
network={
    ssid="MAPLE"
    mode=2
    frequency=2412
    key_mgmt=WPA-PSK
    proto=RSN
    pairwise=CCMP
    psk="$sample"
}
EOF
    """
    agent = vm["Channel"]("qga")
    with closing(agent.s), closing(agent.f):
        task = agent.call("guest-exec", path="/bin/bash", arg=["-euc", setup, "--", tmp],
                          **{"input-data":base64.b64encode((sample+"\n").encode()).decode(),
                             "capture-output":False})
        deadline = time.monotonic()+10
        while time.monotonic() < deadline:
            result = agent.call("guest-exec-status", pid=task["pid"])
            if result.get("exited"):
                if result.get("exitcode") == 0:
                    return sample
                break
            time.sleep(.1)
    raise RuntimeError("Could not configure the disposable WPA2 radio")


# Inspect the compositor through the guest user's bus environment. The test
# never launches, moves or focuses an agent window. Return only opaque IDs.
SURFACE = r"""
python3 -IB - <<'PY'
import json,os,subprocess
from pathlib import Path
def visit(node):
    if node.get("pid"):
        yield node
    for child in node.get("nodes",[])+node.get("floating_nodes",[]):
        yield from visit(child)
def exe(node):
    return os.path.realpath("/proc/%d/exe"%node["pid"])
def check():
    windows=list(visit(json.loads(subprocess.check_output(
        ["/usr/bin/swaymsg","-r","-t","get_tree"],timeout=3))))
    desktops=[n for n in windows if exe(n)=="/opt/tandem/tandem-os"]
    if len(desktops)!=1:
        return
    desktop=desktops[0]
    visible=[n for n in windows if n.get("visible") and n is not desktop]
    identity="%d:%d"%(desktop["pid"],desktop["id"])
    if not visible and desktop.get("focused") and desktop.get("visible") and desktop.get("fullscreen_mode")==1:
        return identity
    if len(visible)!=1 or desktop.get("focused"):
        return
    agent=visible[0]
    if (not agent.get("focused") or agent.get("app_id")!="nm-applet" or exe(agent)!="/usr/bin/nm-applet"
            or any(n.get("focused") and n is not agent for n in windows)):
        return
    proc=Path("/proc")/str(agent["pid"])
    if proc.stat().st_uid!=os.getuid() or (Path("/proc")/str(desktop["pid"])).stat().st_uid!=os.getuid():
        return
    parent=next(line for line in (proc/"status").read_text().splitlines() if line.startswith("PPid:"))
    if int(parent.split()[1])==desktop["pid"]:
        return identity+":%d:%d"%(agent["pid"],agent["id"])
try:
    print(check() or "")
except FileNotFoundError:
    pass
PY
"""


def exercise(vm, frame, save, click, chord, lock_during_prompt):
    require_fixture(vm)
    personal = os.environ.get("TANDEM_QA_WIFI_PERSONAL") == "1"
    long_lock = os.environ.get("TANDEM_QA_WIFI_LONG_LOCK") == "1"
    if long_lock and not personal:
        raise RuntimeError("Long lock requires the disposable WPA2 fixture")

    def guest(script, *args):
        # Report only which fixture assertion failed, not guest output.
        guard = 'set -E; trap \'echo "fixture:$LINENO" >&2\' ERR\n'
        code, out, err = vm["execute"](["/bin/bash","-euc",guard+script,"--",*args], user=False)
        if code:
            lines = [int(n)-2 for n in re.findall(rb"fixture:(\d+)",err)]
            failed = [script.splitlines()[n].strip() for n in lines if 0 <= n < len(script.splitlines())]
            if not personal and args and re.fullmatch(r"/run/tandem-qa-wifi-[A-Za-z0-9]{8}",args[0]):
                _, info, _ = vm["execute"](["/bin/bash","-c",r"""
                    tag=${1##*/}
                    if test -e "$1/devices"; then
                        read -r dev sta ap <"$1/devices"
                        wpa_cli -p "$1" -i "$ap" status 2>/dev/null | grep -E '^(mode|wpa_state|freq)='
                        ip -br link show dev "$ap"
                    fi
                    journalctl --no-pager -o cat -b -u "$tag.service" -n 8
                ""","--",args[0]],user=False)
                print(info.decode(errors="replace")[-720:],flush=True)
            raise RuntimeError("Radio fixture failed "+str(code)+" "+str(failed[:2]))
        return out.decode().strip()
    helpers = runpy.run_path("tests/guest-review.py")["desktop_checks"]
    run, capture, verify_text, _, _ = helpers(vm, frame, save, click, chord, "wireless")

    def wait_surface(desktop=None, dialog=False):
        deadline = time.monotonic()+12
        while time.monotonic() < deadline:
            token = run(SURFACE)
            if dialog:
                if re.fullmatch(re.escape(desktop)+r":\d+:\d+", token):
                    return token
            elif re.fullmatch(r"\d+:\d+", token) and (not desktop or token == desktop):
                return token
            time.sleep(.2)
        # Print compositor state, never window titles or field contents.
        print(run(r"""
            python3 -IB - <<'PY'
import json,subprocess
def visit(n):
    if n.get("pid") or n.get("focused") or n.get("type")=="workspace":
        print(n.get("type"),n.get("id"),n.get("app_id") in ("tandem-os","nm-applet"),
              "visible",n.get("visible"),"focus",n.get("focused"),"fullscreen",n.get("fullscreen_mode"))
    for c in n.get("nodes",[])+n.get("floating_nodes",[]):visit(c)
visit(json.loads(subprocess.check_output(["swaymsg","-r","-t","get_tree"],timeout=3)))
PY
        """),flush=True)
        raise RuntimeError("Expected focused system Wi-Fi dialog" if dialog else "Desktop did not return to fullscreen")

    if personal:
        guest(BASE+r"""
            grep -Fxq 'TANDEM_WIFI_AGENT=1' /etc/tandem-vm-login.conf
            test -x /usr/bin/nm-applet
        """)
        desktop = wait_surface()
    tmp = guest(BASE+r"""
        test "$(ls /sys/class/net)" = lo
        test ! -d /sys/module/mac80211_hwsim
        test -z "$(ls /sys/class/ieee80211 2>/dev/null || :)"
        for f in /sys/class/rfkill/*/type; do
            if test -f "$f"; then test "$(cat "$f")" != wlan; fi
        done
        for cmd in ip modprobe wpa_supplicant wpa_cli networkctl nmcli; do command -v "$cmd" >/dev/null; done
        test "$(get "$manager" '' NetworkingEnabled)" = true
        mktemp -d /run/tandem-qa-wifi-XXXXXXXX
    """)
    if not re.fullmatch(r"/run/tandem-qa-wifi-[A-Za-z0-9]{8}", tmp):
        raise RuntimeError("Unexpected wireless scratch path")
    print("PASS -nic none, loopback only, no WLAN hardware, forwarding or default route", flush=True)

    def observe():
        # No nmcli wifi list (which can itself initiate a scan). All reads
        # are from the two synthetic devices and the active test profile.
        return guest(BASE+RADIOS+r"""
            read -r dev sta ap < "$tmp/devices"
            radio=$(get "$manager" '' WirelessEnabled)
            state=$(get "$dev" .Device State)
            scan=$(get "$dev" .Device.Wireless LastScan)
            active=$(get "$dev" .Device.Wireless ActiveAccessPoint)
            if [[ $state == 100 ]]; then
                test "$(get "$active" .AccessPoint HwAddress | tr A-F a-f)" = "$(cat /sys/class/net/"$ap"/address)"
                test "$(get "$active" .AccessPoint Ssid)" = '5 77 65 80 76 69'
                test "$(get "$dev" .Device Dhcp4Config)" != /
                ip -4 -o addr show dev "$sta" | grep -q ' inet 192\.0\.2\.10/24 '
                ac=$(get "$dev" .Device ActiveConnection)
                profile=$(get "$ac" .Connection.Active Connection)
                flags=$(get "$profile" .Settings.Connection Flags)
                (( flags & 4 ))  # NM_SETTINGS_CONNECTION_FLAG_VOLATILE
                perms=$(nmcli -e no -g connection.permissions connection show path "$profile")
                [[ $perms == user:tandem || $perms == user:tandem: ]]
                if [[ $2 == personal ]]; then
                    test "$(nmcli -g connection.autoconnect connection show path "$profile")" = no
                    test "$(nmcli -g 802-11-wireless-security.key-mgmt connection show path "$profile")" = wpa-psk
                    secret_flags=$(nmcli -g 802-11-wireless-security.psk-flags connection show path "$profile")
                    [[ $secret_flags == 2 || $secret_flags == "2 ("*")" ]]
                fi
                printf '%s\n' "$profile" > "$tmp/profile"
                echo "$radio $state $scan active"
            else
                echo "$radio $state $scan $active"
            fi
        """, tmp, "personal" if personal else "open").split()

    def wait_for(label, test, seconds=16):
        deadline = time.monotonic()+seconds
        previous = None
        while time.monotonic() < deadline:
            radio, state, scan, active = observe()
            if previous!=state:
                previous=state
                print("Test station state",state,flush=True)
            if test(radio, state, int(scan), active):
                print("PASS", label, "WirelessEnabled", radio, "state", state, "LastScan", scan, flush=True)
                return int(scan)
            time.sleep(.45)
        if personal:
            raise RuntimeError("NetworkManager did not confirm "+label)
        capture("before-cleanup",.1)
        print(guest(BASE+RADIOS+r"""
            journalctl --no-pager -o cat -b -u NetworkManager -u systemd-networkd -u "$tag.service" -n 24
        """,tmp),flush=True)
        raise RuntimeError("NetworkManager did not confirm "+label)

    def disconnected(radio, state, scan, active):
        return radio == "true" and state == "30" and active == "/"

    def verify_prompt():
        token = wait_surface(desktop, dialog=True)
        # Only the currently activating connection to our own second hwsim
        # radio can receive fixture input, even on a delayed dialog.
        guest(BASE+RADIOS+r"""
            read -r dev sta ap < "$tmp/devices"
            ac=$(get "$dev" .Device ActiveConnection)
            test "$ac" != /
            test "$(get "$ac" .Connection.Active State)" = 1
            point=$(get "$ac" .Connection.Active SpecificObject)
            test "$point" != /
            test "$(get "$point" .AccessPoint Ssid)" = '5 77 65 80 76 69'
            test "$(get "$point" .AccessPoint HwAddress | tr A-F a-f)" = "$(cat /sys/class/net/"$ap"/address)"
            (( $(get "$point" .AccessPoint RsnFlags) & 256 ))
        """, tmp)
        if run(SURFACE) != token:
            raise RuntimeError("System Wi-Fi dialog changed during verification")
        return token

    try:
        guest(BASE+r"""
            test "$(ls /sys/class/net)" = lo
            test ! -d /sys/module/mac80211_hwsim
            modprobe mac80211_hwsim radios=2
            touch "$1/loaded"
            udevadm settle --timeout=5
        """, tmp)
        # Mirror SystemServices::readAdapters' order, leaving the first Wi-Fi
        # device to NetworkManager. The second one is the synthetic AP only.
        guest(BASE+RADIOS+r"""
            for _ in {1..20}; do
                wifi=()
                for dev in $(get "$manager" '' Devices | cut -d' ' -f2-); do
                    if [[ $(get "$dev" .Device DeviceType) == 2 ]]; then wifi+=("$dev"); fi
                done
                [[ ${#wifi[@]} == 2 ]] && break
                sleep .25
            done
            test "${#wifi[@]}" = 2
            sta=$(get "${wifi[0]}" .Device Interface)
            ap=$(get "${wifi[1]}" .Device Interface)
            [[ $sta =~ ^[a-zA-Z0-9_-]+$ && $ap =~ ^[a-zA-Z0-9_-]+$ ]] || exit 1
            test -d "/sys/class/net/$sta/phy80211"
            test -d "/sys/class/net/$ap/phy80211"
            [[ ! /sys/class/net/$sta/phy80211 -ef /sys/class/net/$ap/phy80211 ]] || exit 1
            busctl --system set-property "$nm" "${wifi[1]}" "$nm.Device" Managed b false
            test "$(get "${wifi[1]}" .Device Managed)" = false
            printf '%s %s %s\n' "${wifi[0]}" "$sta" "$ap" > "$tmp/devices"
        """, tmp)
        wait_for("managed simulated station", disconnected)
        if personal:
            sample = configure_personal(vm, tmp)
        else:
            guest(BASE+RADIOS+r"""
                cat > "$tmp/ap.conf" <<EOF
ctrl_interface=$tmp
p2p_disabled=1
freq_list=2412
ap_scan=2
network={
    ssid="MAPLE"
    mode=2
    frequency=2412
    key_mgmt=NONE
}
EOF
            """, tmp)
        guest(BASE+RADIOS+r"""
            read -r dev sta ap < "$tmp/devices"
            systemd-run --quiet --unit="$tag" --collect --service-type=exec -p RuntimeMaxSec="$2" \
                /usr/sbin/wpa_supplicant -Dnl80211 -i "$ap" -c "$tmp/ap.conf"
            for _ in {1..30}; do
                if wpa_cli -p "$tmp" -i "$ap" status 2>/dev/null | grep -qx 'mode=AP'; then break; fi
                sleep .2
            done
            wpa_cli -p "$tmp" -i "$ap" status | grep -qx 'mode=AP'
            cat > "$tmp/ap.network" <<EOF
[Match]
Name=$ap
[Network]
Address=192.0.2.1/24
DHCPServer=yes
ConfigureWithoutCarrier=yes
IPv6AcceptRA=no
LinkLocalAddressing=no
IPv4Forwarding=no
IPv6Forwarding=no
[DHCPServer]
PoolOffset=10
PoolSize=1
EmitRouter=no
EmitDNS=no
EmitNTP=no
EOF
            mkdir -p /run/systemd/network
            # networkd runs unprivileged and cannot traverse the private
            # control directory. Publish only the synthetic IP configuration.
            chmod 0644 "$tmp/ap.network"
            ln "$tmp/ap.network" "$conf"
            if systemctl is-active --quiet systemd-networkd; then
                networkctl reload
            else
                touch "$tmp/networkd"
                systemctl start systemd-networkd
            fi
            for _ in {1..20}; do
                ip -4 -o addr show dev "$ap" | grep -q ' inet 192\.0\.2\.1/24 ' && break
                sleep .2
            done
            ip -4 -o addr show dev "$ap" | grep -q ' inet 192\.0\.2\.1/24 '
        """, tmp, "330" if long_lock else "180")
        print("PASS synthetic MAPLE AP and DHCP on the second hwsim radio only", flush=True)
        click(1327, 19)
        click(1197, 151)
        capture("01-details")
        before = wait_for("initial disconnected radio", disconnected)
        # An initial scan can already be in flight when the AP starts. In
        # that case wait for the next complete scan from the control panel.
        for attempt in range(3):
            click(1363, 216)
            before = wait_for("fresh scan", lambda r, s, scan, a: scan > before and disconnected(r, s, scan, a))
            time.sleep(1)
            points=guest(BASE+RADIOS+r"""
                read -r dev sta ap < "$tmp/devices"
                wpa_cli -p "$tmp" -i "$ap" status | grep -E '^(mode|wpa_state|freq)='
                get "$dev" .Device.Wireless AccessPoints | cut -d' ' -f1
            """,tmp)
            print("Simulated AP and count",points.replace("\n"," "),flush=True)
            if points.splitlines()[-1]=="1":break
            time.sleep(2)
        capture("02-scan", 1.2)
        verify_text("1044,264 230x30", "MAPLE", psm=7)
        click(1353, 291)
        if personal:
            verify_prompt()
            # Check the translated label in memory before any fixture input.
            verify_text("434,325 572x250", "密码", "chi_sim", 6)
            print("PASS localized system password prompt", flush=True)
            chord("esc")
            wait_for("cancelled without a connection", disconnected)
            wait_surface(desktop)
            guest(BASE+RADIOS+r"""
                read -r dev sta ap < "$tmp/devices"
                test "$(get "$dev" .Device ActiveConnection)" = /
            """, tmp)
            print("PASS cancelled system prompt, disconnected, original fullscreen desktop", flush=True)
            time.sleep(.8)
            verify_text("1044,264 230x30", "MAPLE", psm=7)
            click(1353, 291)
            token = verify_prompt()
            # On Wayland the password entry can lack initial keyboard focus.
            # Explicitly click the empty input, away from its reveal control.
            click(703, 472)
            # Never capture the agent window, including failed submissions.
            for key in sample:
                if run(SURFACE) != token:
                    raise RuntimeError("System Wi-Fi dialog lost focus")
                chord(key)
            del key, sample
            if run(SURFACE) != token:
                raise RuntimeError("System Wi-Fi dialog changed before submission")
            chord("ret")
        wait_for("MAPLE, volatile profile, DHCP 192.0.2.10/24",
                 lambda r, s, _, a: (r, s, a) == ("true", "100", "active"), 32)
        if personal:
            wait_surface(desktop)
            print("PASS WPA2, NOT_SAVED, autoconnect disabled, original fullscreen desktop", flush=True)
        capture("03-connected", 1.6)
        verify_text("1094,139 216x36", "MAPLE", psm=7)
        click(1353, 291)
        wait_for("disconnected without disabling Wi-Fi", disconnected)
        capture("04-disconnected", 1.4)
        guest(BASE+RADIOS+r"""
            profile=$(cat "$tmp/profile")
            [[ $profile =~ ^/org/freedesktop/NetworkManager/Settings/[0-9]+$ ]]
            profiles=$(get "$manager/Settings" .Settings Connections)
            [[ " $profiles " != *" $profile "* ]]
        """,tmp)
        print("PASS private profile for tandem removed on disconnect",flush=True)
        click(1357, 158)
        wait_for("Wi-Fi off", lambda r, s, _, a: r == "false" and s != "100" and a == "/")
        capture("05-off")
        click(1357, 158)
        wait_for("Wi-Fi on without auto-join", disconnected)
        capture("06-on")
        if personal:
            def check_abandoned():
                wait_for("abandoned pending activation when locked", disconnected)
                guest(BASE+RADIOS+r"""
                    read -r dev sta ap < "$tmp/devices"
                    test "$(get "$dev" .Device ActiveConnection)" = /
                    if pgrep -xu tandem nm-applet >/dev/null; then exit 1; fi
                """,tmp)

            def check_locked():
                check_abandoned()
                if long_lock:
                    # lab-lock confirms the same locker still owns the session
                    # after this callback, past the former 105-second cutoff.
                    time.sleep(110)
                    check_abandoned()

            before = wait_for("station ready for second scan",disconnected)
            click(1363,216)
            wait_for("new scan before external lock",lambda r,s,n,a:n>before and disconnected(r,s,n,a))
            time.sleep(1.6)
            verify_text("1044,264 230x30", "MAPLE", psm=7)
            click(1353,291)
            verify_prompt()
            lock_during_prompt(check_locked)
            wait_surface(desktop)
            wait_for("still disconnected after unlock",disconnected)
            if run(SURFACE) != desktop:
                raise RuntimeError("Desktop focus or fullscreen changed after unlock")
            print("PASS no dialog on return, authenticated desktop fullscreen",flush=True)
        chord("esc")
    finally:
        guest(r"""
            tmp=$1
            tag=${tmp##*/}
            conf=/run/systemd/network/10-$tag.network
            test -d "$tmp" && test ! -L "$tmp" || exit 1
            if test -e "$tmp/ap.conf"; then systemctl stop "$tag.service" 2>/dev/null || :; fi
            if [[ $conf -ef $tmp/ap.network ]]; then
                rm -- "$conf"
                if test -f "$tmp/networkd"; then
                    systemctl stop systemd-networkd.socket systemd-networkd.service
                else
                    networkctl reload
                fi
            fi
            if test -f "$tmp/loaded"; then modprobe -r mac80211_hwsim; fi
            rm -f -- "$tmp"/{ap.conf,ap.network,devices,loaded,networkd,profile}
            rmdir -- "$tmp"
            test "$(ls /sys/class/net)" = lo
        """, tmp)
