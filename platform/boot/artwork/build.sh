#!/bin/sh
# Optional. Recreate the small raster assets from source with Inkscape and ImageMagick.
set -eu
cd "$(dirname "$0")/.."
for shape in stroke dot lock; do
  inkscape "artwork/$shape.svg" --export-type=png --export-filename="tandem/$shape.png"
done
convert -size 12x12 xc:'#354861' -strip PNG32:tandem/track.png
convert -size 12x12 xc:'#c5d9f5' -strip PNG32:tandem/fill.png
