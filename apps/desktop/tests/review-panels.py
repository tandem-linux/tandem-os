"""Generate a standalone comparison from the two Wayland recordings and stills."""
from pathlib import Path
import argparse
import base64
import json
import subprocess


def embed(folder, source):
    is_video=source.endswith(".mp4")
    file=folder/source
    data=json.loads(subprocess.check_output(["ffprobe","-loglevel","error","-of","json",
        "-show_entries","stream=codec_name,width,height,avg_frame_rate,duration,pix_fmt",str(file)]))
    stream,=data["streams"]
    expected=(1024,540) if source.startswith(("menu-","assistant-")) else (1440,810)
    if (stream["width"],stream["height"])!=expected:
        raise ValueError("Unexpected dimensions: "+source)
    if is_video:
        if (stream["codec_name"]!="h264" or stream["pix_fmt"]!="yuv420p"
                or stream["avg_frame_rate"]!="24/1" or float(stream["duration"])<18):
            raise ValueError("Expected a full H.264 recording")
    elif stream["codec_name"]!="mjpeg":
        raise ValueError("Expected a JPEG capture")
    return ("data:video/mp4" if is_video else "data:image/jpeg")+";base64,"+base64.b64encode(file.read_bytes()).decode("ascii")


def build(folder):
    media={}
    for theme in ("light","dark"):
        media[theme]={key:embed(folder,key+"-"+theme+(".mp4" if key=="center" else ".jpg"))
                      for key in ("center","controls","menu","assistant")}
    template=Path(__file__).with_suffix(".html").read_text(encoding="utf-8")
    with (folder/"tandem-panels.html").open("x",encoding="utf-8") as f:
        f.write(template.replace("__CAPTURES__",json.dumps(media,separators=(",",":"))))


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder",type=Path)
    build(parser.parse_args().folder)
