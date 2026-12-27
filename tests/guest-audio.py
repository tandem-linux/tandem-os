"""Exercise the output picker with a private HDA card and a guest PipeWire sink."""
import re
import time


def exercise(vm, frame, save, click, chord):
    if vm.get("action") != "qa-lock-only" or not re.fullmatch(
            r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}", str(vm.get("state"))):
        raise RuntimeError("Expected a disposable login test")

    def run(program, *args):
        rc, out, err = vm["execute"](["/bin/bash", "-euc", program, "--", *args])
        if rc:
            raise RuntimeError(f"Audio check failed ({rc}): {err.decode(errors='replace')[-500:]}")
        return out.decode().strip()

    def route(name):
        # Send only silence to the guest. Confirm a new stream without an
        # explicit destination is actually connected to the selected sink.
        print(run(r"""
            python3 -IB - "$1" <<'PY'
import json, re, subprocess, sys, time
def read(*args):
    return subprocess.check_output(args,text=True,timeout=2).strip()
name=sys.argv[1]
for attempt in range(22):
    actual=read("pactl","get-default-sink")
    if actual==name and ('node.name = "' + name + '"') in read("wpctl","inspect","@DEFAULT_AUDIO_SINK@"):
        break
    time.sleep(.12)
else:
    raise RuntimeError(f"Default should be {name}, got {actual}")
sink,=[s["index"] for s in json.loads(read("pactl","-f","json","list","sinks")) if s["name"]==name]
with open("/dev/zero","rb") as source:
    player=subprocess.Popen(["pacat","--playback","--raw","--rate=8000","--channels=1",
                             "--format=s16le","--stream-name=TandemRouteCheck"],stdin=source)
    try:
        for attempt in range(20):
            streams=json.loads(read("pactl","-f","json","list","sink-inputs"))
            found=[s["sink"] for s in streams if s["properties"].get("media.name")=="TandemRouteCheck"]
            if found==[sink]:break
            time.sleep(.1)
        else: raise RuntimeError(f"Expected sink {sink}, observed {found}")
    finally:
        player.terminate()
        player.wait(timeout=2)
print("PASS new silent audio stream on",name,"index",sink)
PY
        """, name), flush=True)

    def choose():
        # Require the action label in the narrow right column. The order of
        # sinks can change when the default changes or a device reappears.
        y = run(r"""
            python3 -IB - <<'PY'
import csv,io,subprocess
for scale in (3,5):
    data=subprocess.check_output(["grim","-g","1310,260 90x145","-s",str(scale),"-"])
    raw=subprocess.check_output(["tesseract","stdin","stdout","-l","chi_sim","--psm","6","tsv"],
                                input=data,timeout=5).decode()
    words=[w for w in csv.DictReader(io.StringIO(raw),delimiter="\t",quoting=csv.QUOTE_NONE) if w["text"]]
    if "使用" not in "".join(w["text"] for w in words):continue
    ys=[260+(int(w["top"])+int(w["height"])//2)//scale for w in words if w["text"] in ("使","用","使用")]
    if ys and max(ys)-min(ys)<10:
        print(sum(ys)//len(ys))
        break
else: raise RuntimeError("Unable to identify a unique output action")
PY
        """)
        click(1356, int(y))
        time.sleep(.7)

    original = run(r"""
        test "$(id -un)" = tandem
        test "$(ls /sys/class/net)" = lo
        pactl info | grep -q PipeWire
        for i in {1..24}; do
            sink=$(pactl get-default-sink)
            if [[ $sink == alsa_output.* ]]; then echo "$sink"; exit 0; fi
            sleep .2
        done
        exit 1
    """)
    secondary = "tandem_qa_headphones"
    module = run('pactl load-module module-null-sink "sink_name=$1" sink_properties=device.description=QA_Headphones', secondary)
    if not module.isdigit():
        raise RuntimeError("Missing test module")
    try:
        run('pactl set-default-sink "$1"', original)
        route(original)
        click(1327, 19)
        time.sleep(1)
        save("audio-01-control", frame())
        click(1395, 307)
        time.sleep(1)
        save("audio-02-outputs", frame())
        choose()
        route(secondary)
        save("audio-03-headphones", frame())
        choose()
        route(original)
        save("audio-04-speakers", frame())
        choose()
        route(secondary)
    finally:
        run('pactl unload-module "$1"', module)
    route(original)
    time.sleep(6.6)
    save("audio-05-reconnected", frame())
    chord("esc")
    print("PASS default audio output, two-way switching and unplug fallback", flush=True)
