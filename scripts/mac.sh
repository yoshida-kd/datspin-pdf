#!/bin/bash
# The macOS app, made on Linux: mac.sh -> work/dist/datspin-pdf-VERSION-mac.zip (Apple silicon and Intel in one, macOS 13 and later, as PDFium).
# Without Apple's SDK: the libraries of the system are only named (stubs written here, no symbols), and each symbol is looked up
# when the program starts. The linker is Rust's own (ld64.lld). Signed only for the machine itself ("ad hoc", rcodesign:
# `cargo install apple-codesign --root work/tools/cargo`) unless Apple's certificate is there: see the end.
set -euo pipefail
cd "$(dirname "$0")/.."; R=$PWD V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1) O=$R/work/mac; export PATH="$R/work/tools/cargo/bin:$PATH"
K=$O/sdk; mkdir -p "$K/usr/lib" "$O/out" work/dist
stub() { mkdir -p "$(dirname "$1")"; printf -- "--- !tapi-tbd\ntbd-version: 4\ntargets: [ x86_64-macos, arm64-macos ]\ninstall-name: '%s'\ncurrent-version: 1\ncompatibility-version: 1\n...\n" "$2" > "$1"; }
for l in System:System.B objc:objc.A iconv:iconv.2 c:System.B m:System.B; do stub "$K/usr/lib/lib${l%:*}.tbd" "/usr/lib/lib${l#*:}.dylib"; done
for f in AppKit:C Foundation:C CoreFoundation:A CoreGraphics:A QuartzCore:A Carbon:A CoreVideo:A ApplicationServices:A; do n=${f%:*}; stub "$K/System/Library/Frameworks/$n.framework/$n.tbd" "/System/Library/Frameworks/$n.framework/Versions/${f#*:}/$n"; done
L=$(rustc --print sysroot)/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld
export SDKROOT=$K MACOSX_DEPLOYMENT_TARGET=13.0
for t in aarch64 x86_64; do
  U=CARGO_TARGET_$(tr a-z A-Z <<< $t)_APPLE_DARWIN
  export "${U}_RUSTFLAGS=-C linker=$L -C linker-flavor=ld64.lld -C link-arg=-undefined -C link-arg=dynamic_lookup -C llvm-args=-inline-threshold=5"
  cargo build --release --target $t-apple-darwin
  (cd scan && cargo build --release --bin datspin-scan --target $t-apple-darwin)
done

# PDFium for both, checked
F=${XDG_CACHE_HOME:-$HOME/.cache}/datspin-pdf/pdfium-mac-univ-8230.tgz S=e22a14f8bc8e4f735d1884f003d080da5bb61a1af7d23b6a899f9951a6a8dec0
echo "$S  $F" | sha256sum -c --status 2>/dev/null || { curl -fsSL --retry 3 -o "$F" https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/8230/pdfium-mac-univ.tgz; echo "$S  $F" | sha256sum -c; }

# the bundle
A="$O/out/Datspin PDF.app"; [ -d "$A" ] && find "$A" -delete; mkdir -p "$A/Contents/MacOS" "$A/Contents/Frameworks" "$A/Contents/Resources/ja.lproj" "$A/Contents/Resources/en.lproj"; C="$A/Contents"
rcodesign macho-universal-create -o "$C/MacOS/datspin-pdf" target/aarch64-apple-darwin/release/datspin-pdf target/x86_64-apple-darwin/release/datspin-pdf; chmod 755 "$C/MacOS/datspin-pdf"
rcodesign macho-universal-create -o "$C/MacOS/datspin-scan" scan/target/aarch64-apple-darwin/release/datspin-scan scan/target/x86_64-apple-darwin/release/datspin-scan; chmod 755 "$C/MacOS/datspin-scan"
tar xzf "$F" -C "$C/Frameworks" --strip-components=1 lib/libpdfium.dylib; chmod 755 "$C/Frameworks/libpdfium.dylib"
T=$O/icon; mkdir -p "$T"
python3 - "$C/Resources/icon.icns" "$T" <<'P'
import struct, subprocess, sys
# icon.svg in the sizes of an .icns: PNG pictures behind a name of four letters each; the picture leaves the edge free that Apple's do
out = b""
for name, z in [("icp4", 16), ("icp5", 32), ("ic07", 128), ("ic08", 256), ("ic09", 512), ("ic10", 1024), ("ic11", 32), ("ic12", 64), ("ic13", 256), ("ic14", 512)]:
    f = f"{sys.argv[2]}/{z}.png"
    k = round(z * 0.82)
    subprocess.run(["rsvg-convert", "-w", str(k), "-h", str(k), "assets/icons/icon.svg", "-o", f + ".in"], check=True)
    subprocess.run(["convert", f + ".in", "-background", "none", "-gravity", "center", "-extent", f"{z}x{z}", "PNG32:" + f], check=True)
    b = open(f, "rb").read()
    out += name.encode() + struct.pack(">I", len(b) + 8) + b
