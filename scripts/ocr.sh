#!/bin/bash
# The part that reads letters (ocr/), made on Linux: the installer for Windows x64, a deb for Ubuntu, and the same as a tar to be unpacked
# in ~/.local/share by those who may not install (it makes datspin-pdf-ocr/ there). Out: work/dist/ocr/
# ONNX Runtime: its own releases for win-x64 and linux-x64, unpacked in work/tools/ort. Models: NDLOCR-Lite's (MODELS=folder).
# To try it on Linux: DATSPIN_OCR=folder with datspin-ocr, libonnxruntime.so and models/.
set -euo pipefail
cd "$(dirname "$0")/.."; R=$PWD; export PATH="$R/work/tools/cargo/bin:$PATH"
[ -d work/tools/nsis ] && export NSISDIR="$R/work/tools/nsis/usr/share/nsis" PATH="$R/work/tools/nsis/usr/bin:$PATH"
MODELS=${MODELS:-$HOME/.cache/ndlocr-lite/models/v2}; ORT=work/tools/ort/onnxruntime-win-x64-1.32.0 ORL=work/tools/ort/onnxruntime-linux-x64-1.32.0
V=$(sed -n 's/^version = "\(.*\)"/\1/p' ocr/Cargo.toml | head -1); mkdir -p work/dist/ocr; S=$(mktemp -d); W=$S/win; mkdir -p "$W/models"
(cd ocr && RUSTFLAGS= cargo build -q --release && RUSTFLAGS= cargo build -q --release --target x86_64-pc-windows-gnu && cargo about generate --locked --fail -c about.toml ../packaging/about.hbs -o "$S/crates.txt")
cp ocr/target/x86_64-pc-windows-gnu/release/datspin-ocr.exe "$ORT/lib/onnxruntime.dll" assets/icons/icon.ico "$W/"
# the four the program names, and no other
grep -o '"[a-z0-9-]*\.onnx"' ocr/src/main.rs | tr -d '"' | sort -u | while read -r m; do cp "$MODELS/$m" "$W/models/"; done
[ "$(ls "$W/models" | wc -l)" = 4 ]
line() { printf '\n%s\n%s\n\n' "$(printf '=%.0s' {1..80})" "$1"; }
{ echo "Datspin PDF OCR $V"; echo; cat LICENSE
  line "NDLOCR-Lite 2.0.0 (National Diet Library, Japan), https://github.com/ndl-lab/ndlocr-lite: its models, unchanged, and its steps, written anew in Rust. Creative Commons Attribution 4.0 International"; cat ocr/LICENCE-NDLOCR.txt
  line "ONNX Runtime 1.32.0 (Microsoft)"; cat "$ORT/LICENSE" "$ORT/ThirdPartyNotices.txt"; cat "$S/crates.txt"; } | tr -d '\r' | sed 's/$/\r/' > "$W/LICENSES.txt"
makensis -V2 "-DOUT=$R/work/dist/ocr/datspin-pdf-ocr-$V-setup.exe" "-DFROM=$W" "-DVERSION=$V" packaging/ocr.nsi

# Linux
D=$S/deb P=$S/deb/usr/lib/datspin-pdf-ocr; mkdir -p "$P/models" "$D/usr/share/doc/datspin-pdf-ocr" "$D/DEBIAN"
install -m755 ocr/target/release/datspin-ocr "$P/"; install -m644 "$ORL/lib/libonnxruntime.so.1.32.0" "$P/libonnxruntime.so"; install -m644 "$W"/models/*.onnx "$P/models/"
tr -d '\r' < "$W/LICENSES.txt" > "$P/LICENSES.txt"; ln -s ../../../lib/datspin-pdf-ocr/LICENSES.txt "$D/usr/share/doc/datspin-pdf-ocr/copyright"
cat > "$D/DEBIAN/control" <<X
Package: datspin-pdf-ocr
Version: $V
Architecture: amd64
Maintainer: yoshida-kd <133851592+yoshida-kd@users.noreply.github.com>
Installed-Size: $(du -sk "$D/usr" | cut -f1)
Depends: libc6 (>= 2.39), libgcc-s1, libstdc++6
Enhances: datspin-pdf
Section: text
Priority: optional
Description: Reads the letters of scanned pages, for Datspin PDF
 The steps and models of NDLOCR-Lite (National Diet Library, Japan). Datspin PDF
 and datspin-scan find it when it is installed. Nothing leaves the machine.
X
dpkg-deb --root-owner-group -Zxz -b "$D" "work/dist/ocr/datspin-pdf-ocr_${V}_amd64.deb" >/dev/null
tar -C "$S/deb/usr/lib" --owner=0 --group=0 -cJf "work/dist/ocr/datspin-pdf-ocr-$V-linux-x64.tar.xz" datspin-pdf-ocr
ls -l work/dist/ocr; echo "made in $S"
