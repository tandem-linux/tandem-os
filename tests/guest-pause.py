"""Test the VM-only pause handoff in a newly booted disposable login image."""
import json
import os
import re
import runpy
import select
import struct
import subprocess
import sys
import time


def exercise(vm, frame, save, click, chord, guest, viewer, reattach):
    state = vm.get("state")
    if vm.get("action")!="qa-lock-only" or not re.fullmatch(
            r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}", str(state)):
        raise RuntimeError("Expected disposable login desktop")
    helpers=runpy.run_path("tests/guest-review.py")["desktop_checks"]
    run, capture, verify_text, _, _=helpers(vm, frame, save, click, chord, "pause")
    run('test "$(ls /sys/class/net)" = lo && test "$(id -un)" = tandem')
    assert (state/"pause.sock").is_socket() and not (state/"pause.sock").is_symlink()
    boot=guest("cat /proc/sys/kernel/random/boot_id")
    guest(r"""
        test -c /dev/virtio-ports/org.tandem.pause.0
        test -s /etc/systemd/system/systemd-suspend.service.d/50-tandem-vm-pause.conf
        systemctl show -p ExecStart --value systemd-suspend.service | grep -q tandem-vm-pause
        tr '\0' '\n' </proc/$(pgrep -xu tandem tandem-os)/environ | grep -qx 'TANDEM_VM_PAUSE=1'
    """)

    def monitor():
        return vm["Channel"]("qmp",3)

    def status():
        qmp=monitor()
        with qmp.s,qmp.f:
            return qmp.call("query-status")["status"]

    def journal():
        print(guest(r"""
            journalctl -b -u systemd-suspend.service -n 12 --no-pager -o cat
            ps -C tandem-lock,tandem-os -o user,pid,ppid,comm
            stat -Lc '%a %U %G' /dev/virtio-ports/org.tandem.pause.0
        """,optional=True),flush=True)

    def send(events):
        if viewer:
            viewer.send(events)
        else:
            cpu.stdin.write(json.dumps(events).encode()+b"\n")
            cpu.stdin.flush()
            if not select.select([cpu.stdout],[],[],6)[0]:
                raise RuntimeError("No response from CPU viewer")
            size,=struct.unpack("<I",cpu.stdout.read(4))
            assert len(cpu.stdout.read(size))==size
            return size

    def connect_cpu():
        return subprocess.Popen(["flock","-n",str(state/"viewer.lock"),
                                 sys.executable,"-B","vm.py",str(state),"display"],
                                env=dict(os.environ,TANDEM_VIEWER_STATE="1"),
                                stdin=subprocess.PIPE,stdout=subprocess.PIPE)

    def close_cpu():
        cpu.stdin.close()
        cpu.wait(timeout=8)
        cpu.stdout.close()
        assert cpu.returncode==0,"CPU viewer did not close cleanly"

    cpu=None
    try:
        if not viewer:
            cpu=connect_cpu()
            assert send([])>0
        chord("ctrl","alt","w")
        capture("01-welcome",1.2)
        click(154,856)
        capture("02-confirm")
        verify_text("554,371 278x50","虚拟机","chi_sim",7)
        click(715,498)
        capture("03-cancel")
        assert status()=="running" and not vm["vm_pause"].managed(state)
        print("PASS cancelled pause left the guest running",flush=True)
        click(154,856)
        verify_text("554,371 278x50","虚拟机","chi_sim",7)
        click(823,498)
        end=time.monotonic()+16
        while time.monotonic()<end:
            current=status()
            if current=="paused":
                break
            if current!="running":
                raise RuntimeError("Unexpected VM state "+current)
            time.sleep(.3)
        else:
            journal()
            capture("unexpected")
            raise RuntimeError("VM did not pause")
        assert vm["vm_pause"].managed(state)
        print("PASS monitor observed paused vCPUs and a private receipt",flush=True)
        # An ordinary key during the pause must never reach the password field.
        send([dict(type="key",data=dict(down=d,key=dict(type="qcode",data="a"))) for d in (True,False)])
        time.sleep(1.5)
        assert status()=="paused"
        mode=os.environ.get("TANDEM_QA_PAUSE_MODE","viewer")
        assert mode in ("viewer","reattach","detached","command")
        if mode=="detached":
            assert cpu
            close_cpu()
            cpu=None
            time.sleep(1)
            assert status()=="paused"
            print("PASS guest remained paused after viewer closed",flush=True)
        if mode=="reattach":
            assert viewer, "reattach exercises the GPU input thread"
            viewer=reattach()
            time.sleep(1.5)
            assert status()=="paused"
            print("PASS viewer reattached without resuming",flush=True)
        old_clears=viewer.clears if viewer else 0
        if mode in ("command","detached"):
            subprocess.run([sys.executable,"-IB","vm.py",str(state),"wake"],check=True,timeout=14)
            if mode=="detached":
                cpu=connect_cpu()
        else:
            send([{"type":"tandem-wake"}])
        end=time.monotonic()+14
        while status()!="running" or vm["vm_pause"].managed(state):
            assert time.monotonic()<end,"Viewer did not resume its VM"
            time.sleep(.2)
        guest("for i in {1..34}; do test ! -f /run/tandem-vm/awake || break; sleep .2; done")
        journal()
        assert guest("cat /proc/sys/kernel/random/boot_id")==boot
        guest(r"""
            test -f /run/tandem-vm/awake
            ! journalctl -b -k --no-pager -o cat | grep -q 'PM: suspend entry'
            systemctl show -p Result --value systemd-suspend.service | grep -qx success
        """)
        if mode=="reattach":
            assert viewer.frame(), "Expected fresh initial frame"
        elif viewer:
            with viewer.ready:
                assert viewer.ready.wait_for(lambda:viewer.clears>old_clears,timeout=6),"Missing stream reset"
        else:
            assert send([])>0,"Missing full frame after resume"
        print("PASS viewer wake, no guest hardware suspend, same boot and refreshed display",flush=True)
    finally:
        if vm["vm_pause"].managed(state):
            qmp=monitor()
            with qmp.s,qmp.f:
                vm["wake"](qmp)
        if cpu:
            close_cpu()
