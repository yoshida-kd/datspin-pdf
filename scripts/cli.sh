#!/bin/bash
# datspin-scan by itself, for those who do not have Datspin PDF (its installers bring it along): a folder with the program, PDFium and the licences.
# Out: work/dist/cli/ : win-x64 (zip), linux-x64 (tar.xz). After scripts/bundle.sh.
set -euo pipefail
cd "$(dirname "$0")/.."; R=$PWD; export PATH="$R/work/tools/cargo/bin:$PATH"
V=$(sed -n 's/^version = "\(.*\)"/\1/p' scan/Cargo.toml | head -1); S=$(mktemp -d); mkdir -p work/dist/cli
(cd scan && cargo build -q --release --bin datspin-scan && cargo build -q --release --bin datspin-scan --target x86_64-pc-windows-gnu && cargo about generate --locked --fail -c ../packaging/about.toml ../packaging/about.hbs -o "$S/crates.txt")
line() { printf '\n%s\n%s\n\n' "$(printf '=%.0s' {1..80})" "$1"; }
{ echo "datspin-scan $V"; echo; cat LICENSE; line "PDFium (chromium/8230, built by pdfium-binaries)"; cat third_party/pdfium/LICENSE
  for f in third_party/pdfium/licenses/*; do line "PDFium: $(basename "$f")"; case $f in *.html) python3 -c 'import html,re,sys; t=re.sub(r"<(script|style).*?</\1>", "", open(sys.argv[1], encoding="utf-8").read(), flags=re.S); print(re.sub(r"\n\s*\n+", "\n\n", html.unescape(re.sub(r"<[^>]+>", "", t))))' "$f";; *) cat "$f";; esac; done
  cat "$S/crates.txt"; } | tr -d '\r' > "$S/LICENSES.txt"
W=$S/w/datspin-scan-$V L=$S/l/datspin-scan-$V; mkdir -p "$W" "$L"
cp scan/target/x86_64-pc-windows-gnu/release/datspin-scan.exe third_party/pdfium/pdfium.dll "$W/"; sed 's/$/\r/' "$S/LICENSES.txt" > "$W/LICENSES.txt"; cp docs/datspin-scan.md "$W/README.md"
install -m755 scan/target/release/datspin-scan "$L/"; install -m644 third_party/pdfium/libpdfium.so "$S/LICENSES.txt" "$L/"; install -m644 docs/datspin-scan.md "$L/README.md"
rm -f "work/dist/cli/datspin-scan-$V-win-x64.zip"; (cd "$S/w" && zip -qr "$R/work/dist/cli/datspin-scan-$V-win-x64.zip" .)
tar -C "$S/l" --owner=0 --group=0 -cJf "work/dist/cli/datspin-scan-$V-linux-x64.tar.xz" "datspin-scan-$V"
ls -l work/dist/cli
