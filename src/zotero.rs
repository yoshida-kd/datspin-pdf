//! PDFs that Zotero keeps. There the PDF as it came and the copy with marks are two files (the plugin in zotero/ makes the
//! copy); the first is not written over by mistake. What the paper is, and what was marked in Zotero's own reader, is asked of
//! the Zotero on this computer (its local API, when it is allowed there). Nothing of Zotero is changed.
use crate::marks::{Mark, What};
use crate::{lang::tr, App, Do};
use serde_json::Value;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;


/// A file in Zotero's storage: the key of its attachment, and whether it is the PDF as it came.
#[derive(Clone, PartialEq, Debug)]
pub struct Held { pub key: String, pub first: bool }
/// How the plugin ends the names of its copies (zotero/locale), the Japanese one as codes: it is no word of the window.
const ENDINGS: [&str; 2] = ["\u{ff08}\u{66f8}\u{304d}\u{8fbc}\u{307f}\u{ff09}", " (marked)"];

/// .../storage/ABCD2345/name.pdf, beside Zotero's database
pub fn held(p: &Path) -> Option<Held> {
    let dir = p.parent()?;
    let key = dir.file_name()?.to_str()?;
    if key.len() != 8 || !key.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) { return None; }
    let store = dir.parent()?;
    if store.file_name()? != "storage" || !store.parent()?.join("zotero.sqlite").is_file() { return None; }
    let name = p.file_stem()?.to_string_lossy();
    // a second one of the same name gets a number
    let name = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ');
    Some(Held { key: key.into(), first: !ENDINGS.iter().any(|e| name.ends_with(e)) })
}
/// Shows the attachment in Zotero, when nothing more is known of it.
pub fn link(h: &Held) -> String { format!("zotero://select/library/items/{}", h.key) }
/// What the program was started with: a file, and a page (from 1). Zotero and others give Adobe's `/A page=N`, on Linux `-p N`.
pub fn started(l: impl Iterator<Item = std::ffi::OsString>, is_file: impl Fn(&Path) -> bool) -> (Option<PathBuf>, Option<usize>) {
    let (mut file, mut page, mut l) = (None, None, l);
    while let Some(a) = l.next() {
        let next = |l: &mut dyn Iterator<Item = std::ffi::OsString>| l.next().map(|v| v.to_string_lossy().into_owned()).unwrap_or_default();
        match a.to_str() {
            Some("/A" | "/a") => page = next(&mut l).split(['&', '#']).find_map(|q| q.strip_prefix("page=")?.parse().ok()).or(page),
            Some("-p" | "--page") => page = next(&mut l).parse().ok().or(page),
            _ => { let p = PathBuf::from(a); if file.is_none() && is_file(&p) { file = Some(p); } }
        }
    }
    (file, page.filter(|n| *n > 0))
}

// ---- what Zotero knows of the paper
/// who, year: as Zotero sums them up; cite: the key citations are made with; to: the paper itself in Zotero.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Paper { pub title: String, pub who: String, pub year: String, pub cite: Option<String>, pub to: String, pub seen: Vec<Seen> }
/// A mark made in Zotero's reader: its page, kind, words, note and colour; boxes and lines in the PDF's own points.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Seen { pub page: usize, pub kind: String, pub text: String, pub note: String, pub colour: String, pub boxes: Vec<[f32; 4]>, pub lines: Vec<Vec<f32>>, pub wide: f32 }
#[derive(Clone, PartialEq, Debug)]
pub enum Answer { Off, Shut, None, Paper(Paper) }

