// The big button offers the file for the reader's system, the others stand under it. Found out here, in the browser; nothing is sent.
// Without this script the button leads to the list.
(function () {
  var u = navigator.userAgent, ja = document.documentElement.lang === "ja", touch = navigator.maxTouchPoints > 1;
  var phone = /Android|iPhone|iPad|iPod/.test(u) || /Macintosh/.test(u) && touch;
  var os = phone ? "" : /Windows/.test(u) ? "windows" : /Macintosh/.test(u) ? "macos" : /Linux|X11/.test(u) && !/CrOS/.test(u) ? "linux" : "";
  var b = document.getElementById("get"), n = document.getElementById("get-note");
  var names = { windows: "Windows", linux: "Ubuntu", macos: ja ? "macOS（試験版）" : "macOS (a trial)" };
  function file(o) { return document.getElementById("get-" + o).querySelector("a").href; }
  if (phone) {
    // nothing to install here: the page goes to the computer
    n.textContent = ja ? "Windows・Ubuntu・Mac 用のアプリです。パソコンで開いてください。" : "The app is for Windows, Ubuntu and Mac. Open this page on a computer.";
    if (navigator.share) {
      b.textContent = ja ? "パソコンに送る" : "Send to my computer";
      b.addEventListener("click", function (e) { e.preventDefault(); navigator.share({ title: "Datspin PDF", url: location.href.split("#")[0] }).catch(function () {}); });
    } else b.hidden = true;
    return;
  }
  if (!os) return;
  b.href = file(os);
  b.textContent = ja ? { windows: "Windows 版をダウンロード", macos: "Mac 版をダウンロード（試験版）", linux: "Ubuntu 版をダウンロード" }[os] : { windows: "Download for Windows", macos: "Download for Mac (a trial)", linux: "Download for Ubuntu" }[os];
  var p = document.getElementById("get-" + os).querySelector("p"), l = document.createElement("span");
  if (p) n.innerHTML = p.innerHTML;
  l.className = "others";
  l.append(ja ? "ほかの OS: " : "Other systems: ");
  Object.keys(names).filter(function (o) { return o !== os; }).forEach(function (o, i) { var a = document.createElement("a"); a.href = file(o); a.textContent = names[o]; if (i) l.append(ja ? " ・ " : " · "); l.append(a); });
  n.append(l);
})();
