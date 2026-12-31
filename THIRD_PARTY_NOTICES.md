# Third-party software

Datspin PDF is under the MIT License (`LICENSE`). It is built with, and ships, the following. The program carries all the
texts in `LICENSES.txt` (made by `scripts/bundle.sh`).

| Software | License | Where |
|---|---|---|
| [PDFium](https://pdfium.googlesource.com/pdfium/) (The PDFium Authors), chromium/8230, built by [pdfium-binaries](https://github.com/bblanchon/pdfium-binaries) (its scripts: MIT) | BSD-3-Clause and Apache-2.0; the parts built in have licenses of their own | beside the program; fetched by `scripts/fetch-pdfium.sh` with the texts |
| [Noto Sans CJK JP](https://github.com/notofonts/noto-cjk) Regular (Adobe, Google) 2.004, the JIS / CP932 characters only | SIL Open Font License 1.1 | `assets/fonts/`, in the program |
| The Rust crates in `Cargo.lock` | MIT, Apache-2.0, BSD, ISC, BSL-1.0, IJG, Unicode-3.0 and others | in the program |

This software is based in part on the work of the Independent JPEG Group.

The part that reads letters (`ocr/`, an installer of its own made by `scripts/ocr.sh`) ships besides:

| Software | License | Where |
|---|---|---|
| [NDLOCR-Lite](https://github.com/ndl-lab/ndlocr-lite) 2.0.0 (National Diet Library, Japan): its models as they are; its steps, written anew in Rust | CC BY 4.0 (`ocr/LICENCE-NDLOCR.txt`) | `ocr/`, the models beside the program |
| [ONNX Runtime](https://github.com/microsoft/onnxruntime) 1.32.0 (Microsoft) | MIT; the parts built in have licenses of their own | beside the program |
| The Rust crates in `ocr/Cargo.lock` | MIT, Apache-2.0 and others | in the program |

The part that cleans up scans (`scan/`, `datspin-scan` beside the program) has the Rust crates in `scan/Cargo.lock`: MIT, Apache-2.0 and others.
[Real-ESRGAN](https://github.com/xinntao/Real-ESRGAN) (BSD-3-Clause) is started when somebody has put it there; it is not shipped.

## Results made to agree

`scan/` (cleaning of scans) computes blurs, resizing, morphology, labelling and non-local means the way [OpenCV](https://opencv.org/) 4 (Apache License 2.0) does, so
that the results are the same. It contains neither OpenCV's code nor its library.
