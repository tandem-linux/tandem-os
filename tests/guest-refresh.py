"""Guest round trips on a real Wayland surface, without routing input to a host window.

TANDEM_QA_REFRESH_REPEATS sets the samples per group (3–120, default 12).
TANDEM_QA_POINTER_BURST=1 adds interleaved 0/32/64-position keypress trials.
"""
import json
import os
import re
import statistics
import time


def repeats():
    raw = os.environ.get("TANDEM_QA_REFRESH_REPEATS", "12")
    if not re.fullmatch("[1-9][0-9]{0,2}", raw) or not 3 <= int(raw) <= 120:
        raise ValueError("TANDEM_QA_REFRESH_REPEATS must be a decimal integer from 3 to 120")
    return int(raw)


def p95(values):
    # Nearest rank, without extrapolation beyond observed samples.
    return sorted(values)[(95*len(values)-1)//100]


# Send each change in one synchronized terminal update. Input is a single key
# via the same QMP path as the interactive GPU viewer. No guest-side clock.
CLIENT = r"""
import os, time, tty
tty.setcbreak(0)
# Wait for Wayland's initial fullscreen configure. Foot starts at 80x24.
for _ in range(100):
    w,h=os.get_terminal_size(1)
    if w>=110 and h>=36:break
    time.sleep(.04)
else:raise RuntimeError("Missing fullscreen configure")
spots=((4,5),(4,w-9),(h-5,w-9))
def display(toggle, which):
    s="\033[?2026h\033[?25l"
    if which is None:
        s+="\033[2J\033[38;2;80;100;125m"
        for row in range(1,h+1):
            s+=f"\033[{row};1H"+(f"  {row:02}   Tango  .   " * w)[:w-1]
        which=range(3)
    color="32;224;185" if toggle else "234;32;76"
    s+="\033[48;2;"+color+"m"
    for j in which:
        y,x=spots[j]
        for i in (y,y+1):
            s+=f"\033[{i};{x}H    "
    os.write(1,(s+"\033[0m\033[?2026l").encode())
display(False,None)
state=False
while True:
    c=os.read(0,1)
    if c not in (b"a",b"b",b"c"):break
    state=not state
    display(state,{b"a":(0,),b"b":(0,1),b"c":(0,2)}[c])
"""


def exercise(vm, frame, save, click, chord, viewer):
    count_per_group = repeats()
    if vm.get("action") != "qa-lock-only" or not re.fullmatch(
            r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}", str(vm.get("state"))):
        raise RuntimeError("Expected disposable login desktop")
    rc, _, err = vm["execute"](["/bin/bash", "-euc", r"""
        test "$(ls /sys/class/net)" = lo && test "$(id -un)" = tandem
        client=$(mktemp "$XDG_RUNTIME_DIR/qa-terminal-XXXXXXXX.py")
        printf '%s' "$1" >"$client"
        # The desktop itself owns a fullscreen surface on workspace 1.
        swaymsg -q workspace number 9
        exec systemd-run --user --quiet --collect --unit=tandem-qa-foot \
            -E WAYLAND_DISPLAY="$WAYLAND_DISPLAY" -E XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" \
            /usr/bin/foot -F -f monospace:size=12 /usr/bin/python3 -IB "$client"
    """, "--", CLIENT])
    if rc:
        raise RuntimeError(err.decode(errors="replace")[-300:])

    def visible(pixels, index, green):
        # Sample the interior, immune to JPEG ringing at edges and font metrics.
        x,y=((0,0),(1210,0),(1210,690))[index]
        found=0
        for row in range(y,y+210,6):
            offset=(row*1440+x)*3
            for i in range(offset,offset+230*3,18):
                if (pixels[i+1]-pixels[i] if green else pixels[i]-pixels[i+1])>120:
                    found+=1
                    if found>=6:
                        return True
        return False

    def wait(last, expected):
        end=time.monotonic()+10
        while time.monotonic()<end:
            with viewer.ready:
                if not viewer.ready.wait_for(lambda:viewer.error or viewer.frames>last, timeout=.5):
                    continue
                if viewer.error:
                    raise RuntimeError(viewer.error)
                last,pixels=viewer.frames,viewer.pixels
                size=viewer.wire_bytes
            if pixels and all(visible(pixels,i,c) for i,c in enumerate(expected)):
                return last,size
        _, log, _ = vm["execute"](["/bin/bash","-c", """
            swaymsg -t get_tree | python3 -IBc 'import json,sys
def show(n):
    print(n.get("type"),n.get("app_id"),n.get("fullscreen_mode"),n.get("focused"))
    for child in n.get("nodes",[]):show(child)
show(json.load(sys.stdin))'
            systemctl --user show tandem-qa-foot.service -p ActiveState
        """])
        print(log.decode(errors="replace")[-900:], flush=True)
        raise RuntimeError(f"Terminal did not show expected marks {expected}")

    wait(-1,(False,False,False))
    time.sleep(.5)
    save("refresh-terminal",frame())
    print("Samples per group",count_per_group,"P95 nearest rank",
          "(sample maximum)" if count_per_group<20 else "",flush=True)
    for key, name in (("a","single"),("b","same-row"),("c","diagonal")):
        records=[]
        for i in range(count_per_group):
            with viewer.ready:
                start,prior=viewer.frames,viewer.wire_bytes
            expected=(i%2==0,i%2==0 and key=="b",i%2==0 and key=="c")
            stamp=time.perf_counter()
            chord(key)
            received,size=wait(start,expected)
            records.append((received-start,size-prior,round((time.perf_counter()-stamp)*1000,2)))
            time.sleep(.06)
        print("Refresh",name,"packets,bytes,ms",json.dumps(records),flush=True)
        print("Median",name,*map(statistics.median,zip(*records)),flush=True)
        print("P95",name,"ms",p95([r[2] for r in records]),flush=True)
        if count_per_group % 2:
            # Start every geometry with three red marks. For odd sample
            # counts, reset the previous geometry with an unmeasured key.
            with viewer.ready:
                start=viewer.frames
            chord(key)
            wait(start,(False,False,False))
            time.sleep(.06)
            print("Excluded one reset after",name,flush=True)
    if os.environ.get("TANDEM_QA_POINTER_BURST")=="1":
        # Simulate a pipe already containing a burst of complete pointer
        # positions. Time through the next key's verified pixels, alternating
        # with an ordinary empty-queue control on the very same guest.
        def form(count):
            lines=[]
            for n in range(count):
                lines.append([{"type":"abs","data":{"axis":"x","value":12000+n*101}},
                              {"type":"abs","data":{"axis":"y","value":15000+n*31}}])
            lines.append([{"type":"key","data":{"down":down,"key":{"type":"qcode","data":"a"}}}
                          for down in (True,False)])
            return b"".join(json.dumps(line,separators=(",",":")).encode()+b"\n" for line in lines)
        samples={0:[],32:[],64:[]}
        traffic={n:[] for n in samples}
        batches={n:form(n) for n in samples}
        sequence=list(samples)
        green=False
        for _ in range(count_per_group):
            for count in sequence:
                green=not green
                with viewer.ready:
                    start,prior=viewer.frames,viewer.wire_bytes
                stamp=time.perf_counter()
                viewer.proc.stdin.write(batches[count])
                viewer.proc.stdin.flush()
                received,size=wait(start,(green,False,False))
                samples[count].append(round((time.perf_counter()-stamp)*1000,2))
                traffic[count].append((received-start,size-prior))
                time.sleep(.08)
            sequence=sequence[1:]+sequence[:1]
        for count,values in samples.items():
            print("Pointer burst",count,"median_ms",statistics.median(values),"samples",json.dumps(values),flush=True)
            print("P95 after",count,"positions, ms",p95(values),flush=True)
            print("Median after",count,"positions, packets,bytes",
                  *map(statistics.median,zip(*traffic[count])),flush=True)
        print("PASS",sum(map(len,samples.values())),
              "interleaved keypresses verified by terminal pixels after 0/32/64 positions",
              "(pointer coordinates not measured)",flush=True)
    chord("q")
    assert vm["execute"](["swaymsg","-q","workspace","number","1"])[0]==0
    print("PASS",3*count_per_group,"timed terminal updates, all three marks checked after each key",flush=True)
