#!/bin/bash
# Saving by itself, tried as a person would: auto.sh PDF [OTHER.pdf] [wine]. PDF: one without ink. Each line says what is to be seen.
cd "$(dirname "$0")/.." || exit 1
A=$(realpath "$1") O=$(realpath "$2") W=$(mktemp -d); bad=0
ink() { grep -aoE "/Subtype */Ink" "$1" | wc -l; }
st() { printf 'move %s %s\ndown\nmove %s %s\nmove %s %s\nup\n' "$1" "$2" $(($1 + 60)) $(($2 + 30)) $(($1 + 140)) "$2"; }
is() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "BAD  $1: $2, not $3"; bad=1; fi; }
if [ "$3" = wine ]; then
  D=$PWD/work/first; cp target/x86_64-pc-windows-gnu/release/datspin-pdf.exe third_party/pdfium/pdfium.dll "$D/"; rm -rf "$D/prefix/drive_c/users/$USER/AppData/Roaming/io.github.yoshida-kd.datspin-pdf/unsaved"
  run() { WINEPREFIX=$D/prefix WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml=" DATSPIN_AUTO=1 DATSPIN_TEST="$1" timeout 90 xvfb-run -a -s "-screen 0 1600x1000x24" work/tools/wine/usr/lib/wine/wine64 "$D/datspin-pdf.exe" "Z:$2" >> "$W/log" 2>&1; }; Z=Z:
else
  run() { env -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS DATSPIN_AUTO=1 XDG_CONFIG_HOME=$W/cfg DATSPIN_PDFIUM=$PWD/third_party/pdfium/libpdfium.so DATSPIN_TEST="$1" timeout 90 xvfb-run -a -s "-screen 0 1600x1000x24" target/release/datspin-pdf "$2" >> "$W/log" 2>&1; }; Z=
fi
B=$'wait 2500\ndo Marking\ndo Tool(Pen)\n'
F=$W/1.pdf; cp "$A" "$F"; run "$B$(st 300 300)"$'\nwait 5000\n'"$(st 300 400)"$'\nwait 5000\ndie' "$F"; is 'two lines, each after a rest' "$(ink "$F")" 2
F=$W/2.pdf; cp "$A" "$F"; run "$B$(st 300 300)"$'\nwait 5000\n'"$(st 300 400)"$'\nwait 5000\ndo Undo\ndo Undo\nwait 5000\nquit' "$F"; is 'all undone: as it was' "$(cmp "$A" "$F" && echo same)" same
F=$W/3.pdf; cp "$A" "$F"; run "$B$(st 300 300)"$'\nclose\nwait 3000\nquit' "$F"; is 'closed at once' "$(ink "$F")" 1
F=$W/4.pdf; cp "$A" "$F"; run "$B$(st 300 300)"$'\nwait 5000\n'"$(st 300 400)"$'\nopen '"$Z$O"$'\nwait 2500\ndie' "$F"; is 'another file opened at once' "$(ink "$F")" 2
F=$W/5.pdf; cp "$A" "$F"; run "$B$(st 300 300)"$'\nwait 5000\nopen '"$Z$O"$'\nwait 2500\ndo Tab(0)\nwait 2500\ndo Marking\nwait 100\ndo Undo\nwait 5000\nquit' "$F"; is 'undone after another tab: as it was' "$(cmp "$A" "$F" && echo same)" same
F=$W/6.pdf; cp "$A" "$F"; run "$B$(st 300 300)"$'\nwait 300\ndo Extra\ndo Edit\nwait 2500\nkey Right\nwait 100\ndo Left\nwait 200\ndo EditSave\nwait 3000\nquit' "$F"; is 'a page turned after it' "$(ink "$F")" 1
F=$W/7.pdf; cp "$A" "$F"; (sleep 4.3; cp "$O" "$F") & run "$B$(st 300 300)"$'\nwait 7000\nquit' "$F"; wait; is "another program's file is not written over" "$(cmp "$O" "$F" && echo same)" same
F=$W/8.pdf; cp "$A" "$F"; run "$B$(st 300 300)"$'\nwait 5000\n'"$(st 300 400)"$'\nwait 1300\ndie' "$F"; run $'wait 3000\ndo Yes\nwait 5000\nquit' "$F"; is 'it died, and what was missing came back once' "$(ink "$F")" 2
F=$W/9.pdf; cp "$A" "$F"; run "$B$(st 300 300)"$'\nwait 5000\ndo Save\nwait 1500\n'"$(st 300 400)"$'\nwait 5000\ndie' "$F"; is 'saved by hand between' "$(ink "$F")" 2
# another machine wrote a line of its own on the same page meanwhile (10: after ours was filed, 11: before)
F=$W/o.pdf; cp "$A" "$F"; run "$B$(st 300 600)"$'\nwait 5000\ndie' "$F"
F=$W/10.pdf; cp "$A" "$F"; (sleep 7; cp "$W/o.pdf" "$F") & run "$B$(st 300 300)"$'\nwait 9000\n'"$(st 300 400)"$'\nwait 6000\ndie' "$F"; wait; is 'written on two machines: all three lines' "$(ink "$F")" 3
F=$W/11.pdf; cp "$A" "$F"; (sleep 4.3; cp "$W/o.pdf" "$F") & run "$B$(st 300 300)"$'\nwait 9000\ndie' "$F"; wait; is 'the same, ours not filed yet' "$(ink "$F")" 2
[ $bad = 0 ] && echo 'all is well' || { echo "see $W"; tail -5 "$W/log"; }
exit $bad
