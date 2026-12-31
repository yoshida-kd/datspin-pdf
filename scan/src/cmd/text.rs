//! The words of a PDF as Markdown: a page's own, or, where it has none, read off its scan by datspin-ocr (ocr/), when that is installed.
//! And its pages as pictures, for those who have them read elsewhere: nothing is ever sent from here. (Refolio's `text`.)
use crate::pdf::Book;
use datspin_scan::book::Source;
use datspin_scan::geometry::{estimate_skew, straighten};
use datspin_scan::illum::flatten;
use datspin_scan::img::{grey, round, shrink, Grey};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

type Res<T> = Result<T, String>;
fn err(e: impl std::fmt::Display) -> String { e.to_string() }
/// Fewer letters (spaces not counted) are a stamp or a page number: such a page is read off its scan.
const LEAST: usize = 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Engine { Auto, Layer, Ocr }
/// By what a page was read. The names are those that Octavo and Priorwork know.
pub fn named(by: Engine) -> &'static str { if by == Engine::Layer { "layer" } else { "ndlocr" } }

/// "1-5,8" from 0, in their order; nothing: all.
pub fn pages(s: Option<&str>, n: usize) -> Res<Vec<usize>> {
    let Some(s) = s else { return Ok((0..n).collect()) };
    let mut o = vec![];
    for p in s.split(',') {
        let (a, b) = p.trim().split_once('-').unwrap_or((p.trim(), p.trim()));
        let one = |v: &str| v.trim().parse::<usize>().map_err(|_| format!("--pages: {s} (as 1-5,8)"));
        let (a, b) = (one(a)?, one(b)?);
        if a < 1 || b > n || a > b { return Err(format!("--pages {s}: the PDF has {n} pages")); }
        for p in a - 1..b { if !o.contains(&p) { o.push(p); } }
    }
    Ok(o)
}
/// 1-3,5 of pages from 0.
fn spans(l: &[usize]) -> String {
    let mut o: Vec<(usize, usize)> = vec![];
    for p in l { match o.last_mut() { Some(q) if q.1 + 1 == *p => q.1 = *p, _ => o.push((*p, *p)) } }
    o.iter().map(|(a, b)| if a == b { (a + 1).to_string() } else { format!("{}-{}", a + 1, b + 1) }).collect::<Vec<_>>().join(",")
}

/// The folder of the reading program: where it is said to be, or where it is installed (the same places as Datspin PDF looks in).
fn home() -> Option<PathBuf> {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let mut l: Vec<PathBuf> = env("DATSPIN_OCR").into_iter().collect();
    if cfg!(windows) { l.extend(env("LOCALAPPDATA").map(|d| d.join("Datspin PDF OCR"))); } else {
        l.extend(env("XDG_DATA_HOME").or_else(|| Some(env("HOME")?.join(".local/share"))).map(|d| d.join("datspin-pdf-ocr")));
        l.push("/usr/lib/datspin-pdf-ocr".into());
    }
    l.into_iter().map(|d| d.join(if cfg!(windows) { "datspin-ocr.exe" } else { "datspin-ocr" })).find(|p| p.is_file())
}
/// It ends when its input is closed, which is when this is dropped.
struct Reader { child: Child, to: Option<ChildStdin>, from: std::io::BufReader<ChildStdout> }
impl Reader {
    fn new(exe: &Path) -> Res<Reader> {
        let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let cache = if cfg!(windows) { exe.with_file_name("cache") } else { env("XDG_CACHE_HOME").or_else(|| Some(env("HOME")?.join(".cache"))).unwrap_or_else(std::env::temp_dir).join("datspin-pdf/ocr") };
        let mut c = Command::new(exe);
        c.arg(cache).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
        let mut child = c.spawn().map_err(|e| format!("{}: {e}", exe.display()))?;
        let (to, from) = (child.stdin.take(), std::io::BufReader::new(child.stdout.take().ok_or("pipe")?));
        let mut r = Reader { child, to, from };
        r.line()?;
        Ok(r)
    }
    fn line(&mut self) -> Res<String> {
        let mut l = String::new();
        if self.from.read_line(&mut l).map_err(err)? > 0 { return Ok(l); }
        // it ended: why, in its own words
        self.to = None;
        let mut why = String::new();
        if let Some(e) = self.child.stderr.take() { let _ = e.take(2000).read_to_string(&mut why); }
        Err(format!("datspin-ocr: {}", why.lines().find(|l| !l.trim().is_empty()).unwrap_or("it ended")))
    }
    /// The lines of a page, in the order they are read in.
    fn read(&mut self, g: &Grey) -> Res<Vec<String>> {
        let mut b = Vec::with_capacity(8 + g.w * g.h * 3);
        b.extend((g.w as u32).to_le_bytes());
        b.extend((g.h as u32).to_le_bytes());
        if g.c == 3 { b.extend(g.px.chunks_exact(3).flat_map(|q| [q[2], q[1], q[0]])); } else { b.extend(g.px.iter().flat_map(|v| [*v; 3])); }
        // when that fails it has ended, and line() tells why
        if let Some(to) = &mut self.to { let _ = to.write_all(&b).and_then(|()| to.flush()); }
        Ok(strings(&self.line()?))
    }
}
impl Drop for Reader { fn drop(&mut self) { self.to = None; let _ = self.child.wait(); } }
/// All strings in a line of JSON: of what datspin-ocr says only the text is one.
fn strings(s: &str) -> Vec<String> {
    let (mut o, mut l) = (vec![], s.chars());
    while l.by_ref().any(|c| c == '"') {
        let mut t = String::new();
        while let Some(c) = l.next() {
            match c {
                '"' => break,
                '\\' => match l.next() { Some('n') => t.push('\n'), Some('t') => t.push('\t'), Some('r') => t.push('\r'), Some('u') => t.extend(u32::from_str_radix(&l.by_ref().take(4).collect::<String>(), 16).ok().and_then(char::from_u32)), Some('b' | 'f') | None => {} Some(c) => t.push(c) },
                c => t.push(c),
            }
        }
        o.push(t);
    }
    o
}
/// As it is read best: the lines level, the shadow of the spine lifted.
fn cleaned(g: Grey) -> Grey {
    let g = if g.c == 3 { grey(&g) } else { g };
    let a = estimate_skew(&g);
    flatten(&if a.abs() > 0.05 { straighten(&g, a, 0.).0 } else { g }, None, false)
}

