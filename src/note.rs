//! Notes: paper to write on. A note is a PDF as any other, that every program opens; it says of itself that it was made here
//! (/Creator), so that it is saved by itself and gets more paper when it is asked for.
use super::*;
use crate::marks::{self, err};
use lopdf::{dictionary, Dictionary, Document, IncrementalDocument, Object, ObjectId, Stream};
use std::fmt::Write;

pub const CREATOR: &str = "Datspin PDF Note";
/// The same, in notes made before the program had this name; and their folder.
pub const CREATOR_OLD: &str = "Saiten PDF Note";
const FOLDERS_OLD: [&str; 2] = ["Saiten \u{30ce}\u{30fc}\u{30c8}", "Saiten notes"];
/// A4, in points.
pub const SIZE: (f32, f32) = (595.28, 841.89);
type Res<T> = Result<T, String>;

/// What is printed on the paper: 0 lines 8 mm apart, 1 squares of 5 mm, 2 nothing.
fn ruling(paper: u8) -> Vec<u8> {
    let mut s = String::from("q 0.80 0.88 0.96 RG 0.5 w\n");
    for [a, b, c, d] in rules(paper) { let _ = writeln!(s, "{a:.2} {b:.2} m {c:.2} {d:.2} l"); }
    s.push_str("S Q\n");
    s.into_bytes()
}
/// From where to where, in points from below.
pub fn rules(paper: u8) -> Vec<[f32; 4]> {
    let mut l = vec![];
    let mm = 72. / 25.4;
    let (w, h) = SIZE;
    match paper {
        0 => { let mut y = h - 24. * mm; while y > 14. * mm { l.push([14. * mm, y, w - 14. * mm, y]); y -= 8. * mm; } }
        1 => {
            let (nx, ny) = (((w - 16. * mm) / (5. * mm)) as i32, ((h - 16. * mm) / (5. * mm)) as i32);
            let (x0, y0) = ((w - nx as f32 * 5. * mm) / 2., (h - ny as f32 * 5. * mm) / 2.);
            for i in 0..=nx { let x = x0 + i as f32 * 5. * mm; l.push([x, y0, x, h - y0]); }
            for i in 0..=ny { let y = y0 + i as f32 * 5. * mm; l.push([x0, y, w - x0, y]); }
        }
        _ => {}
    }
    l
}
fn sheet(up: ObjectId, on: ObjectId) -> Dictionary { dictionary! { "Type" => "Page", "Parent" => up, "MediaBox" => marks::nums(&[0., 0., SIZE.0, SIZE.1]), "Resources" => Dictionary::new(), "Contents" => on } }
fn paper_stream(paper: u8) -> Stream { let mut s = Stream::new(Dictionary::new(), ruling(paper)); let _ = s.compress(); s }
/// One sheet.
pub fn new(paper: u8) -> Vec<u8> {
    let mut d = Document::with_version("1.7");
    let up = d.new_object_id();
    let on = d.add_object(paper_stream(paper));
    let page = d.add_object(sheet(up, on));
    d.set_object(up, dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![page.into()] });
    let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => up });
    let info = d.add_object(dictionary! { "Creator" => Object::string_literal(CREATOR), "Producer" => Object::string_literal("Datspin PDF") });
    d.trailer.set("Root", root);
    d.trailer.set("Info", info);
    let mut b = vec![];
    let _ = d.save_to(&mut b);
    b
}
/// One more at the end; the rest of the file stays as it is.
pub fn longer(bytes: Vec<u8>, paper: u8) -> Res<Vec<u8>> {
    let doc = Document::load_mem(&bytes).map_err(err)?;
    let last = doc.get_pages().into_values().last().ok_or("empty")?;
    let mut up = doc.get_dictionary(last).and_then(|p| p.get(b"Parent")).and_then(Object::as_reference).map_err(err)?;
    let mut d = IncrementalDocument::create_from(bytes, doc);
    let on = d.new_document.add_object(paper_stream(paper));
    let page = d.new_document.add_object(sheet(up, on));
    let node = marks::anew(&mut d, up)?;
    let mut kids = node.get(b"Kids").and_then(Object::as_array).map_err(err)?.clone();
    kids.push(page.into());
    node.set("Kids", kids);
    // every node above it has one more
    for _ in 0..64 {
        let node = marks::anew(&mut d, up)?;
        let n = node.get(b"Count").and_then(Object::as_i64).map_err(err)?;
        node.set("Count", n + 1);
        match node.get(b"Parent").and_then(Object::as_reference) { Ok(p) => up = p, Err(_) => break }
    }
    let mut out = vec![];
    d.save_to(&mut out).map_err(err)?;
    Ok(out)
}
/// Where notes are kept: a folder of their own on the shelf, or among the person's documents.
pub fn folder_name(shelf: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(d) = shelf { return Some(d.join(tr("ノート"))); }
    #[cfg(windows)]
    let docs = {
        use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath}};
        // SAFETY: the system gives a text that ends in 0, which is read and given back
        unsafe {
            let mut p: *mut u16 = std::ptr::null_mut();
            let ok = SHGetKnownFolderPath(&FOLDERID_Documents, 0, std::ptr::null_mut(), &mut p) >= 0 && !p.is_null();
            let r = ok.then(|| { let n = (0..32_768).take_while(|i| *p.add(*i) != 0).count(); PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(p, n))) });
            CoTaskMemFree(p.cast());
            r?
        }
    };
    #[cfg(target_os = "android")]
    let docs = std::env::temp_dir();
    #[cfg(not(any(windows, target_os = "android")))]
    let docs = { let h = PathBuf::from(std::env::var_os("HOME")?); let d = h.join("Documents"); if d.is_dir() { d } else { h } };
    Some(std::env::var_os("DATSPIN_NOTES").map_or_else(|| {
        let new = docs.join(tr("Datspin ノート"));
        FOLDERS_OLD.iter().map(|n| docs.join(n)).find(|d| !new.is_dir() && d.is_dir()).unwrap_or(new)
    }, PathBuf::from))
}
/// The same, and it is there.
pub fn folder(shelf: Option<PathBuf>) -> Option<PathBuf> { let d = folder_name(shelf)?; std::fs::create_dir_all(&d).ok()?; Some(d) }
impl App {
    /// A new note, ready to be written on.
    pub fn new_note(&mut self) { self.note_of(Ok(new(self.kept.paper))); }
    /// The same of a sheet that has something on it already. true: it is a file.
    pub fn note_of(&mut self, sheet: Res<Vec<u8>>) -> bool {
        let made = folder(self.shelf_root().filter(|d| d.is_dir())).ok_or("folder".to_string()).and_then(|d| {
            let sheet = sheet?;
            // never over one that is there
            for n in 1..10_000 {
                let p = d.join(if n == 1 { format!("{}.pdf", tr("ノート")) } else { format!("{} {n}.pdf", tr("ノート")) });
                match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
                    Ok(mut f) => return std::io::Write::write_all(&mut f, &sheet).map(|()| p).map_err(|e| e.to_string()),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(e.to_string()),
                }
            }
            Err("names".into())
        });
        match made { Ok(p) => { self.open(p); true } Err(e) => { self.message = say!("ノートを作れませんでした: {e}", "Could not make a note: {e}"); self.wake(); false } }
    }
    pub fn is_note(&self) -> bool { self.doc.as_ref().is_some_and(|d| d.note) }
    /// One more sheet at the end, and there.
    pub fn more_paper(&mut self) {
        if !self.is_note() || self.m.locked { return; }
        self.commit();
        self.auto_end();
        if self.pending() && !self.save(false) { return; }
        let Some(path) = self.doc.as_ref().map(|d| d.path.clone()) else { return };
        let r = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| longer(b, self.kept.paper)).and_then(|b| { self.engine.close(); marking::put(&path, &b).map_err(|e| e.to_string()) });
        let mut place = self.here();
        match r {
            // its head at the top of the view (a place is where the view's middle is)
            Ok(()) => { let tall = self.doc.as_ref().and_then(|d| d.sheets.last()).map_or(1., |r| r.2); (place.page, place.part) = (self.doc.as_ref().map_or(0, |d| d.sizes.len()), (self.view().3 / 2. - 10. * self.s) / tall.max(1.)); }
            Err(e) => self.message = say!("ページを足せませんでした: {e}", "Could not add a page: {e}"),
        }
        let (tool, by) = (self.m.tool, self.m.by_pen);
        self.m.anew(true);
        self.again(path, place);
        (self.m.on, self.m.tool, self.m.by_pen) = (true, tool, by);
    }
    /// The button after the last sheet.
    pub fn draw_more_paper(&mut self, c: &mut Canvas, k: &Colours) {
        if !self.is_note() || self.m.locked { return; }
        let Some(n) = self.doc.as_ref().map(|d| d.sheets.len()).filter(|n| *n > 0) else { return };
        let (s, r) = (self.s, self.sheet(n - 1));
        let px = |v: f64| (v * s).round() as i32;
        let (_, top, _, h) = self.view();
        let (t, z) = (tr("ページを足す"), 14. * s as f32);
        let w = self.words.wide(t, z) as i32 + px(52.);
        let b = Rect::new(r.x + (r.w - w) / 2, r.y + r.h + px(10.), w, px(38.));
        if f64::from(b.y) > top + h { return; }
        c.button(b, if b.has(self.mouse.0, self.mouse.1) { k.over } else { k.panel }, k.line, px(19.));
        icons::draw(c, s as f32, Do::More, ((b.x + px(22.)) as f32, (b.y + b.h / 2) as f32), k.ink);
        self.words.put(c, t, (b.x + px(36.)) as f32, b.y + b.h / 2, z, k.ink);
        self.buttons.push((b, Do::Sheet));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::{Api, Doc};
    #[test]
    fn a_note_gets_longer_and_stays_a_note() {
        let _alone = crate::pdf::alone();
        let api = Api::here();
        for paper in 0..3 {
            let a = new(paper);
            let b = longer(longer(a.clone(), paper).unwrap(), 2).unwrap();
            assert!(b.starts_with(&a), "only added to");
            let (one, d) = (Doc::of_bytes(&api, a).unwrap_or_else(|_| panic!()), Doc::of_bytes(&api, b).unwrap_or_else(|_| panic!()));
            assert!(one.note() && d.note() && (0..3).all(|i| (d.size(i).0 - SIZE.0).abs() < 0.1));
            let inked = |i: usize| d.draw(i, 595, 842, &[]).unwrap().px.iter().filter(|p| **p & 0xff_ffff != 0xff_ffff).count();
            assert_eq!((inked(0) > 5000, inked(0) == inked(1), inked(2)), (paper < 2, true, 0), "{paper}");
        }
    }
}
