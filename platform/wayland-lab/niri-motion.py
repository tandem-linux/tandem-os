"""Measurements for check-niri.sh --motion. All captures come from its private outer seat."""
import json
from pathlib import Path
import subprocess as sp
import sysconfig
import time
from PIL import ImageChops, ImageStat

OUT = Path("/shots")
FPS = 8
STATES = ("start", "moved", "resized", "restored")
# Fixed before measurement. Keep static blur gates and also test liveness,
# clipping and attenuation relative to the bare second client.
LIMITS = dict(texture_min=1, blur_ratio_max=.5, control_max=1, sidebar_update_min=2,
              corner_min=.90, near_min=.04, far_fraction_max=.60, intermediate_min=1)


def mean(im):
    return ImageStat.Stat(im).mean[0]


def difference(a,b):
    return mean(ImageChops.difference(a,b))


def command(proc, target):
    assert proc.poll() is None
    proc.stdin.write(target)
    proc.stdin.flush()


def collect(scene, foreground, capture, theme, movie):
    # Collect each bare scene before the upper client exists. No pixel
    # synthesis or inferred wallpaper is needed to measure a real shadow.
    time.sleep(.45)
    bare=capture().convert("L")
    command(scene,b"1")
    time.sleep(1.65)
    shifted=capture().convert("L")
    command(scene,b"0")
    time.sleep(1.65)
    owner=foreground()
    time.sleep(.6)
    result={"bare":bare,"shifted":shifted}
    previous=None
    for name in STATES:
        if name in ("moved","restored"):
            command(scene,b"1" if name=="moved" else b"0")
        if name in ("resized","restored"):
            command(owner,b"1" if name=="resized" else b"0")
        frames=[]
        if movie:
            # Sample actual output frames. No interpolation or duplicated
            # still images. The video plays these samples at a fixed rate.
            start=time.monotonic()
            for i in range(4 if name=="start" else 16):
                time.sleep(max(0, start+i/FPS-time.monotonic()))
                im=capture()
                movie.stdin.write(im.tobytes())
                frames.append(im.convert("L"))
        elif name!="start":
            time.sleep(1.8)
        frame=capture()
        if movie and name!="restored":
            frame.save(OUT/(theme+"-"+name+".jpg"),quality=89,subsampling=1)
        gray=frame.convert("L")
        if movie and previous is not None:
            # An instantaneous jump would contain only one of the endpoints.
            roi=(226,467,400,586) if name=="moved" else (430,135,1130,728)
            a,b=previous.crop(roi),gray.crop(roi)
            result[name+"_samples"]=sum(min(difference(f.crop(roi),a),difference(f.crop(roi),b))>.5
                                         for f in frames)
        result[name]=frame
        previous=gray
    assert owner.poll() is None and scene.poll() is None
    assert owner.log.read_text().count("LAB settled")==2
    assert scene.log.read_text().count("LAB settled")==4
    assert "LAB frame 984x628" in owner.log.read_text()
    return result


def geometry(im, name):
    # Locate the actual title bar by its red light rather than assuming the
    # compositor keeps the top-left corner pinned across a client resize.
    r,g,b=im.split()
    mask=ImageChops.multiply(r.point(lambda x:255 if abs(x-255)<=2 else 0),
                            g.point(lambda x:255 if abs(x-100)<=2 else 0))
    mask=ImageChops.multiply(mask,b.point(lambda x:255 if abs(x-93)<=2 else 0))
    bounds=mask.getbbox()
    assert bounds and bounds[2]-bounds[0]<=14 and bounds[3]-bounds[1]<=14, bounds
    x=round((bounds[2]+bounds[0])/2-28.25)
    y=round((bounds[3]+bounds[1])/2-34)
    w,h=(984,628) if name=="resized" else (880,572)
    assert 0<x<x+w<1280 and 0<y<y+h+50<=800, (x,y,w,h)
    return (x,y,w,h)


def corners(im, paper, pos):
    x,y,w,h=pos
    rates=[]
    for reverse in (False,True):
        inner,outer=[],[]
        for u in range(22):
            for v in range(22):
                pixel=im.getpixel((x+w-u-1,y+h-v-1 if reverse else y+v))
                error=max(abs(c-r) for c,r in zip(pixel,paper))
                dist2=(21.5-u)**2+(21.5-v)**2
                if dist2<=18**2:
                    inner.append(error<=4)
                if dist2>=25**2:
                    outer.append(error>8)
        rates.extend([sum(inner)/len(inner),sum(outer)/len(outer)])
    return rates


