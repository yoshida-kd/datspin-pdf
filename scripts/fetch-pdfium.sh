#!/bin/bash
# PDFium as a library (github.com/bblanchon/pdfium-binaries, MIT build scripts; PDFium BSD-3-Clause and its parts) into
# third_party/pdfium/. Downloaded once into ~/.cache/datspin-pdf and checked against the SHA-256 written here.
set -euo pipefail
cd "$(dirname "$0")/.."; V=8230 C=${XDG_CACHE_HOME:-$HOME/.cache}/datspin-pdf; mkdir -p "$C" third_party/pdfium
# macOS has a sha256sum that does otherwise
[ "$(uname)" != Darwin ] || sha256sum() { shasum -a 256 "$@"; }
get() {
  local f=$C/pdfium-$1-x64-$V.tgz
  echo "$2  $f" | sha256sum -c --status 2>/dev/null || { curl -fL --retry 3 -o "$f" "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/$V/pdfium-$1-x64.tgz"; echo "$2  $f" | sha256sum -c; }
  tar xzf "$f" -C third_party/pdfium --strip-components=1 "$3"
}
get win 87e9e231c61305fb571cd18e2fa19f9d95a2f3604bd2214a82153da9bfaebdfa bin/pdfium.dll
get linux c6574db9540041abed514ec5ab51a764a281b9c36bee764b81397ac39ead63a8 lib/libpdfium.so
if [ "$(uname)" = Darwin ]; then
  f=$C/pdfium-mac-univ-$V.tgz; curl -fL --retry 3 -o "$f" "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/$V/pdfium-mac-univ.tgz"
  echo "e22a14f8bc8e4f735d1884f003d080da5bb61a1af7d23b6a899f9951a6a8dec0  $f" | sha256sum -c; tar xzf "$f" -C third_party/pdfium --strip-components=1 lib/libpdfium.dylib
fi
tar xzf "$C/pdfium-win-x64-$V.tgz" -C third_party/pdfium LICENSE licenses
ls third_party/pdfium
