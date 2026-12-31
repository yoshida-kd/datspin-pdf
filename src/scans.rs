//! A scanned book made easier to read, as a PDF of its own: the work is done by a program beside this one (scan/, datspin-scan),
//! which reads the file itself; here it is started, told apart by lines of JSON, and its book opened in a new tab.
use super::*;
use crate::marks::err;
use std::io::{BufRead, Read};

/// Fell: it ended without a word.
enum Tell { At(bool, u64, u64), Done(Result<Made, String>), Fell(String) }
/// A book that was made: its pages; scans parted otherwise than those about them, and pages with a hand on the print, from 1.
#[derive(Debug, PartialEq, Default)]
struct Made { pages: u64, odd: Vec<u64>, hands: Vec<u64> }
/// A book on its way. The program ends when its standard input is closed, and leaves nothing behind: so it does when this is dropped, or when we are gone.
pub struct Making { from: PathBuf, to: PathBuf, right: bool, /** the GPU may be used */ gpu: bool, tell: Receiver<Tell>, _tie: std::process::ChildStdin, made: Option<Made> }

/// Where the program is.
pub fn home() -> Option<PathBuf> {
    static AT: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    AT.get_or_init(|| {
        if cfg!(target_os = "android") { return None; }
        let n = if cfg!(windows) { "datspin-scan.exe" } else { "datspin-scan" };
        // links are followed: /usr/bin/datspin-pdf is one
        let beside = std::env::current_exe().ok().map(|p| p.canonicalize().unwrap_or(p).with_file_name(n));
        std::env::var_os("DATSPIN_SCAN").map(PathBuf::from).into_iter().chain(beside).find(|p| p.is_file())
    }).clone()
}
/// Is it in the menu? Not for now (the user, 2026-12-31); with DATSPIN_SCAN it is, for trying it. The command itself is shipped as before.
pub fn offered() -> bool { std::env::var_os("DATSPIN_SCAN").is_some() && home().is_some() }
/// A line of the program. None: nothing for us.
fn heard(l: &str) -> Option<Tell> {
    let v: serde_json::Value = serde_json::from_str(l).ok()?;
    let n = |k: &str| v[k].as_u64().unwrap_or(0);
    let list = |k: &str| v[k].as_array().map_or(vec![], |l| l.iter().filter_map(serde_json::Value::as_u64).collect());
    match v["event"].as_str()? {
        "progress" => Some(Tell::At(v["stage"] == "make", n("done"), n("total"))),
        "result" => Some(Tell::Done(Ok(Made { pages: n("pages"), odd: list("odd_splits"), hands: list("hands") }))),
        "error" => Some(Tell::Done(Err(v["message"].as_str().unwrap_or("?").into()))),
        _ => None,
    }
}
fn begin(exe: &Path, from: &Path, to: &Path, right: bool, gpu: bool, wake: impl Fn() + Send + 'static) -> Result<Making, String> {
    let mut c = std::process::Command::new(exe);
    c.args(["--json", "--tied", "--force", "--binding", if right { "right" } else { "left" }, "--gpu", if gpu { "auto" } else { "off" }, "--"]).arg(from).arg(to).env("DATSPIN_PDFIUM", library());
    c.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000 | 0x4000);      // no console; below the window's own work
    let mut p = c.spawn().map_err(err)?;
    let (tie, out) = (p.stdin.take().ok_or("pipe")?, p.stdout.take().ok_or("pipe")?);
    let (say, tell) = channel();
    std::thread::spawn(move || {
        let mut done = false;
        for l in std::io::BufReader::new(out).lines().map_while(Result::ok) {
            if let Some(t) = heard(&l) { done |= matches!(t, Tell::Done(_)); let _ = say.send(t); wake(); }
        }
        // it fell: why, in its own words
        let mut why = String::new();
        if let Some(e) = p.stderr.take() { let _ = e.take(2000).read_to_string(&mut why); }
        let end = p.wait();
        if !done { let _ = say.send(Tell::Fell(why.lines().find(|l| !l.trim().is_empty()).map_or_else(|| end.map_or_else(err, |s| s.to_string()), |l| l.trim().into()))); wake(); }
    });
    Ok(Making { from: from.into(), to: to.into(), right, gpu, tell, _tie: tie, made: None })
}
/// 3, 5, 8…
fn few(l: &[u64]) -> String { let mut s = l.iter().take(8).map(u64::to_string).collect::<Vec<_>>().join(", "); if l.len() > 8 { s.push('…'); } s }
impl App {
    pub fn makes_scan(&self) -> bool { self.making.is_some() }
    /// Begins, after it was asked how the book is read; or stops.
    pub fn act_scan(&mut self) {
        if self.making.take().is_some() { self.message = tr("スキャンの整形をやめました。").into(); self.wake(); return; }
        if self.m.locked { self.message = tr("この PDF は保護されています。「パスワードを外す」で保存し直すと整形できます。").into(); return; }
        if self.doc.is_some() && home().is_some() { self.ask = Some((Ask::Scan, Field::default())); self.wake(); }
    }
    pub fn scan_begin(&mut self, right: bool) {
        let (Some(exe), Some(path)) = (home(), self.doc.as_ref().map(|d| d.path.clone())) else { return };
        let Some(to) = self.where_to(&path, tr("-読みやすい版")) else { return };
        self.wake();
        let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.into());
        if real(&to) == real(&path) || self.tab_of(&to).is_some() { self.message = tr("そのファイルは開いています。別の名前にしてください。").into(); return; }
        self.scan_go(&exe, &path, &to, right, true);
    }
    fn scan_go(&mut self, exe: &Path, from: &Path, to: &Path, right: bool, gpu: bool) {
        let proxy = self.proxy.clone();
        match begin(exe, from, to, right, gpu, move || if let Some(p) = proxy.get() { let _ = p.send_event(()); }) {
            Ok(m) => { self.making = Some(m); self.message = tr("スキャンを整形しています…").into(); }
            Err(e) => self.message = say!("スキャンを整形できませんでした: {e}", "Could not clean up the scan: {e}"),
        }
    }
    /// At each turn of the loop: how far it is; the book is opened once nothing else is being done.
    pub fn scan_come(&mut self) {
        let Some(m) = &mut self.making else { return };
        let mut end = None;
        while let Ok(t) = m.tell.try_recv() {
            match t {
                Tell::At(make, i, n) => self.message = if make { say!("スキャンを整形しています… 仕上げ {i} / {n} ページ", "Cleaning up the scan… making page {i} of {n}") } else { say!("スキャンを整形しています… 下調べ {i} / {n} 枚", "Cleaning up the scan… looking at {i} of {n}") },
                // a driver of a GPU can take the whole program with it: once more without
                Tell::Fell(_) if m.gpu => { let (from, to, right) = (m.from.clone(), m.to.clone(), m.right); self.making = None; if let Some(exe) = home() { self.scan_go(&exe, &from, &to, right, false); } self.wake(); return; }
                Tell::Fell(e) => { end = Some(Err(e)); break; }
                Tell::Done(d) => { end = Some(d); break; }
            }
            if let Some(w) = &self.window { w.request_redraw(); }
        }
        match end {
            Some(Err(e)) => { self.making = None; self.message = say!("スキャンを整形できませんでした: {e}", "Could not clean up the scan: {e}"); self.wake(); }
            Some(Ok(d)) => m.made = Some(d),
            None => {}
        }
        if self.making.as_ref().is_none_or(|m| m.made.is_none()) { return; }
        if self.m.typing() || self.m.pad.open || self.inking().is_some() || self.e.is_some() || self.p.is_some() || self.ask.is_some() || self.busy.is_some() || self.blacking.is_some() {
            let t = tr("スキャンの整形ができました。今の作業を終えると開きます。");
            if self.message != t { self.message = t.into(); self.wake(); }
            return;
        }
        let Some((to, d)) = self.making.take().and_then(|m| Some((m.to, m.made?))) else { return };
        test::note(|| format!("made {d:?}"));
        self.open(to);
        let mut t = say!("{} ページの読みやすい版ができました。", "The cleaned-up book is ready: {} pages.", d.pages);
        if !d.odd.is_empty() { t += &say!("分け方を見てほしい見開き（元の PDF のページ）: {}。", " Spreads to be looked at (pages of the original): {}.", few(&d.odd)); }
        if !d.hands.is_empty() { t += &say!("手が文字にかかったページ: {}。", " Pages with a hand on the print: {}.", few(&d.hands)); }
        self.message = t;
        self.wake();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_the_program_says() {
        assert!(matches!(heard(r#"{"event":"progress","stage":"look","done":3,"total":9}"#), Some(Tell::At(false, 3, 9))));
        let Some(Tell::Done(Ok(m))) = heard(r#"{"event":"result","out":"/a \"b\".pdf","scans":9,"pages":18,"size":"a5","dpi":400,"scale":1.000,"odd_splits":[2],"hands":[]}"#) else { panic!() };
        assert_eq!(m, Made { pages: 18, odd: vec![2], hands: vec![] });
        assert!(matches!(heard(r#"{"event":"error","message":"no"}"#), Some(Tell::Done(Err(e))) if e == "no"));
        assert!(heard("PDFium says").is_none());
    }
}
