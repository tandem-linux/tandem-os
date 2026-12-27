#!/usr/bin/env python3
"""Read-only probe of the 1584 × 990 tandem desktop control centre.

Usage: python3 measure-glass.py design-dark.png prior-dark.png controls-dark.png
The default is h322 for current renders and h407 for prior-*.png.
Values are Rec.709-weighted sRGB code levels (Y′), not physical luminance.
"""
from argparse import ArgumentParser
from math import hypot
from pathlib import Path
from statistics import fmean
from PIL import Image

def yprime(rgb):
    return .2126*rgb[0]+.7152*rgb[1]+.0722*rgb[2]

def probe(raw, default):
    path,sep,height=raw.rpartition(':')
    if not (sep and height.isdigit()):
        path=raw
        old=Path(path).name.startswith('prior-')
        height=default or (407 if old else 322)
    h=int(height)
    if not 282<=h<=924:
        raise ValueError(f'invalid panel height {height}')
    with Image.open(path) as im:
        if im.size!=(1584,990) or im.mode not in ('RGBA','RGB') or im.format!='PNG':
            raise ValueError('expected a 1584 x 990 RGB(A) PNG')
        pixels=im.load()
        def rgb(x,y):
            return pixels[1118+x,65+y][:3]
        def average(x,y,w,b):
            return tuple(round(fmean(c)) for c in zip(*(rgb(i,j) for i in range(x,x+w) for j in range(y,y+b))))
        areas=[average(211,29,64,27),average(185,80,88,81),average(108,215,38,56)]
        light=yprime(areas[1])>145
        cutoff=247 if light else 210
        print(f'{path} h{h}  RGB top/mid/lower: '+'  '.join(','.join(map(str,v)) for v in areas))
        for name,ox,oy,sign in [('TL',0,0,1),('BR',443,h-1,-1)]:
            def value(i,j):
                return yprime(rgb(ox+i*sign,oy+j*sign))
            # 68 px square. Include the first 16px of glass around a 38 px
            # rounded corner, allowing 5 px of contour-registration tolerance.
            band=[value(i,j) for i in range(68) for j in range(-3,68)
                  if -5<=38-hypot(max(0,37.5-i),max(0,37.5-j))<=16]
            # Straight edge just beyond the corner. Max Y' per column,
            # compared with the 22..26px inboard strip. Avoid heading and sliders.
            peak=fmean(max(value(i,j) for j in range(-2,6)) for i in range(62,160))
            body=fmean(value(i,j) for j in range(22,27) for i in range(62,160))
            print(f' {name} peak {max(band):.0f}, Y′≥{cutoff}: {sum(v>=cutoff for v in band)} px, edge/interior {peak:.1f}/{body:.1f} (Δ{peak-body:+.1f})')

if __name__=='__main__':
    parser=ArgumentParser(description=__doc__)
    parser.add_argument('files',nargs='+',metavar='file.png[:height]')
    parser.add_argument('--height',type=int)
    opts=parser.parse_args()
    for path in opts.files:
        probe(path,opts.height)
