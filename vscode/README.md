# Datspin PDF Viewer

**A fast PDF viewer for VS Code. Even huge PDFs open at once, over Remote-SSH too.**

[日本語](README.ja.md)

Open a PDF: that is all. There is nothing to set up, no sidebar and no settings, and nothing runs until a PDF is opened.
The extension sends nothing anywhere.

- **Big files.** A PDF of more than 8 MB on the machine VS Code works on (the remote one, over Remote-SSH) is not sent whole:
  only the parts that are read cross the connection.
- **Find and copy.** Ctrl+F (Cmd+F) finds words, and text can be selected and copied.
- **Getting around.** Links, bookmarks (Ctrl+Shift+O), page labels, go to page (Ctrl+G), page thumbnails, back and forward
  (Alt+Left / Alt+Right).
- **Written again?** When the file changes (LaTeX, Quarto, Typst …), it is read again at the same place.
- **Passwords**, and Japanese text whose font the PDF does not embed.

It becomes the viewer for every `.pdf`. For another one: *Reopen Editor With…* in the tab's menu.

It only shows PDFs; it does not change them.

## Licenses

MIT. [PDFium](https://pdfium.googlesource.com/pdfium/) (BSD-3-Clause and others) and Noto Sans CJK JP (OFL) are shipped with it: see
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