/// One question to the Zotero of this computer: the state and what it said.
fn get(port: u16, path: &str) -> Option<(u16, String)> {
    let at = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = std::net::TcpStream::connect_timeout(&at, Duration::from_millis(500)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    s.set_write_timeout(Some(Duration::from_secs(2))).ok()?;
    write!(s, "GET /api/{path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nZotero-API-Version: 3\r\nConnection: close\r\n\r\n").ok()?;
    let mut b = vec![];
    s.take(50_000_000).read_to_end(&mut b).ok()?;
    let cut = b.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&b[..cut]).to_lowercase();
    let state = head.split(' ').nth(1)?.parse().ok()?;
    let body = if head.contains("transfer-encoding: chunked") { whole(&b[cut + 4..]) } else { b[cut + 4..].to_vec() };
    Some((state, String::from_utf8_lossy(&body).into_owned()))
}
/// An answer sent in pieces, each after its length.
fn whole(mut b: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    while let Some(i) = b.windows(2).position(|w| w == b"\r\n") {
        let n = std::str::from_utf8(&b[..i]).ok().and_then(|s| usize::from_str_radix(s.split(';').next()?.trim(), 16).ok()).unwrap_or(0);
        if n == 0 || b.len() < i + 2 + n { break; }
        out.extend(&b[i + 2..i + 2 + n]);
        b = b.get(i + 4 + n..).unwrap_or_default();
    }
    out
}
fn json(port: u16, path: &str) -> Option<Value> { get(port, path).filter(|r| r.0 == 200).and_then(|r| serde_json::from_str(&r.1).ok()) }
/// Asks for the paper a stored file belongs to. Takes a moment: not on the window's thread.
pub fn ask(h: &Held, port: u16) -> Answer {
    let (state, words) = match get(port, &format!("users/0/items/{}", h.key)) { Some(r) => r, None => return Answer::Off };
    if state == 403 { return Answer::Shut; }
    let mut of = "users/0".to_string();
    let mut file: Option<Value> = if state == 200 { serde_json::from_str(&words).ok() } else { None };
    if file.is_none() {
        // in a library of a group
        for l in json(port, "users/0/groups").and_then(|v| v.as_array().cloned()).unwrap_or_default() {
            let Some(n) = l["id"].as_u64() else { continue };
            if let Some(v) = json(port, &format!("groups/{n}/items/{}", h.key)) { (of, file) = (format!("groups/{n}"), Some(v)); break; }
        }
    }
    let Some(file) = file else { return Answer::None };
    let paper = file["data"]["parentItem"].as_str().and_then(|k| json(port, &format!("{of}/items/{k}")));
    let mut p = read(paper.as_ref().unwrap_or(&file));
    p.to = format!("zotero://select/{}/items/{}", if of == "users/0" { "library".into() } else { of.clone() }, h.key);
    // of the PDF as it came all marks made in Zotero; beside a copy those made since: the older ones are in it
    let (from, since) = if h.first { (Some(h.key.clone()), String::new()) } else { (related(&file["data"]["relations"]), file["data"]["dateAdded"].as_str().unwrap_or("").to_string()) };
    if let Some(l) = from.and_then(|k| json(port, &format!("{of}/items/{k}/children?itemType=annotation"))) {
        p.seen = l.as_array().into_iter().flatten().filter(|a| a["data"]["dateAdded"].as_str().unwrap_or("") >= since.as_str()).filter_map(|a| seen(&a["data"])).collect();
    }
    Answer::Paper(p)
}
/// The key at the end of the first thing it is related to.
fn related(v: &Value) -> Option<String> { let v = &v["dc:relation"]; v.as_str().or_else(|| v[0].as_str())?.rsplit('/').next().map(Into::into) }
fn read(v: &Value) -> Paper {
    let (d, m) = (&v["data"], &v["meta"]);
    let s = |v: &Value| v.as_str().unwrap_or("").trim().to_string();
    let year: String = s(&m["parsedDate"]).chars().take_while(char::is_ascii_digit).collect();
    // older versions have it as a line under Extra
    let cite = Some(s(&d["citationKey"])).filter(|k| !k.is_empty()).or_else(|| d["extra"].as_str()?.lines().find_map(|l| { let (k, v) = l.split_once(':')?; k.trim().eq_ignore_ascii_case("citation key").then(|| v.trim().to_string()) }));
    Paper { title: s(&d["title"]), who: s(&m["creatorSummary"]), year, cite, ..Default::default() }
}
fn seen(d: &Value) -> Option<Seen> {
    let at: Value = serde_json::from_str(d["annotationPosition"].as_str()?).ok()?;
    let f = |v: &Value| v.as_f64().unwrap_or(0.) as f32;
    let list = |v: &Value| -> Vec<f32> { v.as_array().into_iter().flatten().map(f).collect() };
    let s = |k: &str| d[k].as_str().unwrap_or("").to_string();
    Some(Seen {
        page: at["pageIndex"].as_u64()? as usize, kind: s("annotationType"), text: s("annotationText"), note: s("annotationComment"), colour: Some(s("annotationColor")).filter(|c| c.len() == 7).unwrap_or("#ffd400".into()),
        boxes: at["rects"].as_array().into_iter().flatten().map(list).filter_map(|l| l.try_into().ok()).collect(),
        lines: at["paths"].as_array().into_iter().flatten().map(list).filter(|l| l.len() >= 4 && l.len() % 2 == 0).collect(), wide: f(&at["width"]).max(0.5),
    })
}
impl Seen {
    /// As a mark of ours, to be looked at only. map: from the PDF's points to shares of the page as shown (pdf.rs).
    pub fn mark(&self, map: &[f32; 6], (w, h): (f32, f32)) -> Option<Mark> {
        let at = |x: f32, y: f32| ((map[0] * x + map[2] * y + map[4]) * w, (map[1] * x + map[3] * y + map[5]) * h);
        let q: Vec<[f32; 5]> = self.boxes.iter().map(|b| { let (p, q) = (at(b[0], b[1]), at(b[2], b[3])); [p.0.min(q.0), p.1.min(q.1), (p.0 - q.0).abs(), (p.1 - q.1).abs(), 0.] }).collect();
        let what = match self.kind.as_str() {
            "highlight" => What::Highlight { q },
            "underline" => What::Underline { q },
            "note" => { let b = q.first()?; What::Note { x: b[0], y: b[1] } }
            "ink" => What::Ink { p: self.lines.first()?.chunks_exact(2).flat_map(|c| { let p = at(c[0], c[1]); [p.0, p.1] }).collect(), w: self.wide, soft: false, v: vec![] },
            // a place cut out as a picture, a text: a box around it
            _ => { let b = q.first()?; What::Ink { p: vec![b[0], b[1], b[0] + b[2], b[1], b[0] + b[2], b[1] + b[3], b[0], b[1] + b[3], b[0], b[1]], w: 1., soft: false, v: vec![0.8; 5] } }
        };
        Some(Mark { what, c: self.colour.clone(), s: self.note.clone(), m: String::new(), own: String::new(), hand: vec![] })
    }
}
impl Paper {
    /// For the bar: who, when, what.
    pub fn line(&self) -> String { [&self.who, &self.year, &self.title].into_iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("  ") }
}
/// Does it have Japanese letters?
fn japanese(s: &str) -> bool { s.chars().any(|c| matches!(c, '\u{3040}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}')) }
/// Lines put together: with a space, but not between Japanese letters.
fn joined(s: &str) -> String {
    let mut out = String::new();
    for w in s.split_whitespace() {
        if out.chars().last().is_some_and(|a| !(japanese(&a.to_string()) || "、。，．「」（）".contains(a)) || !w.starts_with(|b: char| japanese(&b.to_string()) || "、。，．「」（）".contains(b))) { out.push(' '); }
        out.push_str(w);
    }
    out
}
/// Words with where they are from, as Octavo and pandoc write it: "words" [@key, p. 3]. Without a key: (Smith, 2020, p. 3).
pub fn quoted(words: &str, paper: Option<&Paper>, pages: &str) -> String {
    let t = joined(words);
    let p = format!("{} {pages}", if pages.contains('-') { "pp." } else { "p." });
    let ja = japanese(&t);
    let from = match paper {
        Some(Paper { cite: Some(k), .. }) => format!("[@{k}, {p}]"),
        Some(q) if !(q.who.is_empty() && q.year.is_empty()) => { let l = [&q.who[..], &q.year, &p].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "); if ja { format!("（{l}）") } else { format!("({l})") } }
        _ => if ja { format!("（{p}）") } else { format!("({p})") },
    };
    match (t.is_empty(), ja) { (true, _) => from, (_, true) => format!("「{t}」{from}"), _ => format!("\u{201c}{t}\u{201d} {from}") }
}
/// Where that Zotero listens; another number only when it is tried out.
fn port() -> u16 { std::env::var("DATSPIN_ZOTERO").ok().and_then(|p| p.parse().ok()).unwrap_or(23119) }
impl App {
    pub fn paper(&self) -> Option<&Paper> { match self.papers.get(&self.doc.as_ref()?.zot.as_ref()?.key)? { Answer::Paper(p) => Some(p), _ => None } }
    /// Asks once the page is on the screen, and hears the answer. true: it is still to come.
    pub fn paper_come(&mut self) -> bool {
        if let Some((k, t)) = self.asking.take() {
            if !t.is_finished() { self.asking = Some((k, t)); return true; }
            if let Ok(a) = t.join() { self.papers.insert(k, a); self.name_window(); let l: Vec<usize> = self.doc.iter().flat_map(|d| d.texts.keys().copied()).collect(); for p in l { self.see(p); } self.wake(); }
        }
        let Some(h) = self.doc.as_ref().filter(|d| d.known && self.shown && !d.sheets.is_empty()).and_then(|d| d.zot.clone()) else { return false };
        if self.papers.contains_key(&h.key) { return false; }
        self.asking = Some((h.key.clone(), std::thread::spawn(move || ask(&h, port()))));
        true
    }
    /// The marks made in Zotero's reader go on a page that has been read.
    pub fn see(&mut self, page: usize) {
        let (Some(p), Some(d)) = (self.paper(), &self.doc) else { return };
        let (Some(t), Some(z)) = (d.texts.get(&page), d.sizes.get(page)) else { return };
        let l: Vec<_> = p.seen.iter().filter(|s| s.page == page).filter_map(|s| s.mark(&t.map, *z)).map(std::sync::Arc::new).collect();
        if l.is_empty() { self.m.seen.remove(&page); } else { self.m.seen.insert(page, l); self.wake(); }
    }
    fn label(&self, page: usize) -> String { self.doc.as_ref().and_then(|d| d.names.get(page)).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| (page + 1).to_string()) }
    /// Zotero is there but does not answer: how to allow it.
    fn barred(&self) -> bool { self.doc.as_ref().and_then(|d| self.papers.get(&d.zot.as_ref()?.key)).is_some_and(|a| *a == Answer::Shut) }
    pub fn act_paper(&mut self, what: Do) {
        match what {
            Do::Quote => {
                let (s, r) = (self.chosen(), self.range());
                let Some((a, b)) = r.filter(|_| !s.trim().is_empty()) else { self.message = tr("先に、引用する文を選んでください。").into(); return };
                let (a, b) = (self.label(a.0), self.label(b.0));
                let t = quoted(&s, self.paper(), &if a == b { a } else { format!("{a}-{b}") });
                self.message = if self.barred() { tr("コピーしました。Zotero の設定の「詳細」で、「このコンピュータ上の他のアプリケーション…」にチェックを入れると、著者や引用のキーも付きます。").into() } else { say!("コピーしました: {}", "Copied: {}", t.chars().take(60).collect::<String>()) };
                self.put_words(t);
            }
            // all pages have to be read for it
            Do::Memo => { self.memo = true; if self.side != Some(crate::Side::Notes) { self.set_side(Some(crate::Side::Notes)); } self.memo_done(); }
            _ => {}
        }
    }
    /// The reading notes: what was marked, with its pages, as Markdown on the clipboard.
    pub fn memo_done(&mut self) {
        if !self.memo { return; }
        if !self.read_all() { self.message = tr("ページを読んでいます…").into(); return; }
        self.memo = false;
        let paper = self.paper().cloned();
        let mut l = self.memo_marks();
        if let Some(p) = &paper { for s in &p.seen { let at = s.mark(&self.doc.as_ref().and_then(|d| d.texts.get(&s.page)).map_or([0.; 6], |t| t.map), (1., 1.)).map_or(0., |m| match m.what { What::Highlight { q } | What::Underline { q } => q.first().map_or(0., |q| q[1]), What::Note { y, .. } => y, _ => 0. }); l.push((s.page, at, s.text.clone(), s.note.clone())); } }
        l.retain(|m| !(m.2.trim().is_empty() && m.3.trim().is_empty()));
        l.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        if l.is_empty() { self.message = tr("言葉のある書き込みが、まだありません。").into(); self.wake(); return; }
        let name = self.doc.as_ref().map_or(String::new(), |d| d.path.file_stem().unwrap_or_default().to_string_lossy().into_owned());
        let mut t = match &paper { Some(p) => { let who = [&p.who[..], &p.year].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "); format!("# {}\n\n{}{}\n\n", p.title, who, p.cite.as_ref().map_or(String::new(), |k| format!(" [@{k}]"))) } None => format!("# {name}\n\n") };
        for (page, _, words, note) in &l {
            let label = self.label(*page);
            t += &format!("- {}\n", if words.trim().is_empty() { format!("{} {}", joined(note), quoted("", paper.as_ref(), &label)) } else { quoted(words, paper.as_ref(), &label) });
            if !words.trim().is_empty() && !note.trim().is_empty() { for n in note.trim().lines() { t += &format!("    - {}\n", n.trim()); } }
        }
        self.put_words(t);
        self.message = say!("読書メモをコピーしました（{} 件）。Octavo や Zotero のノートに貼り付けられます。", "Reading notes copied ({}). Paste them into Octavo or a note in Zotero.", l.len());
        self.wake();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_it_is_started_with() {
        let go = |l: &[&str]| { let (f, p) = started(l.iter().map(|s| s.into()), |p| p.extension().is_some_and(|e| e == "pdf")); (f.map(|f| f.to_string_lossy().into_owned()), p) };
        let f = Some("C:\\a b.pdf".to_string());
        assert_eq!(go(&["C:\\a b.pdf"]), (f.clone(), None));
        assert_eq!(go(&["/A", "page=12", "C:\\a b.pdf"]), (f.clone(), Some(12)));
        assert_eq!(go(&["/A", "zoom=100&page=3", "C:\\a b.pdf"]), (f.clone(), Some(3)));
        assert_eq!(go(&["-p", "7", "C:\\a b.pdf"]), (f.clone(), Some(7)));
        assert_eq!(go(&["/A", "page=0", "C:\\a b.pdf", "x.pdf"]), (f, None));
        assert_eq!((go(&["/A"]), go(&["-p", "x"]), go(&[])), ((None, None), (None, None), (None, None)));
    }
    #[test]
    fn words_and_their_source() {
        let p = Paper { who: "山田".into(), year: "2020".into(), cite: Some("yamada2020".into()), ..Default::default() };
        let q = Paper { cite: None, ..p.clone() };
        assert_eq!(quoted("これは\n引用で\nABC です", Some(&p), "12"), "「これは引用で ABC です」[@yamada2020, p. 12]");
        assert_eq!(quoted("two\nlines", Some(&p), "3-4"), "\u{201c}two lines\u{201d} [@yamada2020, pp. 3-4]");
        assert_eq!(quoted("これ", Some(&q), "xii"), "「これ」（山田, 2020, p. xii）");
        assert_eq!((quoted("a b", None, "1"), quoted("", Some(&p), "9")), ("\u{201c}a b\u{201d} (p. 1)".into(), "[@yamada2020, p. 9]".into()));
    }
    #[test]
    fn what_zotero_says() {
        let v: Value = serde_json::from_str(r#"{"data":{"title":"T","extra":"x: y\nCitation Key: abc2020","date":"2020"},"meta":{"creatorSummary":"Smith","parsedDate":"2020-03-01"}}"#).unwrap();
        assert_eq!(read(&v), Paper { title: "T".into(), who: "Smith".into(), year: "2020".into(), cite: Some("abc2020".into()), ..Default::default() });
        let a: Value = serde_json::from_str(r##"{"annotationType":"highlight","annotationText":"w","annotationColor":"#ff6666","annotationPosition":"{\"pageIndex\":2,\"rects\":[[10,700,60,712]]}"}"##).unwrap();
        let s = seen(&a).unwrap();
        // a page of 600 by 800, not turned
        let m = s.mark(&[1. / 600., 0., 0., -1. / 800., 0., 1.], (600., 800.)).unwrap();
        let What::Highlight { q } = m.what else { panic!() };
        assert!(s.page == 2 && q[0].iter().zip([10., 88., 50., 12., 0.]).all(|(a, b): (&f32, f32)| (a - b).abs() < 0.01), "{q:?}");
        assert!(seen(&serde_json::json!({ "annotationPosition": "no" })).is_none());
        assert_eq!(related(&serde_json::json!({ "dc:relation": ["http://zotero.org/users/1/items/ABCD2345"] })), Some("ABCD2345".into()));
        assert_eq!(whole(b"4\r\nabcd\r\n2;x\r\nef\r\n0\r\n\r\n"), b"abcdef");
    }
    #[test]
    fn what_zotero_keeps() {
        let d = std::env::temp_dir().join(format!("datspin-zotero-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let at = |s: &str| held(&d.join(s));
        assert_eq!(at("storage/ABCD2345/a.pdf"), None);                          // no database: another program's folder
        std::fs::write(d.join("zotero.sqlite"), "").unwrap();
        assert_eq!(at("storage/ABCD2345/山田 - 2020.pdf"), Some(Held { key: "ABCD2345".into(), first: true }));
        for n in ["山田（書き込み）.pdf", "Smith (marked).pdf", "Smith (marked) 2.pdf"] { assert!(!at(&format!("storage/ABCD2345/{n}")).unwrap().first, "{n}"); }
        assert_eq!((at("storage/abcd2345/a.pdf"), at("storage/ABCD234/a.pdf"), at("other/ABCD2345/a.pdf"), at("a.pdf")), (None, None, None, None));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