open(sys.argv[1], "wb").write(b"icns" + struct.pack(">I", len(out) + 8) + out)
P
say() { printf '"%s" = "%s";\n' "$@"; }
W=(NSDocumentsFolderUsageDescription NSDesktopFolderUsageDescription NSDownloadsFolderUsageDescription NSNetworkVolumesUsageDescription NSRemovableVolumesUsageDescription NSFileProviderDomainUsageDescription)
for w in "${W[@]}"; do say "$w" "PDF とノートを読み書きします。" >> "$C/Resources/ja.lproj/InfoPlist.strings"; say "$w" "To read and write your PDFs and notes." >> "$C/Resources/en.lproj/InfoPlist.strings"; done
cat > "$C/Info.plist" <<X
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>io.github.yoshida-kd.datspin-pdf</string>
<key>CFBundleName</key><string>Datspin PDF</string>
<key>CFBundleDisplayName</key><string>Datspin PDF</string>
<key>CFBundleExecutable</key><string>datspin-pdf</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
<key>CFBundleShortVersionString</key><string>$V</string>
<key>CFBundleVersion</key><string>$V</string>
<key>CFBundleDevelopmentRegion</key><string>en</string>
<key>CFBundleLocalizations</key><array><string>en</string><string>ja</string></array>
<key>LSMinimumSystemVersion</key><string>13.0</string>
<key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSSupportsAutomaticGraphicsSwitching</key><true/>
$(for w in "${W[@]}"; do echo "<key>$w</key><string>To read and write your PDFs and notes.</string>"; done)
<key>CFBundleDocumentTypes</key><array><dict>
<key>CFBundleTypeName</key><string>PDF</string><key>CFBundleTypeRole</key><string>Editor</string>
<key>LSHandlerRank</key><string>Alternate</string><key>LSItemContentTypes</key><array><string>com.adobe.pdf</string></array>
</dict></array>
</dict></plist>
X
python3 -c 'import plistlib,sys; plistlib.load(open(sys.argv[1],"rb"))' "$C/Info.plist"

# every licence text the app must carry
line() { printf '\n%s\n%s\n\n' "$(printf '=%.0s' {1..80})" "$1"; }
sed 's/^targets = .*/targets = ["aarch64-apple-darwin", "x86_64-apple-darwin"]/' packaging/about.toml > "$O/about.toml"
cargo about generate --locked --fail -c "$O/about.toml" packaging/about.hbs -o "$O/crates.txt"
(cd scan && cargo about generate --locked --fail -c "$O/about.toml" ../packaging/about.hbs -o "$O/crates-scan.txt")
{ echo "Datspin PDF $V"; echo; cat LICENSE; line "Noto Sans CJK JP (a part of it)"; cat assets/fonts/OFL.txt; line "PDFium (chromium/8230, built by pdfium-binaries)"; tar xzOf "$F" LICENSE
  for f in $(tar tzf "$F" | grep '^licenses/.*[^/]$'); do line "PDFium: $(basename "$f")"; case $f in *.html) tar xzOf "$F" "$f" | python3 -c 'import html,re,sys; t=re.sub(r"<(script|style).*?</\1>", "", sys.stdin.read(), flags=re.S); print(re.sub(r"\n\s*\n+", "\n\n", html.unescape(re.sub(r"<[^>]+>", "", t))))';; *) tar xzOf "$F" "$f";; esac; done
  cat "$O/crates.txt"; line "The part that cleans up scans (datspin-scan)"; cat "$O/crates-scan.txt"; } | tr -d '\r' > "$C/Resources/LICENSES.txt"

# Signed. With Apple's certificate (scripts/apple.sh puts it together, once) also looked at by Apple ("notarized") and the answer
# fastened to the app: it then opens like any other. Without: only for the machine itself, what Apple silicon asks for at the least,
# and the person has to allow it once.
Q=${DATSPIN_APPLE:-$HOME/.config/datspin-pdf-apple}
if [ -f "$Q/cert.p12" ]; then
  rcodesign sign --for-notarization --p12-file "$Q/cert.p12" --p12-password-file "$Q/cert.pass" "$A" > "$O/sign.log" 2>&1 || { tail -20 "$O/sign.log"; exit 1; }
  rcodesign notary-submit --api-key-file "$Q/notary.json" --staple "$A" > "$O/notary.log" 2>&1 || { tail -40 "$O/notary.log"; exit 1; }
  echo "signed and notarized"
else
  rcodesign sign "$A" > "$O/sign.log" 2>&1 || { tail -20 "$O/sign.log"; exit 1; }
  echo "NOT notarized: macOS will ask (no certificate in $Q)"
fi
Z=$R/work/dist/datspin-pdf-$V-mac.zip; rm -f "$Z"; (cd "$O/out" && zip -qry "$Z" "Datspin PDF.app"); ls -l "$Z"
