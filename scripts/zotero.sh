#!/bin/bash
# The Zotero plugin: zotero.sh -> work/dist/datspin-pdf-zotero-VERSION.xpi; zotero.sh test -> tried in a real Zotero on a virtual
# screen (work/tools/zotero, unpacked from zotero.org), with the steps of scripts/zotero-test.js.
set -euo pipefail
cd "$(dirname "$0")/.."; R=$PWD
V=$(python3 -c 'import json; print(json.load(open("zotero/manifest.json"))["version"])'); X=$R/work/dist/datspin-pdf-zotero-$V.xpi
mkdir -p work/dist; rm -f "$X"; (cd zotero && python3 - "$X" <<'P'
import os, sys, zipfile
z = zipfile.ZipFile(sys.argv[1], "w", zipfile.ZIP_DEFLATED)
for d, _, l in sorted(os.walk(".")):
    for f in sorted(l): p = os.path.relpath(os.path.join(d, f)); z.write(p, p.replace(os.sep, "/"))
P
)
echo "$X"
[ "${1:-}" = test ] || exit 0
W=$R/work/zotero; rm -rf "$W"; mkdir -p "$W/profile/extensions" "$W/data" "$W/tester"
cp "$X" "$W/profile/extensions/datspin-pdf@yoshida-kd.github.io.xpi"
cat > "$W/tester/manifest.json" <<'J'
{ "manifest_version": 2, "name": "tester", "version": "1", "applications": { "zotero": { "id": "tester@example.com", "update_url": "https://example.com/u.json", "strict_min_version": "8.0", "strict_max_version": "11.*" } } }
J
cp scripts/zotero-test.js "$W/tester/bootstrap.js"; cp work/speed/plain.pdf "$W/in.pdf"
(cd "$W/tester" && python3 -c 'import zipfile; z=zipfile.ZipFile("../profile/extensions/tester@example.com.xpi","w"); z.write("manifest.json"); z.write("bootstrap.js")')
# stands for the program: writes down what it is given
printf '#!/bin/bash\nprintf "%%s\\n" "$@" >> "%s/called"\n' "$W" > "$W/app"; chmod +x "$W/app"
cat > "$W/profile/user.js" <<J
user_pref("extensions.autoDisableScopes", 0);
user_pref("extensions.zotero.dataDir", "$W/data"); user_pref("extensions.zotero.useDataDir", true);
user_pref("extensions.zotero.firstRunGuidance", false); user_pref("extensions.zotero.firstRun2", false); user_pref("extensions.zotero.automaticScraperUpdates", false);
user_pref("extensions.zotero.sync.autoSync", false); user_pref("app.update.enabled", false); user_pref("intl.locale.requested", "${ZLANG:-ja-JP}");
user_pref("extensions.datspin-pdf.app", "$W/app"); user_pref("tester.dir", "$W");
user_pref("tester.stay", true); user_pref("extensions.zotero.httpServer.localAPI.enabled", ${ZAPI:-true}); user_pref("extensions.zotero.httpServer.port", 23919);
J
Z=${ZOTERO:-$(ls -d "$R"/work/tools/zotero/Zotero_*/zotero)}               # ZOTERO: another version
env -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS HOME="$W" timeout 200 xvfb-run -a -s "-screen 0 1400x900x24" "$Z" -no-remote -profile "$W/profile" -debug-text > "$W/log" 2>&1 &
for _ in $(seq 160); do [ -f "$W/paths" ] || [ -f "$W/result" ] && break; sleep 0.5; done
# the program asks this Zotero (another port than the one of a person's own)
if [ -f "$W/paths" ]; then
  mkdir -p "$W/config/io.github.yoshida-kd.datspin-pdf"; echo '{"at":[0,0],"size":[1280,860],"max":false,"scale":1.0,"files":{},"lang":1}' > "$W/config/io.github.yoshida-kd.datspin-pdf/native.json"
  n=0; while read -r p; do n=$((n + 1))
    DATSPIN_ZOTERO=23919 DATSPIN_TEST="$(printf 'wait 2500\nshot %s/s%s.ppm\nwait 100\nmove 440 372\ndown\nmove 700 372\nup\nwait 100\ndo Quote\ndo Zotero\ndo Memo\nwait 1500\nquit' "$W" $n)" XDG_CONFIG_HOME="$W/config" DATSPIN_PDFIUM="$R/third_party/pdfium/libpdfium.so" env -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS \
      timeout 60 xvfb-run -a -s "-screen 0 1500x1000x24" "$R/target/release/datspin-pdf" "$p" 2>&1 | grep -v ^ms | tee "$W/said$n" | sed "s/^/program $n: /"
  done < "$W/paths"
fi
touch "$W/go"; wait || true
cat "$W/result" 2>/dev/null || { echo "no result"; grep -iE "error|datspin|tester" "$W/log" | head -30; exit 1; }
! grep -q "^FAILED" "$W/result" && grep -q "^done" "$W/result"
[ "${ZAPI:-true}" = false ] || { grep -q '\[@yamada2020, p' "$W/said1" && grep -q 'あとで引いた線' "$W/said1" && grep -q 'あとで引いた線' "$W/said2" && ! grep -q '「x」\|“x”' "$W/said2"; }