/// What could not be read, and which pages (from 0) have no words of their own when that is why.
pub struct Fault { pub why: String, pub bare: Vec<usize> }
impl From<String> for Fault { fn from(why: String) -> Self { Fault { why, bare: vec![] } } }
/// "=== page N ===" and the words of each page; and by what each was read.
pub fn markdown(b: &Book, l: &[usize], engine: Engine, clean: bool, mut told: impl FnMut(usize, usize)) -> Result<(String, Vec<(usize, Engine)>), Fault> {
    let mut o: Vec<Option<(String, Engine)>> = vec![None; l.len()];
    if engine != Engine::Ocr {
        for (o, p) in o.iter_mut().zip(l) {
            let t = b.words(*p)?;
            if engine == Engine::Layer || t.chars().filter(|c| !c.is_whitespace()).count() >= LEAST { *o = Some((t, Engine::Layer)); }
        }
    }
    let rest: Vec<usize> = (0..l.len()).filter(|i| o[*i].is_none()).collect();
    if !rest.is_empty() {
        let bare = || rest.iter().map(|i| l[*i]).collect::<Vec<_>>();
        let exe = home().ok_or_else(|| Fault { why: format!("pages {}: no words of their own, and Datspin PDF OCR, which reads them off the scan, is not installed", spans(&bare())), bare: bare() })?;
        let mut r = Reader::new(&exe)?;
        for (k, i) in rest.iter().enumerate() {
            let g = b.picture(l[*i])?;
            let g = if clean { cleaned(g) } else { g };
            o[*i] = Some((r.read(&g)?.join("\n"), Engine::Ocr));
            told(k + 1, rest.len());
        }
    }
    let o: Vec<(String, Engine)> = o.into_iter().flatten().collect();
    let text = l.iter().zip(&o).map(|(p, (t, _))| format!("=== page {} ===\n\n{}", p + 1, t.trim_end())).collect::<Vec<_>>().join("\n\n") + "\n";
    Ok((text, l.iter().copied().zip(o.iter().map(|o| o.1)).collect()))
}
/// Pages as PNG, page-0001.png and so on, of so many dots an inch at the most; a page that is a scan as it was scanned.
pub fn pictures(b: &Book, l: &[usize], dpi: f64, out: &Path, mut told: impl FnMut(usize, usize)) -> Res<Vec<PathBuf>> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let files: Vec<PathBuf> = l.iter().map(|p| out.join(format!("page-{:04}.png", p + 1))).collect();
    if let Some(f) = files.iter().find(|f| f.exists()) { return Err(format!("{} is there already", f.display())); }
    for (k, (p, f)) in l.iter().zip(&files).enumerate() {
        let g = b.picture(*p)?;
        let q = &b.papers()[*p];
        let s = q.w.max(q.h) / 72. * dpi / g.w.max(g.h) as f64;
        let g = if s < 1. { shrink(&g, round(g.w as f64 * s).max(1) as usize, round(g.h as f64 * s).max(1) as usize) } else { g };
        datspin_scan::sr::write_png(f, &g, 8)?;
        told(k + 1, l.len());
    }
    Ok(files)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn which_pages() {
        assert_eq!(pages(Some("1-3, 5,2"), 6).unwrap(), [0, 1, 2, 4]);
        assert_eq!(pages(None, 2).unwrap(), [0, 1]);
        for s in ["0", "7", "3-2", "x", "", "1-"] { assert!(pages(Some(s), 6).is_err(), "{s}"); }
        assert_eq!(spans(&[0, 1, 2, 4, 6, 7]), "1-3,5,7-8");
    }
    #[test]
    fn what_the_reader_says() {
        assert_eq!(strings(r#"[[1,2,3,4,false,"課長 \"補佐\" \\ \u0001a"],[5,6,7,8,true,"髙橋"]]"#), ["課長 \"補佐\" \\ \u{1}a", "髙橋"]);
        assert!(strings("[]\n").is_empty());
    }
}
