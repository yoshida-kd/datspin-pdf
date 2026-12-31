#!/bin/bash
# Did starting get slower? compare-start.sh OLD.exe NEW.exe [PDF] [times] : both are started in turn in Wine, so that what else the
# machine does falls on both. The same program gives 30 to 42 ms from one hour to the next: numbers of different days say nothing.
# An older one: git worktree add DIR COMMIT, then cargo build --release --target x86_64-pc-windows-gnu there.
cd "$(dirname "$0")/.." || exit 1
A=$(realpath "$1") B=$(realpath "$2") F=$(realpath "${3:-work/speed/plain.pdf}") W=$PWD/work/tools/wine/usr D=$PWD/work/first
cp third_party/pdfium/pdfium.dll "$D/"
export WINEPREFIX=$D/prefix WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml=" DATSPIN_TEST=$'wait 200\nsay\nquit' LOADER=$W/lib/wine/wine64 EXE=$D/datspin-pdf.exe FILE="Z:$F" N=1
for _ in $(seq "${4:-15}"); do for x in "$A" "$B"; do
  cp "$x" "$EXE"; echo "$x $(xvfb-run -a -s "-screen 0 1600x1000x24" bash scripts/wine-loop.sh 2>/dev/null | grep -oE 'ms.*' | awk -F'[()]' '{print $4}')"
done; done | sort | awk '{n[$1]++; v[$1, n[$1]] = $2} END {for (x in n) {m = n[x]; for (i = 1; i <= m; i++) for (j = i + 1; j <= m; j++) if (v[x, j] + 0 < v[x, i] + 0) {t = v[x, i]; v[x, i] = v[x, j]; v[x, j] = t}; printf "%s: until the page %s ms (the middle of %d), at the least %s\n", x, v[x, int((m + 1) / 2)], m, v[x, 1]}}'
