# Datspin PDF

**A fast PDF app: read, mark, edit, black out and present. Nothing leaves your machine.**

[日本語](README.ja.md) · Download: [yoshida-kd.github.io/datspin-pdf](https://yoshida-kd.github.io/datspin-pdf/)

![A page with marks and a comment](site/images/window-en.png)

- **Read.** Find (also words broken over a line), bookmarks, thumbnails, tabs, two pages side by side, rotated view, dark colours, pages in white on black
- **Mark.** Highlighter, underline, strike out, pen, shapes, text, comments typed or by hand. They go into the PDF as standard annotations. Forms can be filled in
- **Edit.** Order, turn, delete, add (PDFs and pictures) and take out pages, crop margins, number pages, make files smaller, take off a password you may take off
- **Black out.** The words and pictures under the black are taken out of the file for good, and that is checked before a new file is written
- **Present.** Two screens: the slides, and on yours the next slide, notes and a clock
- Japanese and English

It never goes on the network. "Look for a new version" opens a page in your browser.

## Three programs

| | |
|---|---|
| **Datspin PDF** | the app: Windows 10 and 11, Ubuntu 24.04 and later; macOS 13 and later and Android 10 and later as trials |
| **[Datspin PDF Viewer](vscode/README.md)** | an extension of VS Code that shows PDFs, and nothing else |
| **[datspin-scan](docs/datspin-scan.md)** | a command that makes scanned books easier to read, and gives the words of a PDF; for other programs, too. It comes with the app |

**Datspin PDF OCR**, a part installed separately (140 MB), reads the letters of scanned pages (printed Japanese, NDLOCR-Lite of the National Diet Library, Japan).

## Building

Rust, then `bash scripts/fetch-pdfium.sh`, `cargo test`, `cargo build --release`. To start it from the build folder:
`DATSPIN_PDFIUM=third_party/pdfium/libpdfium.so target/release/datspin-pdf FILE.pdf`. The installers are made on Linux: `scripts/bundle.sh`, `scripts/mac.sh`, `scripts/android.sh`.

## Licence

MIT. What ships with it: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
