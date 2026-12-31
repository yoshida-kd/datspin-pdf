//! Letters for scanned pages: they can be searched, chosen, quoted and marked then. The reading is done by a program of its own
//! (ocr/, installed by those who want it); here the pages without words are handed to it as pictures, and what it reads goes
//! into the PDF as letters that are not seen, over the page as it is. One page after the other, behind everything else.
use super::*;
use crate::marks::{self, err, Change, Sight};
use lopdf::{Dictionary, Document, IncrementalDocument, Object, ObjectId};
use std::fmt::Write as _;
use std::io::{BufRead, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;

type Res<T> = Result<T, String>;
/// A line: its box in shares of the page as shown, whether it runs down, its letters.
#[derive(Clone, Debug, PartialEq)]
pub struct Row { pub at: [f32; 4], pub down: bool, pub text: String }
pub type Found = Vec<(usize, Vec<Row>)>;
enum Tell { Page(usize), Done(Res<Found>) }
/// A reading under way. to: where it goes (None: into this file).
pub struct Reading { path: PathBuf, to: Option<PathBuf>, tell: Receiver<Tell>, stop: Arc<AtomicBool>, all: usize, found: Option<Found> }
impl Drop for Reading { fn drop(&mut self) { self.stop.store(true, Relaxed); } }

/// Where the reading program is, when it was installed.
pub fn home() -> Option<PathBuf> {
    static AT: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    AT.get_or_init(|| {
        let n = if cfg!(windows) { "datspin-ocr.exe" } else { "datspin-ocr" };
        let mut l: Vec<PathBuf> = std::env::var_os("DATSPIN_OCR").map(PathBuf::from).into_iter().collect();
        if cfg!(windows) { l.extend(std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Datspin PDF OCR"))); } else if !cfg!(target_os = "android") {
            // as scan/src/cmd/text.rs has it
            let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
            l.extend(env("XDG_DATA_HOME").or_else(|| Some(env("HOME")?.join(".local/share"))).map(|d| d.join("datspin-pdf-ocr")));
            l.push("/usr/lib/datspin-pdf-ocr".into()); }
        l.into_iter().map(|d| d.join(n)).find(|p| p.is_file())
    }).clone()
}
/// Reads a file's pages that have no words. paint: a page as a picture; None: it has words already; Err: not now.
fn read(exe: &Path, cache: &Path, n: usize, stop: &AtomicBool, paint: impl Fn(usize) -> Result<Option<Pic>, ()>, told: impl Fn(usize)) -> Res<Found> {
    let mut c = std::process::Command::new(exe);
    c.arg(cache).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000 | 0x4000);      // no console; below the window's own work
    let mut child = None;
    let mut out = vec![];
    let mut one = || -> Res<()> {
        for p in 0..n {
            told(p);
            let pic = loop {
                if stop.load(Relaxed) { return Err("stop".into()); }
                // another tab is looked at: until this one is there again
                match paint(p) { Ok(q) => break q, Err(()) => std::thread::sleep(Duration::from_millis(300)) }
            };
            let Some(q) = pic else { continue };
            // not before it is needed: it takes seconds to be ready
            if child.is_none() {
                let mut p = c.spawn().map_err(err)?;
                let (to, from) = (p.stdin.take().ok_or("pipe")?, std::io::BufReader::new(p.stdout.take().ok_or("pipe")?));
                child = Some((p, to, from));
                let mut l = String::new();
                child.as_mut().unwrap().2.read_line(&mut l).map_err(err)?;
            }
            let (_, to, from) = child.as_mut().unwrap();
            let mut b = Vec::with_capacity(8 + q.px.len() * 3);
            b.extend((q.w as u32).to_le_bytes());
            b.extend((q.h as u32).to_le_bytes());
            for v in &q.px { b.extend([(v >> 16) as u8, (v >> 8) as u8, *v as u8]); }
            to.write_all(&b).and_then(|()| to.flush()).map_err(err)?;
            let mut l = String::new();
            from.read_line(&mut l).map_err(err)?;
            let l: Vec<(f32, f32, f32, f32, bool, String)> = serde_json::from_str(&l).map_err(|_| "no answer".to_string())?;
            let (w, h) = (q.w as f32, q.h as f32);
            let l: Vec<Row> = l.into_iter().map(|(a, b, c, d, down, text)| Row { at: [a / w, b / h, c / w, d / h], down, text }).collect();
            if !l.is_empty() { out.push((p, l)); }
        }
        Ok(())
    };
    let r = one();
    if let Some((mut p, to, _)) = child {
        drop(to);
        if r.is_err() { let _ = p.kill(); }
        // why it ended, in its own words
        let mut why = String::new();
        if let (Err(e), Some(s)) = (&r, p.stderr.take()) { if e != "stop" { let _ = s.take(2000).read_to_string(&mut why); } }
        let _ = p.wait();
        if let (Err(_), Some(l)) = (&r, why.lines().find(|l| !l.trim().is_empty())) { return Err(l.trim().into()); }
    }
    r.map(|()| out)
}
/// The letters go over the pages, not to be seen; nothing else of the file is changed.
pub fn layer(bytes: Vec<u8>, sizes: &[(f32, f32)], found: &Found) -> Res<Vec<u8>> {
    let doc = Document::load_mem(&bytes).map_err(err)?;
    if doc.trailer.has(b"Encrypt") || doc.encryption_state.is_some() { return Err("protected".into()); }
    if !marks::sound(&bytes, &doc) { return Err("damaged".into()); }
    let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
    let mut d = IncrementalDocument::create_from(bytes, doc);
    let mut script = crate::blackout::Script::default();
    let mut done = vec![];
    for (i, rows) in found {
        let (Some(id), Some(&(w, h))) = (pages.get(*i).copied(), sizes.get(*i)) else { return Err("changed".into()) };
        let see = Sight::of(&d, id, &Change { page: *i, w, h, remove: vec![], say: vec![], add: vec![], pics: Default::default() })?;
        let mut s = format!("{} cm\nBT\n3 Tr\n", see.m.map(|v| format!("{v:.5}")).join(" "));
        for r in rows {
            let b = [r.at[0] * w, h - r.at[3] * h, r.at[2] * w, h - r.at[1] * h];
            let l: Vec<char> = r.text.chars().filter(|c| !c.is_control()).collect();
            // letters of half a square take half as much of the line
            let part = |c: char| if !r.down && (c.is_ascii() || matches!(c, '\u{ff61}'..='\u{ff9f}')) { 0.5 } else { 1. };
            let all: f32 = l.iter().map(|c| part(*c)).sum();
            if all == 0. || b[2] <= b[0] || b[3] <= b[1] { continue; }
            let z = ((if r.down { b[2] - b[0] } else { b[3] - b[1] }) * 100.).round().max(1.) / 100.;
            let _ = writeln!(s, "/{} {z} Tf", if r.down { "DatspinV" } else { "DatspinF" });
            let mut at = 0.;
            for c in l {
                let long = part(c) / all * if r.down { b[3] - b[1] } else { b[2] - b[0] };
                if let Some(n) = script.of(c) {
                    if r.down { let _ = writeln!(s, "100 Tz 1 0 0 1 {:.2} {:.2} Tm <{n:04X}> Tj", (b[0] + b[2]) / 2., b[3] - at - long / 2. + 0.38 * z); }
                    else { let _ = writeln!(s, "{:.1} Tz 1 0 0 1 {:.2} {:.2} Tm <{n:04X}> Tj", 100. * long / z, b[0] + at, b[1]); }
                }
                at += long;
            }
        }
        s.push_str("ET\n");
        marks::over(&mut d, id, s)?;
        done.push(id);
    }
    let fonts = script.fonts(&mut d.new_document);
    for id in done { fonts_in(&mut d, id, fonts)?; }
    let mut out = vec![];
    d.save_to(&mut out).map_err(err)?;
    Ok(out)
}
/// The page gets our two fonts beside its own; what it shares with other pages is not touched.
fn fonts_in(d: &mut IncrementalDocument, page: ObjectId, fonts: [ObjectId; 2]) -> Res<()> {
    let mut all = marks::inherited(d, page, b"Resources").and_then(|o| o.as_dict().ok().cloned()).unwrap_or_default();
    let mut l: Dictionary = all.get(b"Font").ok().and_then(|o| marks::real(d, o)).and_then(|o| o.as_dict().ok()).cloned().unwrap_or_default();
    l.set("DatspinF", fonts[0]);
    l.set("DatspinV", fonts[1]);
    all.set("Font", l);
    marks::anew(d, page)?.set("Resources", Object::Dictionary(all));
    Ok(())
}
impl App {
    pub fn reads_scan(&self) -> bool { self.reading.is_some() }
    /// Begins, after it was asked where the letters go; or stops.
    pub fn act_ocr(&mut self) {
        if self.reading.take().is_some() { self.message = tr("文字の認識をやめました。").into(); self.wake(); return; }
        if self.m.locked { self.message = tr("この PDF は保護されています。「パスワードを外す」で保存し直すと文字を認識できます。").into(); return; }
        self.auto_settle();
        if self.dirty() { self.message = tr("先に保存してから、文字を認識してください。").into(); return; }
        if self.doc.is_some() && home().is_some() { self.ask = Some((Ask::Ocr, Field::default())); self.wake(); }
    }
    pub fn ocr_begin(&mut self, here: bool) {
        let (Some(exe), Some((path, n))) = (home(), self.doc.as_ref().map(|d| (d.path.clone(), d.sizes.len()))) else { return };
        let to = if here { None } else { let Some(p) = self.where_to(&path, tr("-文字つき")) else { return }; if p == path { None } else { Some(p) } };
        let (tell, from) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.reading = Some(Reading { path: path.clone(), to, tell: from, stop: stop.clone(), all: n, found: None });
        self.message = tr("文字を認識しています…").into();
        let (paint, proxy) = (self.engine.scanner(path), self.proxy.clone());
        // Windows: beside the program, it goes with it
        let cache = if cfg!(windows) { exe.parent().map(|p| p.join("cache")) } else { None }.or_else(|| Some(kept_file()?.parent()?.join("ocr"))).unwrap_or_else(std::env::temp_dir);
        std::thread::spawn(move || {
            let wake = || if let Some(p) = proxy.get() { let _ = p.send_event(()); };
            let r = read(&exe, &cache, n, &stop, paint, |p| { let _ = tell.send(Tell::Page(p)); wake(); });
            let _ = tell.send(Tell::Done(r));
            wake();
        });
        self.wake();
    }
    /// At each turn of the loop: how far it is; and once it is done, the letters go into the file when nothing else waits to be saved.
    pub fn ocr_come(&mut self) {
        let Some(r) = &mut self.reading else { return };
        let mut end = None;
        while let Ok(t) = r.tell.try_recv() {
            match t {
                Tell::Page(p) => { self.message = say!("文字を認識しています… {} / {} ページ", "Reading letters… page {} of {}", p + 1, r.all); }
                Tell::Done(d) => end = Some(d),
            }
            if let Some(w) = &self.window { w.request_redraw(); }
        }
        match end {
            Some(Err(e)) => { self.reading = None; self.message = say!("文字を認識できませんでした: {e}", "Could not read the letters: {e}"); }
            Some(Ok(l)) if l.is_empty() => { self.reading = None; self.message = tr("文字を足すページはありませんでした。どのページにも、もう文字があるか、何も読めませんでした。").into(); }
            Some(Ok(l)) => r.found = Some(l),
            None => {}
        }
        if self.reading.as_ref().is_some_and(|r| r.found.is_some()) { self.ocr_end(); }
    }
    fn ocr_end(&mut self) {
        let r = self.reading.as_ref().unwrap();
        let mine = self.doc.as_ref().is_some_and(|d| d.path == r.path && !d.sheets.is_empty());
        // into this file: not over what is not saved, nor while something is being done with it
        if !mine || r.to.is_none() && (self.dirty() || self.m.typing() || self.m.pad.open || self.inking().is_some() || self.e.is_some() || self.p.is_some() || self.ask.is_some() || self.busy.is_some() || self.blacking.is_some()) {
            if mine && self.dirty() { let t = tr("文字を認識しました。書き込みを保存すると、続けて文字も入ります。"); if self.message != t { self.message = t.into(); self.wake(); } }
            return;
        }
        let mut r = self.reading.take().unwrap();
        let found = r.found.take().unwrap();
        let (sizes, seen) = self.doc.as_ref().map(|d| (d.sizes.clone(), d.stamp)).unwrap();
        self.wake();
        if stamp(&r.path) != seen { self.message = tr("このファイルは、ほかのアプリで変わりました。もう一度やり直してください。").into(); return; }
        let new = std::fs::read(&r.path).map_err(err).and_then(|b| layer(b, &sizes, &found)).or_else(|e| if e == "damaged" { layer(self.engine.copy().ok_or(e)?, &sizes, &found) } else { Err(e) });
        let letters: usize = found.iter().flat_map(|p| &p.1).map(|r| r.text.chars().count()).sum();
        let to = r.to.clone().unwrap_or_else(|| r.path.clone());
        let done = new.and_then(|b| { if to == r.path { self.engine.close(); } marking::replace(&to, &b).map_err(err) });
        match done {
            Err(e) => {
                self.message = say!("保存できませんでした: {e}", "Could not save: {e}");
                if to == r.path { self.engine.open(self.gen, to, self.word.clone(), None, self.lay.spin); }
            }
            Ok(()) => {
                if to == r.path { let p = self.here(); self.m.anew(true); self.again(to, p); } else { self.open(to); }
                self.message = say!("{} ページに文字を入れました（{letters} 字）。検索や選択ができます。", "Letters are in {} pages now ({letters}). They can be searched and chosen.", found.len());
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::{Api, Doc};
    use lopdf::{dictionary, Stream};
    #[test]
    fn letters_are_there_and_not_seen() {
        let _alone = crate::pdf::alone();
        let api = Api::here();
        for turn in [0i64, 90, 180, 270] {
            let mut d = Document::with_version("1.7");
            let up = d.new_object_id();
            let c = d.add_object(Stream::new(Dictionary::new(), b"0.9 g 0 0 400 300 re f".to_vec()));
            let kids: Vec<Object> = (0..2).map(|_| d.add_object(dictionary! { "Type" => "Page", "Parent" => up, "Rotate" => turn, "Contents" => c }).into()).collect();
            // the resources are shared by all pages, above them
            d.set_object(up, dictionary! { "Type" => "Pages", "Count" => 2, "Kids" => kids, "MediaBox" => vec![0.into(), 0.into(), 400.into(), 300.into()], "Resources" => dictionary! { "Font" => dictionary! { "F1" => dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" } } } });
            let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => up });
            d.trailer.set("Root", root);
            let mut b = vec![]; d.save_to(&mut b).unwrap();
            let was = Doc::of_bytes(&api, b.clone()).unwrap_or_else(|_| panic!());
            let sizes = [was.size(0), was.size(1)];
            let rows = vec![Row { at: [0.1, 0.1, 0.6, 0.16], down: false, text: "文字の認識 OCR 𠮷野".into() }, Row { at: [0.8, 0.2, 0.86, 0.7], down: true, text: "縦書きの行。".into() }];
            let new = layer(b.clone(), &sizes, &vec![(0, rows)]).unwrap();
            assert!(new.starts_with(&b), "only added to");
            let doc = Doc::of_bytes(&api, new).unwrap_or_else(|_| panic!());
            let t = doc.text(0);
            let s: String = t.chars.iter().filter(|c| !c.is_whitespace() && **c != '\0').collect();
            assert!(s.contains("文字の認識OCR𠮷野") && s.contains("縦書きの行。"), "{turn}: {s:?}");
            // where they were read
            let k = t.chars.iter().position(|c| *c == '認').unwrap();
            let b = t.boxes[k];
            assert!(b[0] > 0.1 && b[2] < 0.6 && b[1] > 0.06 && b[3] < 0.2, "{turn}: {b:?}");
            let b = t.boxes[t.chars.iter().position(|c| *c == '行').unwrap()];
            // PDFium makes the box of a letter in a line that runs down too wide on turned pages: its head and right side are right
            assert!((b[2] - 0.86).abs() < 0.01 && (b[1] - 0.534).abs() < 0.03, "{turn}: {b:?}");
            assert!(doc.text(1).chars.is_empty());
            for p in 0..2 { let z = sizes[p]; assert!(doc.draw(p, z.0 as usize, z.1 as usize, &[]).unwrap().px == was.draw(p, z.0 as usize, z.1 as usize, &[]).unwrap().px, "{turn}: seen"); }
        }
    }
}