def energy(im, box):
    x,y,r,b=box
    return difference(im.crop(box), im.crop((x+1,y,r+1,b)))


def measure(theme, off, on):
    report={}
    previous=None
    paper=(34,37,50) if theme=="dark" else (249,251,255)
    for name in STATES:
        front=on[name]
        pos=geometry(front,name)
        x,y,w,h=pos
        assert geometry(off[name],name)==pos
        base=on["shifted" if name in ("moved","resized") else "bare"]
        a,b=off[name].convert("L"),front.convert("L")
        sidebar=(x+26,y+353,x+200,y+472)
        ref=(x-93,y+346,x-49,y+497)
        raw=energy(a,sidebar)
        blur=energy(b,sidebar)
        def attenuation(d):
            rect=(x+250,y+h+d,x+w-100,y+h+d+10)
            return 1-mean(b.crop(rect))/max(.001,mean(base.crop(rect)))
        data=dict(geometry=pos,texture_off=raw,texture_on=blur,
                  ratio=blur/max(.001,raw),outside_delta=difference(a.crop(ref),b.crop(ref)),
                  corner_rates=corners(front,paper,pos),near=attenuation(4),far=attenuation(40))
        tests=dict(texture=raw>LIMITS["texture_min"],blur=data["ratio"]<LIMITS["blur_ratio_max"],
                   control=data["outside_delta"]<LIMITS["control_max"],
                   corners=min(data["corner_rates"])>=LIMITS["corner_min"],
                   shadow=data["near"]>=LIMITS["near_min"] and
                          abs(data["far"])<LIMITS["far_fraction_max"]*data["near"])
        if name=="moved":
            data["sidebar_delta"]=difference(b.crop(sidebar),previous.crop(sidebar))
            tests["updated"]=data["sidebar_delta"]>LIMITS["sidebar_update_min"]
        if name=="restored":
            data["return_delta"]=difference(b,on["start"].convert("L"))
            tests["restored"]=data["return_delta"]<LIMITS["control_max"]
        if previous is not None:
            data["intermediate_frames"]=on[name+"_samples"]
            tests["motion"]=data["intermediate_frames"]>=LIMITS["intermediate_min"]
        data["failed"]=[key for key, passed in tests.items() if not passed]
        print(theme,name,json.dumps(data),flush=True)
        report[name]=data
        previous=b
    return report


def experiment(trial, parent, env):
    assert Path.cwd()==Path("/lab") and not Path("/run/user").exists()
    report={"limits":LIMITS,"fps":FPS}
    # Debian's shared library symlinks normally use /etc/alternatives. Keep
    # that host directory private and use only the already mounted /usr.
    libs="/usr/lib/"+sysconfig.get_config_var("MULTIARCH")
    encoder=dict(env,LD_LIBRARY_PATH=libs+"/blas:"+libs+"/lapack")
    with sp.Popen(["/usr/bin/ffmpeg","-v","error","-nostdin","-f","rawvideo","-pix_fmt","rgb24",
                   "-s","1280x800","-r",str(FPS),"-i","-","-an","-c:v","libx264","-threads","2",
                   "-pix_fmt","yuv420p","-crf","23","-preset","veryfast","-maxrate","950k",
                   "-bufsize","512k","-movflags","+faststart", OUT/"motion.mp4"],
                  env=encoder,stdin=sp.PIPE) as movie:
        for theme in ("light","dark"):
            local=dict(env,TANDEM_LAB_GLASS="1",TANDEM_LAB_DYNAMIC="1",TANDEM_LAB_THEME=theme)
            def capture(enabled):
                return trial(parent,local,True,enabled,
                     lambda *args: collect(*args,theme,movie if enabled else None))
            report[theme]=measure(theme,capture(False),capture(True))
        movie.stdin.close()
        assert movie.wait(timeout=10)==0
    report["passed"]=all(not report[t][s]["failed"] for t in ("light","dark") for s in STATES)
    (OUT/"metrics.json").write_text(json.dumps(report,indent=2)+"\n")
