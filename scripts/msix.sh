#!/bin/bash
# The package for the Microsoft Store (unsigned: the Store signs it). msix.sh FOLDER : datspin-pdf.exe, datspin-scan.exe, pdfium.dll and
# LICENSES.txt lie there (bundle.sh calls this). Out: work/dist/datspin-pdf-VERSION.msix
# makemsix: github.com/microsoft/msix-packaging (MIT), built in work/tools/msix-src/.vs; needs cmake 3.29:
#   uvx --from cmake==3.31.6 cmake -DCMAKE_POLICY_VERSION_MINIMUM=3.5 -DCMAKE_BUILD_TYPE=MinSizeRel -DUSE_VALIDATION_PARSER=on \
#     -DMSIX_PACK=on -DMSIX_TESTS=off -DLINUX=on -DCMAKE_CXX_FLAGS="-w -include cstdint" -DCMAKE_C_FLAGS="-w -std=gnu11" .. && make
# From the Partner Center, once the name is reserved: MSIX_NAME, MSIX_PUBLISHER (CN=...), MSIX_SHOWN. The Store wants a
# version that does not begin with 0 and ends with .0: that of the app with .0, or MSIX_VERSION.
set -euo pipefail
cd "$(dirname "$0")/.."; T=work/tools/msix-src/.vs/bin/makemsix; export LD_LIBRARY_PATH=$PWD/work/tools/msix-src/.vs/lib
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1).0; case $V in 0.*) V=1.0.0.0;; esac; V=${MSIX_VERSION:-$V} S=$(mktemp -d); mkdir "$S/in" "$S/in/Assets"
cp "$1/datspin-pdf.exe" "$1/datspin-scan.exe" "$1/pdfium.dll" "$1/LICENSES.txt" "$S/in/"
esc() { printf '%s' "$1" | sed 's/[&|\\]/\\&/g'; }
sed -e "s|@NAME@|$(esc "${MSIX_NAME:-DatspinPDF.Trial}")|" -e "s|@PUBLISHER@|$(esc "${MSIX_PUBLISHER:-CN=Trial}")|" -e "s|@SHOWN@|$(esc "${MSIX_SHOWN:-Trial}")|" -e "s|@VERSION@|$V|" packaging/AppxManifest.xml > "$S/in/AppxManifest.xml"
for i in StoreLogo:50 Square44x44Logo:44 Square150x150Logo:150; do convert -background none -density 600 assets/icons/icon.svg -resize "${i#*:}x${i#*:}" "PNG32:$S/in/Assets/${i%:*}.png"; done
"$T" pack -d "$S/in" -p "$S/out.msix" > "$S/log" 2>&1 || { cat "$S/log"; exit 1; }
# read again and taken apart, every block's sum looked at (-ss: it has no signature)
mkdir "$S/back"; "$T" unpack -p "$S/out.msix" -d "$S/back" -ss > "$S/log" 2>&1 || { cat "$S/log"; exit 1; }
for f in datspin-pdf.exe datspin-scan.exe pdfium.dll; do cmp "$S/in/$f" "$S/back/$f"; done
cp "$S/out.msix" "work/dist/datspin-pdf-$V.msix"; ls -l "work/dist/datspin-pdf-$V.msix"
