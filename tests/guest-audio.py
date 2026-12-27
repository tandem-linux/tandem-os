"""Exercise the output picker with a private HDA card and a guest PipeWire sink."""
import os
import re
import runpy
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
        if os.environ.get("TANDEM_QA_VOLUME")=="1":
            if os.environ.get("TANDEM_VM_AUDIO")!="wav":
                raise RuntimeError("Expected the lab's private WAV device")
            run('pactl set-default-sink "$1"',secondary)
            route(secondary)
            volume(vm,frame,save,click,chord,original,secondary)
            return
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


def volume(vm,frame,save,click,chord,original,secondary):
    helpers=runpy.run_path("tests/guest-review.py")["desktop_checks"]
    run,capture,verify,button,_=helpers(vm,frame,save,click,chord,"volume")
    def read():
        return run('wpctl get-volume @DEFAULT_AUDIO_SINK@')
    def expect(percent):
        value=read()
        if value!=f"Volume: {percent/100:.2f} [MUTED]":
            raise RuntimeError(f"Unexpected test level {value}, wanted {percent}%, muted")
    def proposal(label,command="把默认输出音量调到 30%"):
        chord("ctrl","shift","k")
        time.sleep(.7)
        run('printf %s "$1" | wl-copy >/dev/null 2>&1',command)
        chord("ctrl","v")
        chord("ret")
        capture(label,1.8)
        verify("450,190 490x66","qa_headphones")
        return button((820,270,984,411))
    run('wpctl set-mute @DEFAULT_AUDIO_SINK@ 1; wpctl set-volume @DEFAULT_AUDIO_SINK@ 43%')
    time.sleep(6.3)
    expect(43)
    proposal("01-cancel","音量设为一半" if os.environ.get("TANDEM_QA_CN_VOLUME")=="1" else "把默认输出音量调到 30%")
    chord("esc")
    time.sleep(.7)
    expect(43)
    x,y=proposal("02-preview","把音量调到百分之三十" if os.environ.get("TANDEM_QA_CN_VOLUME")=="1" else "把默认输出音量调到 30%")
    expect(43)
    click(x,y)
    capture("03-applied",1.7)
    expect(30)
    click(x,y)
    capture("04-undo",1.5)
    expect(43)
    print("PASS foreground preview, cancel, apply and undo on muted PipeWire output",flush=True)
    chord("esc")
    x,y=proposal("05-recheck")
    click(x,y)
    time.sleep(1.6)
    expect(30)
    run('wpctl set-volume @DEFAULT_AUDIO_SINK@ 27%')
    click(x,y)
    capture("06-manual",1.5)
    expect(27)
    verify("452,154 428x62","本次操作已停止","chi_sim")
    chord("esc")
    x,y=proposal("07-before-route")
    run('pactl set-default-sink "$1"',original)
    time.sleep(1)
    initial=read()
    click(x,y)
    capture("08-changed-output",1.5)
    verify("452,154 428x62","本次操作已停止","chi_sim")
    if read()!=initial or run("pactl get-default-sink")!=original:
        raise RuntimeError("Replaced default changed during approval")
    run('pactl set-default-sink "$1"',secondary)
    time.sleep(.7)
    expect(27)
    chord("esc")
    print("PASS manual change blocks undo, changed default blocks apply on both devices",flush=True)
