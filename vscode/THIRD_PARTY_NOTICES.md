# Third-party software

Datspin PDF Viewer itself is under the MIT License (`LICENSE`). It ships:

| Software | Version | License | Where |
|---|---|---|---|
| [PDFium](https://pdfium.googlesource.com/pdfium/) (The PDFium Authors) as WebAssembly, built by [pdfium-lib](https://github.com/paulocoutinhox/pdfium-lib) | chromium/8046 (pdfium-lib 8046d) | BSD-3-Clause; built in: FreeType (FTL), libjpeg-turbo (IJG, BSD-3-Clause, zlib), OpenJPEG (BSD-2-Clause), Little CMS (MIT), zlib, AGG 2.3, fast_float (MIT), dragonbox (BSL-1.0), Abseil (Apache-2.0); pdfium-lib and Emscripten glue MIT | `media/pdfium/`; license texts in `media/pdfium/LICENSES.md` |
| [Noto Sans CJK JP](https://github.com/notofonts/noto-cjk) Regular (Adobe, Google), the JIS / CP932 characters only | 2.004 | SIL Open Font License 1.1 | `media/fonts/NotoSansJP-Regular.otf` (for PDFs whose Japanese fonts are not embedded); license text in `media/fonts/OFL.txt` |
