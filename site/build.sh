#!/bin/sh
# The guide (site/guide*.md) and the reference of datspin-scan (docs/datspin-scan.md) as pages, in the look of the rest (pandoc; as Octavo's):
#   sh site/build.sh OUT   ->  OUT/guide/, OUT/ja/guide/, OUT/datspin-scan/
set -eu
out=${1:?usage: sh site/build.sh OUT}; here=$(cd "$(dirname "$0")" && pwd)
if pandoc --help | grep -q -- '--syntax-highlighting'; then nohl=--syntax-highlighting=none; else nohl=--no-highlight; fi
page() {  # source, target, language, title, description, words above the contents, root, home, slug
  mkdir -p "$(dirname "$2")"
  pandoc "$1" -f markdown+gfm_auto_identifiers+east_asian_line_breaks -t html5 --template "$here/guide.html" --toc --toc-depth=3 --wrap=none "$nohl" \
    -V lang="$3" -V "$3=1" -M pagetitle="$4" -V description="$5" -V toclabel="$6" -V root="$7" -V home="$8" -V slug="$9" -V "nav_$9=1" -o "$2"
}
page "$here/guide.md" "$out/guide/index.html" en "Datspin PDF guide" "How to read, mark, edit, black out and present with Datspin PDF." "Contents" "../" "../" guide
page "$here/guide.ja.md" "$out/ja/guide/index.html" ja "Datspin PDF 手引き" "Datspin PDF の使い方。読む、書き込む、直す、墨消しする、発表する。" "目次" "../../" "../" guide
page "$here/../docs/datspin-scan.md" "$out/datspin-scan/index.html" en "datspin-scan" "The command datspin-scan: scanned books made easier to read, the words of a PDF, for programs and AI assistants." "Contents" "../" "../" scan
