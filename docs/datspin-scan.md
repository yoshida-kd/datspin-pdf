# datspin-scan

A command for scanned PDFs, also for other programs and AI agents. It makes a scanned book easier to read, gives the words of a PDF as
Markdown, and its pages as pictures. It works on this machine only: nothing is sent, nothing is fetched. The PDF it reads is never changed.

## Where it is
With Datspin PDF: `%LOCALAPPDATA%\Datspin PDF\datspin-scan.exe` (Windows), `/usr/bin/datspin-scan` (Ubuntu), `Datspin PDF.app/Contents/MacOS/datspin-scan`
(macOS). From the Microsoft Store it is in the PATH, by `%LOCALAPPDATA%\Microsoft\WindowsApps\datspin-scan.exe`. By itself: unpack it anywhere, PDFium beside it, and put the folder in the PATH. A program that calls it looks in the PATH first, then there.

Pages without words are read by **Datspin PDF OCR**, installed separately: `%LOCALAPPDATA%\Datspin PDF OCR`, `/usr/lib/datspin-pdf-ocr`,
`~/.local/share/datspin-pdf-ocr`, or the folder `DATSPIN_OCR` names. There is none for macOS yet.

## Commands (`datspin-scan --help` has every option)
| Command | What it does |
|---|---|
| `datspin-scan IN.pdf OUT.pdf` | A book: spreads parted, pages straight and flat, paper white, all on one paper size. `--binding right` for books read from the right |
| `datspin-scan text IN.pdf` | The words as Markdown, `=== page N ===` before each page |
| `datspin-scan pictures IN.pdf OUT_DIR` | Pages as `page-0001.png`, ... (150 dpi at the most, `--dpi`), upright; for a vision model |
| `datspin-scan images`, `rows`, `upscale`, `guard` | For pages kept as pictures |

A file that is there is not written over without `--force`.

## For programs: `--json`
Lines of JSON on the standard output: any number of `{"event":"progress","stage":S,"done":N,"total":N}`, then exactly one
`{"event":"result",...}` (exit code 0) or `{"event":"error","message":...}` (exit code 1). Unknown keys and stages are to be passed over.

`text` gives `src`, `pages` (how many), `engines` (page number as a string: `layer`, the PDF's own words, or `ndlocr`, read off the page), `out`
(null without `--out`) and, without `--out`, `text`. `--engine auto` (default): a page's own words when it has 20 letters or more, else it is read;
`layer`: never read; `ndlocr`: all read. Its error has `without_text`: the pages (numbers from 1) that have no words while Datspin PDF OCR is not
installed, else an empty list. A program with a vision model of its own can then ask for `--engine layer`, and have those pages by `pictures --pages`.

`pictures` gives `src`, `pages` and `pictures` (the files, in the order asked for).

`datspin-scan --version` prints `datspin-scan X.Y.Z`.
