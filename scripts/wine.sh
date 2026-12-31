#!/bin/bash
# wine.sh PDF [times] : starts the Windows build in Wine (the Ubuntu packages wine64 and libwine unpacked with dpkg-deb -x into work/tools/wine; the prefix work/first/prefix made once with `wineboot -i`) and prints how long it took
export VK_DRIVER_FILES=/nonexistent VK_ICD_FILENAMES=/nonexistent    # datspin-scan: the GPU of this machine is only used through its queue
cd "$(dirname "$0")/.." || exit 1
W=$PWD/work/tools/wine/usr D=$PWD/work/first
cp target/x86_64-pc-windows-gnu/release/datspin-pdf.exe scan/target/x86_64-pc-windows-gnu/release/datspin-scan.exe third_party/pdfium/pdfium.dll "$D/"
export WINEPREFIX=$D/prefix WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml=" DATSPIN_TEST=$'wait 200\nsay\nquit' LOADER=$W/lib/wine/wine64 EXE=$D/datspin-pdf.exe FILE="Z:$(realpath "$1")" N=${2:-4}
xvfb-run -a -s "-screen 0 1600x1000x24" bash scripts/wine-loop.sh 2>/dev/null | grep -o "ms.*"
