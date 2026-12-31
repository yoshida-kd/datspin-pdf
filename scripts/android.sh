#!/bin/bash
# The Android app (a trial): android.sh [arm64|x86_64] -> work/dist/datspin-pdf-VERSION-android-ARCH.apk. No Gradle: Rust, javac, d8, aapt2.
# Needs work/tools/android/sdk (platforms;android-36, build-tools;36.0.0, ndk;29.0.14206865) and a JDK in work/tools/android/jdk (Temurin 21).
# Signed with a key made here once (work/android/key.jks): keep it, an app is only replaced by one of the same key.
set -euo pipefail
cd "$(dirname "$0")/.."; R=$PWD A=${1:-arm64} V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
S=$R/work/tools/android/sdk B=$R/work/tools/android/sdk/build-tools/36.0.0 J=$R/work/tools/android/sdk/platforms/android-36/android.jar N=$R/work/tools/android/sdk/ndk/29.0.14206865/toolchains/llvm/prebuilt/linux-x86_64/bin
export JAVA_HOME=$R/work/tools/android/jdk PATH="$R/work/tools/android/jdk/bin:$PATH"
case $A in arm64) T=aarch64-linux-android L=arm64-v8a P=arm64;; x86_64) T=x86_64-linux-android L=x86_64 P=x64;; *) echo "arm64 or x86_64"; exit 1;; esac
O=$R/work/android/$A; mkdir -p "$O/lib/$L" "$O/classes" "$O/res/drawable" work/dist
# PDFium, checked
declare -A SUM=([arm64]=ed3c3ea004f2ebba30b1f9f3866a6fdf16895cf2be135a7d276441e10d07cae8 [x64]=922abf8b534ad141235f4b8ae42281782b48d7d9d17fc6f91bd290949bc4f1a1)
F=${XDG_CACHE_HOME:-$HOME/.cache}/datspin-pdf/pdfium-android-$P-8230.tgz
echo "${SUM[$P]}  $F" | sha256sum -c --status 2>/dev/null || { curl -fsSL --retry 3 -o "$F" "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/8230/pdfium-android-$P.tgz"; echo "${SUM[$P]}  $F" | sha256sum -c; }
tar xzf "$F" -C "$O/lib/$L" --strip-components=1 lib/libpdfium.so
# the window library with our changes for pens
if [ ! -f work/android/winit/.patched ] || [ android/winit.patch -nt work/android/winit/.patched ]; then
  cargo fetch --manifest-path android/Cargo.toml
  mkdir -p work/android; find work/android/winit -mindepth 1 -delete 2>/dev/null || true
  cp -r "$(ls -d ~/.cargo/registry/src/*/winit-0.30.13)/." work/android/winit/
  patch -s -d work/android/winit -p1 < android/winit.patch; touch work/android/winit/.patched
fi
U=${T//-/_}
export "CARGO_TARGET_${U^^}_LINKER=$N/${T}29-clang" "CC_$U=$N/${T}29-clang" "AR_$U=$N/llvm-ar"
# 16 KB pages: newer devices want them
export "CARGO_TARGET_${U^^}_RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384"
cargo build --release --target "$T" --manifest-path android/Cargo.toml --target-dir work/android/target --config "patch.crates-io.winit.path='$R/work/android/winit'"
cp "work/android/target/$T/release/libdatspin_pdf.so" "$O/lib/$L/"
# Java, the package, its signature
find "$O/classes" -mindepth 1 -delete
javac -nowarn --release 17 -classpath "$J" -d "$O/classes" $(find android/java -name '*.java')
"$B/d8" --release --min-api 29 --lib "$J" --output "$O" $(find "$O/classes" -name '*.class')
# every licence text the app must carry
mkdir -p "$O/assets"; line() { printf '\n%s\n%s\n\n' "$(printf '=%.0s' {1..60})" "$1"; }
sed "s/^targets = .*/targets = [\"$T\"]/" packaging/about.toml > "$O/about.toml"
work/tools/cargo/bin/cargo-about generate --manifest-path android/Cargo.toml --fail -c "$O/about.toml" packaging/about.hbs -o "$O/crates.txt"
{ echo "Datspin PDF $V"; echo; cat LICENSE; line "Noto Sans CJK JP (a part of it)"; cat assets/fonts/OFL.txt; line "PDFium (chromium/8230, built by pdfium-binaries)"
  tar xzOf "$F" LICENSE; for f in $(tar tzf "$F" | grep '^licenses/.*[^/]$'); do line "PDFium: $(basename "$f")"; case $f in *.html) tar xzOf "$F" "$f" | python3 -c 'import html,re,sys; t=re.sub(r"<(script|style).*?</\1>", "", sys.stdin.read(), flags=re.S); print(re.sub(r"\n\s*\n+", "\n\n", html.unescape(re.sub(r"<[^>]+>", "", t))))';; *) tar xzOf "$F" "$f";; esac; done
  cat "$O/crates.txt"; } | tr -d '\r' > "$O/assets/LICENSES.txt"
# the ground and the picture in two layers: the system cuts them to its own shape
rm -f "$O/res/drawable/icon.png"; mkdir -p "$O/res/drawable-xxxhdpi" "$O/res/drawable-anydpi-v26"; cp assets/icons/android.png "$O/res/drawable-xxxhdpi/icon_front.png"
echo '<shape xmlns:android="http://schemas.android.com/apk/res/android"><solid android:color="#c40000"/></shape>' > "$O/res/drawable/icon_back.xml"
echo '<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android"><background android:drawable="@drawable/icon_back"/><foreground android:drawable="@drawable/icon_front"/></adaptive-icon>' > "$O/res/drawable-anydpi-v26/icon.xml"
"$B/aapt2" compile --dir "$O/res" -o "$O/res.zip"
"$B/aapt2" link -I "$J" -A "$O/assets" --manifest android/AndroidManifest.xml -o "$O/raw.apk" "$O/res.zip"
(cd "$O" && zip -q raw.apk classes.dex && zip -q -0 raw.apk "lib/$L/libdatspin_pdf.so" "lib/$L/libpdfium.so")
"$B/zipalign" -f -P 16 4 "$O/raw.apk" "$O/aligned.apk"
K=$R/work/android/key.jks
[ -f "$K" ] || { umask 077; head -c 24 /dev/urandom | base64 > "$K.pass"; keytool -genkeypair -keystore "$K" -storepass:file "$K.pass" -keypass:file "$K.pass" -alias datspin -keyalg RSA -keysize 3072 -validity 20000 -dname "CN=Datspin PDF trial" 2>/dev/null; }
X=work/dist/datspin-pdf-$V-android-$A.apk
"$B/apksigner" sign --ks "$K" --ks-pass "file:$K.pass" --out "$X" "$O/aligned.apk"; rm -f "$X.idsig"
"$B/apksigner" verify "$X" && "$B/zipalign" -c -P 16 4 "$X" && ls -l "$X"
