# Datspin PDF Viewer

**VS Code の速い PDF ビューワーです。とても大きな PDF も、Remote-SSH 越しでも、すぐに開きます。**

[English](README.md)

PDF を開くだけです。準備もサイドバーも設定もなく、PDF を開くまで何も動きません。外へは何も送りません。

- **大きなファイル。** VS Code が作業している機械（Remote-SSH ならリモート）にある 8 MB を超える PDF は、丸ごとは送らず、読む部分だけを回線に通します。
- **検索とコピー。** Ctrl+F（Cmd+F）で言葉を探せます。文字を選んでコピーできます。
- **移動。** リンク、しおり（Ctrl+Shift+O）、ページの名前、ページへ移動（Ctrl+G）、ページの縮小一覧、戻る・進む（Alt+← / Alt+→）。
- **書き直されたら。** LaTeX・Quarto・Typst などでファイルが変わると、同じ場所のまま読み直します。
- **パスワード付きの PDF** と、フォントを埋め込んでいない日本語に対応します。

入れると、`.pdf` はすべてこのビューワーで開きます。ほかのビューワーで開くには、タブのメニューの「エディターを開き直す」から選びます。

見るためのもので、PDF を書き換えることはありません。

## ライセンス

MIT です。[PDFium](https://pdfium.googlesource.com/pdfium/)（BSD-3-Clause ほか）と Noto Sans CJK JP（OFL）を同梱しています。[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) をご覧ください。
