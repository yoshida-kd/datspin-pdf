// The big button offers the file for the reader's system. Found out here, in the browser; nothing is sent. Without this script it leads to the list.
(function () {
  var u = navigator.userAgent, ja = document.documentElement.lang === "ja", touch = navigator.maxTouchPoints > 1;
  var os = /Android|iPhone|iPad|iPod/.test(u) || /Macintosh/.test(u) && touch ? "" : /Windows/.test(u) ? "windows" : /Macintosh/.test(u) ? "macos" : /Linux|X11/.test(u) && !/CrOS/.test(u) ? "linux" : "";
  var b = document.getElementById("get"), n = document.getElementById("get-note"), row = document.getElementById("get-" + os);
  if (!os) { if (/Android|iPhone|iPad|iPod/.test(u) || touch) n.textContent = ja ? "Windows・Ubuntu・Mac 用のアプリです。パソコンで開いてください。" : "The app is for Windows, Ubuntu and Mac: open this page on a computer."; return; }
  b.href = row.querySelector("a").href;
  b.textContent = ja ? { windows: "Windows 版をダウンロード", macos: "Mac 版をダウンロード（試験版）", linux: "Ubuntu 版をダウンロード" }[os] : { windows: "Download for Windows", macos: "Download for Mac (a trial)", linux: "Download for Ubuntu" }[os];
  var p = row.querySelector("p"), other = document.createElement("a");
  if (p) n.innerHTML = p.innerHTML + " ";
  other.href = "#download"; other.textContent = ja ? "ほかの OS" : "Other systems"; n.appendChild(other);
})();
