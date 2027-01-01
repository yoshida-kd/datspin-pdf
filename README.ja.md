# Datspin PDF

**速い PDF アプリです。読む、書き込む、直す、墨消しする、発表する。ファイルは外へ送りません。**

[English](README.md) · ダウンロード: [yoshida-kd.github.io/datspin-pdf](https://yoshida-kd.github.io/datspin-pdf/ja/)

![書き込みとコメントのあるページ](site/images/window-ja.png)

- **読む**: 検索（行をまたぐ語も）、しおり、ページの一覧、タブ、見開き、表示の回転、暗い配色、ページの白黒反転
- **書き込む**: 蛍光ペン、下線、取り消し線、ペン、図形、文字、コメント（文字でも手書きでも）。標準の注釈として PDF に入ります。フォームにも記入できます
- **直す**: ページの並べ替え・回転・削除・追加（PDF と画像）・抜き出し、余白の切り取り、ページ番号、ファイルを小さく、外す権限のあるパスワードを外す
- **墨消しする**: 塗った所の文字や絵をファイルから完全に取り除き、消えたことを確かめてから、別のファイルに保存します
- **発表する**: 2 画面。手元には次のスライド、メモ、時計が出ます
- 画面の言葉は日本語と英語

アプリは通信しません。「新しい版を確かめる」は、ブラウザーでページを開くだけです。

## 三つのプログラム

| | |
|---|---|
| **Datspin PDF** | アプリ本体。Windows 10・11、Ubuntu 24.04 以降。macOS 13 以降と Android 10 以降は試験版 |
| **[Datspin PDF Viewer](vscode/README.ja.md)** | VS Code で PDF を見るだけの拡張機能 |
| **[datspin-scan](docs/datspin-scan.md)** | スキャンした本を読みやすくし、PDF の文字を取り出すコマンド。ほかのプログラムからも使えます。アプリに付いています |

スキャンしたページの文字を読み取る部品 **Datspin PDF OCR**（140 MB）は、別に入れます。印刷された日本語のためのもので、国立国会図書館の NDLOCR-Lite を使っています。

## 作り方

Rust を入れて、`bash scripts/fetch-pdfium.sh`、`cargo test`、`cargo build --release`。組んだ場所でそのまま動かすには
`DATSPIN_PDFIUM=third_party/pdfium/libpdfium.so target/release/datspin-pdf ファイル.pdf`。配布用のファイルは Linux で作ります（`scripts/bundle.sh`、`scripts/mac.sh`、`scripts/android.sh`）。

## ライセンス

MIT。一緒に配っているもの: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
