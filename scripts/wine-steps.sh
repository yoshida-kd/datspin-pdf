#!/bin/bash
# wine-steps.sh PDF : the Windows build in Wine, the steps of src/test.rs on stdin
export VK_DRIVER_FILES=/nonexistent VK_ICD_FILENAMES=/nonexistent    # datspin-scan: the GPU of this machine is only used through its queue
cd "$(dirname "$0")/.." || exit 1
W=$PWD/work/tools/wine/usr D=$PWD/work/first
cp target/x86_64-pc-windows-gnu/release/datspin-pdf.exe scan/target/x86_64-pc-windows-gnu/release/datspin-scan.exe third_party/pdfium/pdfium.dll "$D/"
export WINEPREFIX=$D/prefix WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml=" LOADER=$W/lib/wine/wine64 EXE=$D/datspin-pdf.exe FILE="Z:$(realpath "$1")" N=1
DATSPIN_TEST=$(cat); export DATSPIN_TEST
xvfb-run -a -s "-screen 0 1600x1000x24" bash scripts/wine-loop.sh 2>/dev/null
