#!/bin/bash
# The installers, both made on Linux: Windows (NSIS, x64, unsigned) and Ubuntu (deb). Out: work/dist/
# makensis: from the PATH, or the Ubuntu packages nsis and nsis-common unpacked (dpkg-deb -x) into work/tools/nsis.
# cargo-about: `cargo install cargo-about --features cli --root work/tools/cargo`. PDFium: scripts/fetch-pdfium.sh
set -euo pipefail
cd "$(dirname "$0")/.."; R=$PWD; export PATH="$R/work/tools/cargo/bin:$PATH"
[ -d work/tools/nsis ] && export NSISDIR="$R/work/tools/nsis/usr/share/nsis" PATH="$R/work/tools/nsis/usr/bin:$PATH"
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1); mkdir -p work/dist; S=$(mktemp -d)
cargo build -q --release && cargo build -q --release --target x86_64-pc-windows-gnu
# the part that cleans up scans, a program beside the other
(cd scan && cargo build -q --release --bin datspin-scan && cargo build -q --release --bin datspin-scan --target x86_64-pc-windows-gnu)

# every licence text the program must carry
L=$S/LICENSES.txt; line() { printf '\n%s\n%s\n\n' "$(printf '=%.0s' {1..80})" "$1"; }
cargo about generate --locked --fail -c packaging/about.toml packaging/about.hbs -o "$S/crates.txt"
(cd scan && cargo about generate --locked --fail -c ../packaging/about.toml ../packaging/about.hbs -o "$S/crates-scan.txt")
{ echo "Datspin PDF $V"; echo; cat LICENSE; line "Noto Sans CJK JP (a part of it)"; cat assets/fonts/OFL.txt
  line "PDFium (chromium/8230, built by pdfium-binaries)"; cat third_party/pdfium/LICENSE
  for f in third_party/pdfium/licenses/*; do line "PDFium: $(basename "$f")"; case $f in *.html) python3 -c 'import html,re,sys; t=re.sub(r"<(script|style).*?</\1>", "", open(sys.argv[1], encoding="utf-8").read(), flags=re.S); print(re.sub(r"\n\s*\n+", "\n\n", html.unescape(re.sub(r"<[^>]+>", "", t))))' "$f";; *) cat "$f";; esac; done
  cat "$S/crates.txt"; line "The part that cleans up scans (datspin-scan)"; cat "$S/crates-scan.txt"; } | tr -d '\r' > "$L"

# Windows
W=$S/win; mkdir "$W"; cp target/x86_64-pc-windows-gnu/release/datspin-pdf.exe "$W/datspin-pdf.exe"; cp scan/target/x86_64-pc-windows-gnu/release/datspin-scan.exe third_party/pdfium/pdfium.dll assets/icons/icon.ico "$W/"
sed 's/$/\r/' "$L" > "$W/LICENSES.txt"
makensis -V2 "-DOUT=$R/work/dist/datspin-pdf-$V-setup.exe" "-DFROM=$W" "-DVERSION=$V" packaging/installer.nsi

[ -x work/tools/msix-src/.vs/bin/makemsix ] && bash scripts/msix.sh "$W"

# Ubuntu
D=$S/deb; P=$D/usr/lib/datspin-pdf; mkdir -p "$P" "$D/usr/bin" "$D/usr/share/applications" "$D/usr/share/doc/datspin-pdf" "$D/DEBIAN"
install -m755 target/release/datspin-pdf "$P/datspin-pdf"; install -m755 scan/target/release/datspin-scan "$P/datspin-scan"; install -m644 third_party/pdfium/libpdfium.so "$P/"; install -m644 "$L" "$P/LICENSES.txt"
ln -s ../lib/datspin-pdf/datspin-pdf "$D/usr/bin/datspin-pdf"; ln -s ../lib/datspin-pdf/datspin-scan "$D/usr/bin/datspin-scan"; ln -s ../../../lib/datspin-pdf/LICENSES.txt "$D/usr/share/doc/datspin-pdf/copyright"
for i in 32x32:32x32 128x128:128x128 128x128@2x:256x256; do mkdir -p "$D/usr/share/icons/hicolor/${i#*:}/apps"; install -m644 "assets/icons/${i%:*}.png" "$D/usr/share/icons/hicolor/${i#*:}/apps/datspin-pdf.png"; done
cat > "$D/usr/share/applications/datspin-pdf.desktop" <<X
[Desktop Entry]
Type=Application
Name=Datspin PDF
Comment=View, mark, present and rearrange PDFs
Comment[ja]=PDF の閲覧・書き込み・発表・編集
Exec=datspin-pdf %f
Icon=datspin-pdf
Categories=Office;Viewer;
MimeType=application/pdf;
StartupWMClass=datspin-pdf
X
cat > "$D/DEBIAN/control" <<X
Package: datspin-pdf
Version: $V
Architecture: amd64
Maintainer: yoshida-kd <133851592+yoshida-kd@users.noreply.github.com>
Installed-Size: $(du -sk "$D/usr" | cut -f1)
Depends: libc6 (>= 2.39), libgcc-s1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0
Recommends: xdg-desktop-portal, fonts-noto-cjk, cups-client
Section: text
Priority: optional
Description: View, mark, present and rearrange PDFs
 Datspin PDF opens PDFs at once, marks them, shows them as a slideshow with
 speaker notes on a second screen, and rearranges, adds and removes pages.
X
dpkg-deb --root-owner-group -Zxz -b "$D" "work/dist/datspin-pdf_${V}_amd64.deb" >/dev/null
bash scripts/zotero.sh
ls -l work/dist; echo "made in $S"
bash scripts/speed.sh
