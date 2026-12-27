"""Build a self-contained viewer from the private local-contention capture bundle."""
from base64 import b64encode
import json
from pathlib import Path
import subprocess
import sys

def media(path, mime):
    return 'data:' + mime + ';base64,' + b64encode(path.read_bytes()).decode('ascii')

def track(folder, theme, marks):
    movie = folder / f'slot-{theme}.mp4'
    meta = subprocess.check_output(['ffprobe', '-v', 'error', '-of', 'json', '-show_entries',
                                    'stream=codec_name,width,height,duration', movie])
    frame, = json.loads(meta)['streams']
    if (frame['codec_name'], frame['width'], frame['height']) != ('h264', 1440, 810):
        raise ValueError('Unexpected capture format')
    busy, pair = float(marks['busy']), float(marks['pair'])
    at = [0, busy - .45, busy + 2.4, pair - 1, float(frame['duration'])]
    if not all(x < y for x, y in zip(at, at[1:])):
        raise ValueError('Expected ordered busy and pairing markers')
    return dict(theme=theme, at=[round(v, 3) for v in at], movie=media(movie, 'video/mp4'),
                still=media(folder / f'slot-{theme}-busy.png', 'image/png'),
                dual=media(folder / f'displays-{theme}.jpg', 'image/jpeg'))

if __name__ == '__main__':
    bundle = Path(sys.argv[1]).resolve(strict=True)
    markers = json.loads((bundle / 'chapters.json').read_text())
    page = Path(__file__).with_name('contention-review.html').read_text()
    data = [track(bundle, t, markers[t]) for t in ('light', 'dark')]
    if page.count('__TRACKS__') != 1:
        raise ValueError('Invalid viewer template')
    with (bundle / 'tandem-review.html').open('x') as output:
        # Media and numerical offsets only. Never interpolate a window name,
        # transcript, or arbitrary string from the recording log into HTML.
        output.write(page.replace('__TRACKS__', json.dumps(data, allow_nan=False)))
