#!/bin/bash
# The icons in all their sizes, from assets/icons/*.svg: icon.svg (40 dots and more), icon-small.svg (to 32), icon-16.svg (on the dots),
# android.svg (the picture alone, inside the part that no mask cuts off). Needs rsvg-convert and ImageMagick.
set -euo pipefail
cd "$(dirname "$0")/../assets/icons"; T=$(mktemp -d)
at() { local f=icon; [ "$1" -le 32 ] && f=icon-small; [ "$1" = 16 ] && f=icon-16; rsvg-convert -w "$1" -h "$1" $f.svg -o "$2"; }
at 32 32x32.png; cp 32x32.png ../../zotero/icon.png; at 128 128x128.png; at 256 128x128@2x.png; at 512 icon.png; rsvg-convert -w 432 -h 432 android.svg -o android.png
for z in 16 20 24 32 40 48 64 256; do at $z "$T/$(printf %03d $z).png"; done
convert "$T"/*.png icon.ico; identify icon.ico
