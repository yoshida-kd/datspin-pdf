#!/bin/bash
# The limits of speed and size (docs/PLAN.md, 速さの基準). A build beyond one of them is not given out: bundle.sh stops here.
# speed.sh : the Windows build in Wine and the Linux build must be there. Times: the middle of 9 starts, up to three tries (another
# program may keep the machine busy); milliseconds from the start of the program.
cd "$(dirname "$0")/.." || exit 1
bad=0
say() { printf '%-52s %8s  (limit %s)' "$1" "$2" "$3"; if awk "BEGIN{exit !($2 <= $3)}"; then echo; else echo '  TOO MUCH'; bad=1; fi; }
middle() { for _ in 1 2 3 4 5 6 7 8 9; do bash scripts/wine.sh "$1" 1; done | grep -oE '^ms.*' | awk -F'[()]' -v k="$2" '{print $(2 * k)}' | sort -n | awk '{a[NR]=$1} END{print NR ? a[int((NR + 1) / 2)] : 9999}'; }
start() { local m; for _ in 1 2 3; do m=$(middle "$2" 2); awk "BEGIN{exit !($m <= $3)}" && break; done; say "$1" "$m" "$3"; }
mkdir -p work/speed
# a window of the full size waits two seconds for a window manager, and there is none here
find work/first/prefix -name native.json -exec sed -i 's/"max":true/"max":false/' {} +
[ -f work/speed/plain.pdf ] || cp work/real_rfig.pdf work/speed/plain.pdf
[ -f work/speed/scan.pdf ] || cp work/real_scan.pdf work/speed/scan.pdf
[ -f work/speed/helvetica.pdf ] || cp work/native/five.pdf work/speed/helvetica.pdf
start 'start with a PDF, page to be seen (ms)' work/speed/plain.pdf 50
start 'the same, fonts not in the file (ms)' work/speed/helvetica.pdf 55
start 'the same, a scan of 46 MB (ms)' work/speed/scan.pdf 65
# turning slides, ink under the pen, memory: Linux, on a virtual screen
S=$'wait 500\ndo Start\nwait 800\nkey Right\nwait 300\nkey Right\nwait 300\nkey Left\nwait 300\nturns\nquit'
say 'a slide turned, the slowest (ms)' "$(bash scripts/try.sh work/speed/helvetica.pdf <<< "$S" | grep -oE 'turns .*' | grep -oE '[0-9.]+' | sort -n | tail -1 | grep . || echo 9999)" 5
S=$'wait 500\ndo Marking\ndo Tool(Pen)\nwait 100\nmove 400 300\ndown'; for i in $(seq 60); do S+=$'\n'"move $((400 + i * 6)) $((300 + (i * 37) % 90))"$'\nwait 16'; done
say 'a frame while writing, 95 % (ms)' "$(bash scripts/try.sh work/speed/plain.pdf <<< "$S"$'\nup\nframe\nquit' | grep -oE '95% [0-9.]+' | cut -d' ' -f2 | grep . || echo 9999)" 6
# The pen: within a frame of a screen of 120 Hz (8.3 ms) at the very least, 240 Hz (4.2 ms) is the aim (the user, 2026-12-29); the pen is there,
# the eraser not yet when it is set down.
# a page with 2000 pen strokes on it: the pen set down, moved (nearly always; a long line, too), lifted
S=$'wait 900\ndo Marking\ndo Tool(Pen)\nwait 200\nstrokes 2000\nwait 400\npen 20\nwait 200\npen 20\nwait 200\npen 1000\nquit'
P=$(bash scripts/try.sh work/speed/plain.pdf <<< "$S" | grep '^pen' | tail -1); part() { grep -oE "$1 [0-9.]+" <<< "$P" | grep -oE '[0-9.]+$' | grep . || echo 9999; }
say '2000 strokes on the page: the pen set down (ms)' "$(part down)" 4
say 'the same: the pen moved, a long line, 95 % (ms)' "$(part 95%)" 2
say 'the same: the pen lifted (ms)' "$(part up)" 4
S=$'wait 900\ndo Marking\ndo Tool(Pen)\nwait 200\nstrokes 2000\nwait 400\ndo Tool(Eraser)\nwait 200\npen 40\nwait 200\npen 300\nquit'
P=$(bash scripts/try.sh work/speed/plain.pdf <<< "$S" | grep '^pen' | tail -1)
say 'the same: the eraser set down (ms)' "$(part down)" 8
say 'the same: the eraser moved, 95 % (ms)' "$(part 95%)" 4
say 'the same: the eraser lifted (ms)' "$(part up)" 8
S=$'wait 600\nkey Home\nwait 900\nblank\n'; for i in $(seq 90); do S+=$'scroll 900\nwait 16\n'; done
say 'a scan scrolled at 30 pages a second: white (%)' "$(bash scripts/try.sh work/speed/scan.pdf <<< "$S"$'blank\nquit' | grep -oE 'blank [0-9.]+' | tail -1 | cut -d' ' -f2 | grep . || echo 9999)" 5
S=$'wait 600\nkey Home\nwait 900\ndo Edit\ntiles\nquit'
say 'the edit view of a scan, all pages in sight (ms)' "$(bash scripts/try.sh work/speed/scan.pdf <<< "$S" | grep -oE 'tiles [0-9]+' | cut -d' ' -f2 | grep . || echo 9999)" 180
mem() { env -u WAYLAND_DISPLAY DATSPIN_TEST=$'wait 1500\nquit' DATSPIN_PDFIUM=third_party/pdfium/libpdfium.so XDG_CONFIG_HOME=$PWD/work/speed/config xvfb-run -a -s "-screen 0 1500x1000x24" /usr/bin/time -f '%M' target/release/datspin-pdf "$1" 2>&1 | tail -1 | awk '{printf "%.0f", $1 / 1024}'; }
say 'memory with a PDF open (MB)' "$(mem work/speed/plain.pdf)" 80
size() { stat -c %s "$1" 2>/dev/null | awk '{printf "%.2f", $1 / 1e6}'; }
say 'the program (MB)' "$(size target/x86_64-pc-windows-gnu/release/datspin-pdf.exe)" 6.5
for f in work/dist/*-setup.exe; do say 'the installer (MB)' "$(size "$f")" 7; done
[ $bad = 0 ] && echo 'within the limits' || echo 'BEYOND THE LIMITS: not to be given out'
exit $bad
