//! Marks (highlights, pen strokes, text, notes) written into a PDF as its standard annotations.
//!
//! New ones go in as an incremental update: the file as it was, then the new objects. Nothing of the old part changes,
//! and a big scan is not written anew. When marks are taken out or changed the file is written anew, without them. Each mark brings its own appearance, so that it looks the same in every program;
//! text is drawn as the glyphs' outlines (no font has to be embedded), its characters are in /Contents.
//!
//! The pages speak in points of the page as shown (rotation applied), from its top left. /DatspinPDF (/SaitenPDF before 2026-12-31: still read) keeps the mark as
//! the page made it, so that it can be changed again after the file was closed.
use lopdf::xref::XrefEntry;
use lopdf::{dictionary, Dictionary, Document, IncrementalDocument, Object, ObjectId, Stream, StringFormat};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;

type Res<T> = Result<T, String>;

#[derive(Deserialize)]
pub struct Change {
    pub page: usize,
    /// the page's size as the marks were made on it
    pub w: f32,
    pub h: f32,
    /// places in the page's /Annots, as in the file
    #[serde(default)]
    pub remove: Vec<usize>,
    /// a new note for an annotation of another program
    #[serde(default)]
    pub say: Vec<(usize, String)>,
    #[serde(default)]
    pub add: Vec<Mark>,
    /// the pictures of the seals among them
    #[serde(skip)]
    pub pics: Pics,
}
pub type Pics = HashMap<String, std::sync::Arc<crate::seals::Seal>>;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Mark {
    #[serde(flatten)]
    pub what: What,
    /// #rrggbb
    pub c: String,
    /// the note, or the text itself
    #[serde(default)]
    pub s: String,
    /// when it was made or changed: D:YYYYMMDDhhmmssZ
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub m: String,
    /// the page's own record of the mark
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub own: String,
    /// a comment written by hand: its lines, on a paper PAPER wide that is as long as it has to be
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hand: Vec<Line>,
}
pub const PAPER: f32 = 360.;
/// One line of the pen: x, y, x, y ...; how wide it is at each point (v), or everywhere (w).
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Line { pub p: Vec<f32>, pub w: f32, #[serde(default, skip_serializing_if = "Vec::is_empty")] pub v: Vec<f32>, pub c: String }
/// What other programs show of a comment that is written by hand only.
pub const BY_HAND: [&str; 2] = ["\u{ff08}\u{624b}\u{66f8}\u{304d}\u{306e}\u{30b3}\u{30e1}\u{30f3}\u{30c8}\u{ff09}", "(comment written by hand)"];
impl Mark {
    /// Its words for other programs.
    fn told(&self) -> &str { if self.s.trim().is_empty() && !self.hand.is_empty() { BY_HAND[usize::from(crate::lang::english())] } else { &self.s } }
    pub fn comment(&self) -> bool { !(self.s.trim().is_empty() && self.hand.is_empty()) }
}
/// From where to where, down the paper, there is handwriting.
pub fn span(l: &[Line]) -> (f32, f32) { l.iter().flat_map(|l| l.p.chunks_exact(2).map(|q| q[1])).fold((f32::MAX, 0.), |r, y| (r.0.min(y), r.1.max(y))) }
/// JSON with nothing but ASCII in it: a PDF string of it is half as long, or a quarter.
pub fn ascii(s: &str) -> String { let mut out = String::with_capacity(s.len()); for c in s.chars() { if c.is_ascii() { out.push(c); } else { for u in c.encode_utf16(&mut [0; 2]) { let _ = write!(out, "\\u{u:04x}"); } } } out }

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum What {
    /// boxes over the words: x, y, width, height, and 1 when the line runs down
    Highlight { q: Vec<[f32; 5]> },
    Underline { q: Vec<[f32; 5]> },
    Strike { q: Vec<[f32; 5]> },
    /// x, y, x, y ...; soft: a highlighter drawn by hand; v: the width at each point, when it is not the same everywhere
    Ink { p: Vec<f32>, w: f32, #[serde(default)] soft: bool, #[serde(default, skip_serializing_if = "Vec::is_empty")] v: Vec<f32> },
    /// wide: how wide its lines may get (0: to the page's edge); bg: the colour behind it, #rrggbb (none: nothing)
    Text { x: f32, y: f32, w: f32, h: f32, size: f32, lines: Vec<String>, #[serde(default, skip_serializing_if = "zero")] wide: f32, #[serde(default, skip_serializing_if = "String::is_empty")] bg: String },
    Note { x: f32, y: f32 },
    /// a seal or signature: its picture is kept under this key (seals.rs)
    Seal { x: f32, y: f32, w: f32, h: f32, key: String },
    /// to be blacked out: never written as a mark (blackout.rs)
    Black { q: Vec<[f32; 5]> },
}

fn zero(v: &f32) -> bool { *v == 0. }
/// How far the colour behind a text goes beyond it.
pub const PAD: f32 = 3.;
/// The lines of a text, in units of its size
pub const LINE: f32 = 1.4;
pub const BASE: f32 = 1.136;
pub const NOTE: f32 = 20.;

pub fn write(bytes: Vec<u8>, changes: &[Change], font: &[u8]) -> Res<Vec<u8>> {
    let old = Document::load_mem(&bytes).map_err(|e| format!("read: {e}"))?;
    if old.trailer.has(b"Encrypt") || old.encryption_state.is_some() { return Err("protected".into()); }
    if !sound(&bytes, &old) { return Err("damaged".into()); }
    let pages: Vec<ObjectId> = old.get_pages().into_values().collect();
    let face = ttf_parser::Face::parse(font, 0).map_err(|e| format!("font: {e}"))?;
    let mut d = IncrementalDocument::create_from(bytes, old);
    let mut put = HashMap::new();
    for c in changes {
        let page = *pages.get(c.page).ok_or_else(|| format!("page {}", c.page))?;
        change(&mut d, page, c, &face, &mut put)?;
    }
    let mut out = Vec::new();
    if changes.iter().all(|c| c.remove.is_empty() && c.say.is_empty()) {
        d.save_to(&mut out).map_err(|e| format!("write: {e}"))?;
        return Ok(out);
    }
    // something was taken out or reworded: what it was must not stay in the file, so it is written anew, without the
    // earlier versions of anything
    whole(d)
}

/// Is every object where the file's table says? What is put after a file whose table is wrong is lost to the programs
/// that find the objects by searching: such a file is written anew first (by PDFium).
/// Read as far as this program can, and nothing of it lost.
pub fn whole_file(b: &[u8]) -> bool { Document::load_mem(b).is_ok_and(|d| sound(b, &d)) }
pub fn sound(b: &[u8], d: &Document) -> bool {
    let is_object = |id: u32, gen: u32, at: usize| {
        let Some(b) = b.get(at..) else { return false };
        let mut w = words_of(b);
        w.next() == Some(id.to_string().as_bytes()) && w.next() == Some(gen.to_string().as_bytes()) && w.next().is_some_and(|w| w.starts_with(b"obj"))
    };
    // what was read (a wrong table was made anew by then)
    if !d.reference_table.entries.iter().all(|(id, e)| match e { XrefEntry::Normal { offset, generation } => is_object(*id, (*generation).into(), *offset as usize), _ => true }) { return false; }
    // lopdf leaves out what it cannot read, without a word: every object of the table has to be there (those that hold others
    // or the table itself are taken apart)
    if !d.reference_table.entries.iter().all(|(id, e)| match e {
        XrefEntry::Normal { offset, generation } => d.objects.contains_key(&(*id, *generation)) || {
            let at = *offset as usize;
            let head = b.get(at..(at + 600).min(b.len())).unwrap_or(&[]);
            let has = |w: &[u8]| head.windows(w.len()).any(|x| x == w);
            has(b"ObjStm") || has(b"XRef")
        },
        XrefEntry::Compressed { .. } => d.objects.contains_key(&(*id, 0)),
        _ => true,
    }) { return false; }
    // the file's own newest table: a stream, or lines of text
    let tail = b.len().saturating_sub(2048);
    let Some(k) = b[tail..].windows(9).rposition(|w| w == b"startxref") else { return false };
    let Some(at) = words_of(&b[tail + k + 9..]).next().and_then(number) else { return false };
    let Some(table) = b.get(at..) else { return false };
    if !table.trim_ascii_start().starts_with(b"xref") {
        let mut w = words_of(table);
        return w.next().and_then(number).is_some() && w.next().and_then(number).is_some() && w.next().is_some_and(|w| w.starts_with(b"obj"));
    }
    let mut w = words_of(table).skip(1);
    loop {
        let first = w.next();
        if first.is_some_and(|w| w.starts_with(b"trailer")) { return true; }
        let (Some(first), Some(n)) = (first.and_then(number), w.next().and_then(number)) else { return false };
        for id in first..first + n {
            let (Some(at), Some(gen), Some(kind)) = (w.next().and_then(number), w.next().and_then(number), w.next()) else { return false };
            if kind == b"n" && !is_object(id as u32, gen as u32, at) { return false; }
        }
    }
}
fn words_of(b: &[u8]) -> impl Iterator<Item = &[u8]> { b.split(|c| c.is_ascii_whitespace()).filter(|w| !w.is_empty()) }
fn number(w: &[u8]) -> Option<usize> { std::str::from_utf8(w).ok()?.parse().ok() }

/// A page's number: how large, and how far from the edge.
const SIZE: f32 = 10.;
const EDGE: f32 = 26.;
/// Where words so wide begin on a page of this size, up from the bottom. place: 0 to 5, below then above, each left, middle, right.
fn corner(w: f32, h: f32, place: u8, wide: f32) -> (f32, f32) { (match place % 3 { 0 => EDGE * 1.4, 1 => (w - wide) / 2., _ => w - EDGE * 1.4 - wide }, if place < 3 { EDGE } else { h - EDGE - SIZE * 0.7 }) }
/// About where so many figures lie, in shares of the page, down from the top: x0, y0, x1, y1.
pub fn figures((w, h): (f32, f32), place: u8, n: usize) -> [f32; 4] { let wide = n as f32 * SIZE * 0.56; let (x, y) = corner(w, h, place, wide); [(x - 1.) / w, 1. - (y + SIZE * 0.75 + 1.) / h, (x + wide + 1.) / w, 1. - (y - 1.) / h] }
/// A line of small print on each page (None: not on this one). place: 0 to 5, below then above, each left, middle, right.
/// light: the pages (by number) that are dark where the words come.
pub fn print(doc: Document, l: &[Option<String>], place: u8, light: &[usize], font: &[u8]) -> Res<Vec<u8>> {
    let face = ttf_parser::Face::parse(font, 0).map_err(|e| format!("font: {e}"))?;
    let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
    let mut d = IncrementalDocument::create_from(vec![], doc);
    for (i, (page, t)) in pages.into_iter().zip(l).enumerate() {
        let Some(t) = t else { continue };
        let size = SIZE;
        // the page as shown: in its own points when it is asked for so
        let (w, h) = Sight::shown(&d, page)?;
        let see = Sight::of(&d, page, &Change { page: 0, w, h, remove: vec![], say: vec![], add: vec![], pics: Default::default() })?;
        let k = size / f32::from(face.units_per_em());
        let wide: f32 = t.chars().filter_map(|c| face.glyph_index(c)).map(|g| f32::from(face.glyph_hor_advance(g).unwrap_or(0)) * k).sum();
        let (x, y) = corner(w, h, place, wide);
        let mut s = see.m.map(|v| format!("{v:.5}")).join(" ") + &format!(" cm\n{} g\n", if light.contains(&i) { 0.92 } else { 0.15 });
        outline(&mut s, t, x, y, size, &face)?;
        over(&mut d, page, s)?;
    }
    whole(d)
}
/// Draws over a page, after all it has.
pub fn over(d: &mut IncrementalDocument, page: ObjectId, s: String) -> Res<()> {
    // states a page leaves open (a clip among them) are closed: as many as it opened and did not close
    let open = lopdf::content::Content::decode(&d.get_prev_documents().get_page_content(page)).map_or(0, |c| c.operations.iter().fold(0usize, |n, o| match o.operator.as_str() { "q" => n + 1, "Q" => n.saturating_sub(1), _ => n }));
    let mut new = |s: String| { let mut s = Stream::new(Dictionary::new(), s.into_bytes()); let _ = s.compress(); d.new_document.add_object(s) };
    let (begin, end) = (new("q\n".into()), new(format!("\nn\n{}Q\nq\n{s}Q\n", "Q ".repeat(open.min(200)))));
    let was = get(d, page).and_then(|p| p.as_dict().ok()).and_then(|p| p.get(b"Contents").ok()).cloned();
    let mut all: Vec<Object> = vec![begin.into()];
    match was {
        Some(Object::Reference(id)) => match get(d, id) { Some(Object::Array(a)) => all.extend(a.iter().cloned()), _ => all.push(id.into()) },
        Some(Object::Array(a)) => all.extend(a),
        _ => {}
    }
    all.push(end.into());
    anew(d, page)?.set("Contents", all);
    Ok(())
}
/// The marks of ours a file has, by pages, as they were made; and of each page what is printed on it, as a number.
pub fn made(bytes: &[u8]) -> Res<(Vec<u64>, Vec<(usize, Mark)>)> {
    let d = Document::load_mem(bytes).map_err(err)?;
    let pages = d.get_pages();
    let (mut out, mut print) = (vec![], vec![]);
    for (i, id) in pages.values().enumerate() {
        use std::hash::Hasher;
        let mut h = std::hash::DefaultHasher::new();
        for c in d.get_page_contents(*id) { if let Ok(s) = d.get_object(c).and_then(Object::as_stream) { h.write(&s.content); } }
        print.push(h.finish());
        let Ok(l) = d.get_page_annotations(*id) else { continue };
        for a in l {
            let Ok(b) = a.get(b"DatspinPDF").or_else(|_| a.get(b"SaitenPDF")).and_then(Object::as_str) else { continue };
            let t = if b.starts_with(&[0xfe, 0xff]) { String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()) } else { String::from_utf8_lossy(b).into_owned() };
            if let Some(m) = serde_json::from_str::<serde_json::Value>(&t).ok().and_then(|o| serde_json::from_value::<Mark>(o["mark"].clone()).ok()) { out.push((i, Mark { m: String::new(), own: String::new(), ..m })); }
        }
    }
    Ok((print, out))
}
/// The document with its changes, written anew: nothing of what it was before.
pub fn whole(d: IncrementalDocument) -> Res<Vec<u8>> {
    let mut whole = d.get_prev_documents().clone();
    for (id, o) in d.new_document.objects { whole.set_object(id, o); }
    whole.prune_objects();
    whole.max_id = whole.objects.keys().map(|k| k.0).max().unwrap_or(0);      // the table's size is counted from it
    let mut out = Vec::new();
    whole.save_to(&mut out).map_err(|e| format!("write: {e}"))?;
    Ok(out)
}
pub fn err(e: impl std::fmt::Display) -> String { e.to_string() }
/// An object to be changed, among those written anew.
pub fn anew(d: &mut IncrementalDocument, id: ObjectId) -> Res<&mut Dictionary> {
    d.opt_clone_object_to_new_document(id).map_err(err)?;
    d.new_document.get_object_mut(id).and_then(Object::as_dict_mut).map_err(err)
}
/// The object as it stands now: changed already, or as in the file.
fn get(d: &IncrementalDocument, id: ObjectId) -> Option<&Object> {
    d.new_document.get_object(id).or_else(|_| d.get_prev_documents().get_object(id)).ok()
}
pub fn real<'a>(d: &'a IncrementalDocument, mut o: &'a Object) -> Option<&'a Object> {
    for _ in 0..32 { match o { Object::Reference(id) => o = get(d, *id)?, _ => return Some(o) } }
    None
}

fn change(d: &mut IncrementalDocument, page: ObjectId, c: &Change, face: &ttf_parser::Face, put: &mut HashMap<String, ObjectId>) -> Res<()> {
    let see = Sight::of(d, page, c)?;
    let held = get(d, page).and_then(|p| p.as_dict().ok()).and_then(|p| p.get(b"Annots").ok()).cloned();
    let mut list = match &held { Some(o) => real(d, o).and_then(|o| o.as_array().ok()).cloned().unwrap_or_default(), None => vec![] };

    let mut gone: BTreeSet<usize> = c.remove.iter().copied().collect();
    if gone.last().is_some_and(|i| *i >= list.len()) { return Err("changed".into()); }
    // with an annotation go its pop-up window and the answers to it
    let ids: Vec<ObjectId> = gone.iter().filter_map(|i| list[*i].as_reference().ok()).collect();
    for (i, o) in list.iter().enumerate() {
        let Some(a) = real(d, o).and_then(|a| a.as_dict().ok()) else { continue };
        for k in [&b"Parent"[..], b"IRT"] {
            if a.get(k).and_then(Object::as_reference).is_ok_and(|r| ids.contains(&r)) { gone.insert(i); }
        }
    }
    for (i, s) in &c.say {
        let o = list.get_mut(*i).ok_or("changed")?;
        let set = |a: &mut Dictionary| { a.set("Contents", words(s)); a.remove(b"RC"); };
        if let Object::Reference(id) = o { set(anew(d, *id)?); } else if let Object::Dictionary(a) = o { set(a); }
    }
    for i in gone.iter().rev() {
        if let Object::Reference(id) = list.remove(*i) { d.new_document.set_object(id, Object::Null); }
    }
    for m in &c.add {
        if let What::Seal { key, .. } = &m.what { if !put.contains_key(key) { let p = c.pics.get(key).ok_or("picture")?; let id = film(d, p); put.insert(key.clone(), id); } }
        let a = annotation(d, page, m, &see, face, put)?;
        list.push(Object::Reference(d.new_document.add_object(a)));
    }

    if let Some(Object::Reference(id)) = held { d.new_document.set_object(id, Object::Array(list)); return Ok(()); }
    anew(d, page)?.set("Annots", list);
    Ok(())
}

/// What a page has itself, or from the nodes above it.
pub fn inherited(d: &IncrementalDocument, page: ObjectId, key: &[u8]) -> Option<Object> {
    let mut at = get(d, page)?.as_dict().ok()?;
    for _ in 0..64 {
        if let Ok(o) = at.get(key) { return real(d, o).cloned(); }
        at = real(d, at.get(b"Parent").ok()?)?.as_dict().ok()?;
    }
    None
}
/// From points of the page as shown (from the top left, down) to the PDF's.
pub struct Sight { pub m: [f32; 6], h: f32, turn: i64 }
impl Sight {
    pub fn of(d: &IncrementalDocument, page: ObjectId, c: &Change) -> Res<Self> {
        let find = |key: &[u8]| inherited(d, page, key);
        let area = |key: &[u8]| -> Option<[f32; 4]> {
            let Object::Array(a) = find(key)? else { return None };
            let v: Vec<f32> = a.iter().filter_map(|o| real(d, o).and_then(|o| o.as_float().ok())).collect();
            let [a, b, c, e] = v[..] else { return None };
            let r = [a.min(c), b.min(e), a.max(c), b.max(e)];
            (r[2] > r[0] && r[3] > r[1]).then_some(r)
        };
        let media = area(b"MediaBox").unwrap_or([0., 0., 612., 792.]);
        let mut r = media;
        if let Some(k) = area(b"CropBox") {
            let both = [k[0].max(r[0]), k[1].max(r[1]), k[2].min(r[2]), k[3].min(r[3])];
            if both[2] > both[0] && both[3] > both[1] { r = both; }
        }
        let turn = find(b"Rotate").and_then(|o| o.as_float().ok()).map_or(0, |v| (v as i64 / 90).rem_euclid(4) * 90);
        let (w, h) = if turn % 180 == 0 { (r[2] - r[0], r[3] - r[1]) } else { (r[3] - r[1], r[2] - r[0]) };
        if !(c.w > 0. && c.h > 0.) { return Err("page size".into()); }
        let (x, y) = (w / c.w, h / c.h);
        let m = match turn {
            90 => [0., x, -y, 0., r[2], r[1]],
            180 => [-x, 0., 0., -y, r[2], r[3]],
            270 => [0., -x, y, 0., r[0], r[3]],
            _ => [x, 0., 0., y, r[0], r[1]],
        };
        Ok(Sight { m, h: c.h, turn })
    }
    /// The page's size as shown, in points.
    pub fn shown(d: &IncrementalDocument, page: ObjectId) -> Res<(f32, f32)> {
        let s = Sight::of(d, page, &Change { page: 0, w: 1., h: 1., remove: vec![], say: vec![], add: vec![], pics: Default::default() })?;
        Ok((s.m[0].hypot(s.m[1]), s.m[2].hypot(s.m[3])))
    }
    /// The other way: from the PDF's points to those of the page as shown.
    #[allow(dead_code)]
    pub fn back(&self, x: f32, y: f32) -> (f32, f32) {
        let m = &self.m;
        let (x, y, det) = (x - m[4], y - m[5], m[0] * m[3] - m[1] * m[2]);
        ((x * m[3] - y * m[2]) / det, self.h - (y * m[0] - x * m[1]) / det)
    }
    pub fn at(&self, x: f32, y: f32) -> (f32, f32) {
        let (m, v) = (&self.m, self.h - y);
        (m[0] * x + m[2] * v + m[4], m[1] * x + m[3] * v + m[5])
    }
}

pub fn nums(v: &[f32]) -> Object { Object::Array(v.iter().map(|x| Object::Real((f64::from(*x) * 1000.).round() / 1000.)).collect()) }
/// A PDF text string: as it is when ASCII, else UTF-16 with its mark.
pub fn words(s: &str) -> Object {
    if s.is_ascii() { return Object::string_literal(s); }
    let mut b = vec![0xfe, 0xff];
    s.encode_utf16().for_each(|u| b.extend(u.to_be_bytes()));
    Object::String(b, StringFormat::Hexadecimal)
}
fn colour(c: &str) -> Res<[f32; 3]> {
    let n = c.strip_prefix('#').filter(|h| h.len() == 6).and_then(|h| u32::from_str_radix(h, 16).ok()).ok_or("colour")?;
    Ok([(n >> 16) as f32 / 255., (n >> 8 & 255) as f32 / 255., (n & 255) as f32 / 255.])
}

/// The box around points, wider by `by`: x0, y0, x1, y1, down from the top.
pub fn around(p: impl Iterator<Item = (f32, f32)>, by: f32) -> [f32; 4] {
    let r = p.fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |r, (x, y)| [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)]);
    [r[0] - by, r[1] - by, r[2] + by, r[3] + by]
}

/// A picture with clear parts, once in the file however often it is used.
fn film(d: &mut IncrementalDocument, p: &crate::seals::Seal) -> ObjectId {
    let x = |space: &str| dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => p.w as i64, "Height" => p.h as i64, "ColorSpace" => space, "BitsPerComponent" => 8 };
    let mut clear = Stream::new(x("DeviceGray"), p.px.chunks_exact(4).map(|p| p[3]).collect());
    let _ = clear.compress();
    let clear = d.new_document.add_object(clear);
    let mut colour = x("DeviceRGB");
    colour.set("SMask", clear);
    let mut colour = Stream::new(colour, p.px.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect());
    let _ = colour.compress();
    d.new_document.add_object(colour)
}
fn annotation(d: &mut IncrementalDocument, page: ObjectId, m: &Mark, see: &Sight, face: &ttf_parser::Face, put: &HashMap<String, ObjectId>) -> Res<Dictionary> {
    let rgb = colour(&m.c)?;
    let [r, g, b] = rgb;
    let up = |y: f32| see.h - y;
    let mut a = dictionary! {
        "Type" => "Annot", "P" => page, "F" => 4, "C" => nums(&rgb), "Contents" => words(m.told()),
        "M" => Object::string_literal(m.m.as_str()), "CreationDate" => Object::string_literal(m.m.as_str()),
    };
    if !m.own.is_empty() { a.set("DatspinPDF", words(&m.own)); }
    let mut s = String::new();                              // what it draws, y going up
    let mut soft = false;
    let _ = writeln!(s, "{r:.3} {g:.3} {b:.3} rg {r:.3} {g:.3} {b:.3} RG");
    let mut means = Dictionary::new();
    let area = match &m.what {
        What::Highlight { q } | What::Underline { q } | What::Strike { q } => {
            if q.is_empty() { return Err("empty mark".into()); }
            let (line, mid) = (!matches!(m.what, What::Highlight { .. }), matches!(m.what, What::Strike { .. }));
            soft = !line;
            a.set("Subtype", if mid { "StrikeOut" } else if line { "Underline" } else { "Highlight" });
            let mut quads = vec![];
            for &[x, y, w, h, down] in q {
                for (x, y) in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)] { let p = see.at(x, y); quads.extend([p.0, p.1]); }
                let _ = if !line { writeln!(s, "{x:.2} {:.2} {w:.2} {h:.2} re f", up(y + h)) }
                    else if mid && down != 0. { let t = (w * 0.07).max(0.6); writeln!(s, "{:.2} {:.2} {t:.2} {h:.2} re f", x + (w - t) / 2., up(y + h)) }
                    else if mid { let t = (h * 0.07).max(0.6); writeln!(s, "{x:.2} {:.2} {w:.2} {t:.2} re f", up(y + h * 0.52 + t / 2.)) }
                    // under the line, or at the right of one that runs down
                    else if down != 0. { let t = (w * 0.07).max(0.6); writeln!(s, "{:.2} {:.2} {t:.2} {h:.2} re f", x + w - t, up(y + h)) }
                    else { let t = (h * 0.07).max(0.6); writeln!(s, "{x:.2} {:.2} {w:.2} {t:.2} re f", up(y + h)) };
            }
            a.set("QuadPoints", nums(&quads));
            around(q.iter().flat_map(|q| [(q[0], q[1]), (q[0] + q[2], q[1] + q[3])]), 0.)
        }
        What::Ink { p, w, soft: by_hand, v } => {
            if p.len() < 2 || p.len() % 2 != 0 { return Err("empty mark".into()); }
            soft = *by_hand;
            a.set("Subtype", "Ink");
            let p: Vec<(f32, f32)> = p.chunks(2).map(|c| (c[0], c[1])).collect();
            a.set("InkList", vec![nums(&p.iter().flat_map(|&(x, y)| { let q = see.at(x, y); [q.0, q.1] }).collect::<Vec<_>>())]);
            a.set("BS", dictionary! { "W" => Object::Real(f64::from(*w)), "S" => "S" });
            let lines = if v.len() == p.len() { shape(&p, v) } else { vec![] };
            if !lines.is_empty() {
                for l in &lines {
                    for (i, q) in l.iter().enumerate() { let _ = writeln!(s, "{:.2} {:.2} {}", q.0, up(q.1), if i == 0 { "m" } else { "l" }); }
                    s.push_str("h\n");
                }
                s.push_str("f\n");
            } else {
                let _ = writeln!(s, "{w:.2} w 1 J 1 j {:.2} {:.2} m", p[0].0, up(p[0].1));
                stroke(&mut s, &p.iter().map(|&(x, y)| (x, up(y))).collect::<Vec<_>>());
                s.push_str("S\n");
            }
            // the curve may go a little beyond its points
            if lines.is_empty() { around(p.into_iter(), w / 2. + 0.5) } else { around(lines.into_iter().flatten(), 0.5) }
        }
        What::Text { x, y, w, h, size, lines, bg, .. } => {
            a.set("Subtype", "FreeText");
            a.set("DA", Object::string_literal(format!("{r:.3} {g:.3} {b:.3} rg /Helv {size} Tf")));
            a.set("BS", dictionary! { "W" => 0 });
            if see.turn != 0 { a.set("Rotate", see.turn); }
            a.remove(b"C");                                 // of a FreeText: its background
            let by = if bg.is_empty() { 0. } else { PAD };
            if by > 0. { let [r, g, b] = colour(bg)?; let _ = writeln!(s, "q {r:.3} {g:.3} {b:.3} rg {:.2} {:.2} {:.2} {:.2} re f Q", x - by, up(y + h + by), w + 2. * by, h + 2. * by); }
            for (i, l) in lines.iter().enumerate() { outline(&mut s, l, *x, up(y + size * (LINE * i as f32 + BASE)), *size, face)?; }
            [x - by, y - by, x + w + by, y + h + by]
        }
        What::Seal { x, y, w, h, key } => {
            a.set("Subtype", "Stamp");
            a.set("Name", "Seal");
            a.remove(b"C");
            means.set("XObject", dictionary! { "I" => *put.get(key).ok_or("picture")? });
            let _ = writeln!(s, "q {w:.3} 0 0 {h:.3} {x:.3} {:.3} cm /I Do Q", up(y + h));
            [*x, *y, x + w, y + h]
        }
        What::Black { .. } => return Err("black".into()),
        What::Note { x, y } => {
            a.set("Subtype", "Text");
            a.set("Name", "Comment");
            // a sheet with three lines
            let (n, y0) = (NOTE, up(*y));
            let _ = writeln!(s, "0.25 G 0.8 w {:.2} {:.2} {:.2} {:.2} re B", x + 1., y0 - n + 1., n - 2., n - 2.);
            for k in 1..4 { let v = y0 - n * 0.25 * k as f32; let _ = writeln!(s, "{:.2} {v:.2} m {:.2} {v:.2} l S", x + n * 0.22, x + n * if k == 3 { 0.55 } else { 0.78 }); }
            [*x, *y, x + n, y + n]
        }
    };
    let (p, q) = (see.at(area[0], area[1]), see.at(area[2], area[3]));
    a.set("Rect", nums(&[p.0.min(q.0), p.1.min(q.1), p.0.max(q.0), p.1.max(q.1)]));
    if soft {
        s.insert_str(0, "/G gs\n");
        means.set("ExtGState", dictionary! { "G" => dictionary! { "Type" => "ExtGState", "BM" => "Multiply" } });
    }
    let mut look = Stream::new(dictionary! {
        "Type" => "XObject", "Subtype" => "Form", "Matrix" => nums(&see.m), "Resources" => means,
        "BBox" => nums(&[area[0], up(area[3]), area[2], up(area[1])]),
    }, s.into_bytes());
    let _ = look.compress();
    let look = d.new_document.add_object(look);
    a.set("AP", dictionary! { "N" => look });
    Ok(a)
}

/// The outlines of a line whose width changes: closed ones, to be filled together (non-zero). A curve through the points;
/// at a sharp turn one outline ends and the next begins, both round.
pub fn shape(p: &[(f32, f32)], v: &[f32]) -> Vec<Vec<(f32, f32)>> {
    let n = p.len();
    let far = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);
    // close points along a Catmull-Rom curve
    let (mut d, mut w): (Vec<(f32, f32)>, Vec<f32>) = (vec![p[0]], vec![v[0]]);
    for i in 0..n - 1 {
        let (a, b, c, e) = (p[i.saturating_sub(1)], p[i], p[i + 1], p[(i + 2).min(n - 1)]);
        let l = far(b, c);
        if l < 1e-3 { continue; }
        // the ways in and out, no longer than the piece itself
        let way = |x: (f32, f32), y: (f32, f32)| { let k = l / far(x, y).max(l); ((y.0 - x.0) * k / 2., (y.1 - x.1) * k / 2.) };
        let (m, o) = (way(a, c), way(b, e));
        let k = ((l / 1.2).ceil() as usize).clamp(1, 40);
        for j in 1..=k {
            let t = j as f32 / k as f32;
            let (t2, t3) = (t * t, t * t * t);
            let (h0, h1, h2, h3) = (2. * t3 - 3. * t2 + 1., t3 - 2. * t2 + t, 3. * t2 - 2. * t3, t3 - t2);
            d.push((h0 * b.0 + h1 * m.0 + h2 * c.0 + h3 * o.0, h0 * b.1 + h1 * m.1 + h2 * c.1 + h3 * o.1));
            w.push(v[i] + (v[i + 1] - v[i]) * t);
        }
    }
    let round = |out: &mut Vec<(f32, f32)>, c: (f32, f32), r: f32, from: f32| { for i in 0..=8 { let a = from + std::f32::consts::PI * i as f32 / 8.; out.push((c.0 + r * a.cos(), c.1 + r * a.sin())); } };
    if d.len() < 2 { let mut o = vec![]; round(&mut o, d[0], w[0] / 2., 0.); round(&mut o, d[0], w[0] / 2., std::f32::consts::PI); return vec![o]; }
    let dir = |i: usize| { let (a, b) = (d[i], d[i + 1]); (b.1 - a.1).atan2(b.0 - a.0) };
    let mut out = vec![];
    let mut from = 0;
    for i in 1..d.len() {
        let last = i == d.len() - 1;
        let turn = if last { 0. } else { let t = dir(i) - dir(i - 1); t.sin().atan2(t.cos()).abs() };
        if !last && turn < 0.9 { continue; }
        // one side, the round end, the other side back, the round beginning
        let mut o = vec![];
        let side = |k: usize, s: f32| { let a = if k == from { dir(k) } else if k == i { dir(k - 1) } else { let (a, b) = (d[k - 1], d[k + 1]); (b.1 - a.1).atan2(b.0 - a.0) }; (d[k].0 - s * a.sin() * w[k] / 2., d[k].1 + s * a.cos() * w[k] / 2.) };
        for k in from..=i { o.push(side(k, -1.)); }
        round(&mut o, d[i], w[i] / 2., dir(i - 1) - std::f32::consts::FRAC_PI_2);
        for k in (from..=i).rev() { o.push(side(k, 1.)); }
        round(&mut o, d[from], w[from] / 2., dir(from) + std::f32::consts::FRAC_PI_2);
        out.push(o);
        from = i;
    }
    out
}
/// A smooth line: through the middles of its points, bent by the points.
fn stroke(s: &mut String, p: &[(f32, f32)]) {
    let n = p.len();
    if n == 1 { let _ = writeln!(s, "{:.2} {:.2} l", p[0].0 + 0.01, p[0].1); return; }
    let mid = |i: usize| ((p[i].0 + p[i + 1].0) / 2., (p[i].1 + p[i + 1].1) / 2.);
    if n > 2 {
        let mut from = mid(0);
        let _ = writeln!(s, "{:.2} {:.2} l", from.0, from.1);
        for i in 1..n - 1 { let to = mid(i); bend(s, from, p[i], to); from = to; }
    }
    let _ = writeln!(s, "{:.2} {:.2} l", p[n - 1].0, p[n - 1].1);
}
/// A quadratic curve as PDF's cubic one.
fn bend(s: &mut String, a: (f32, f32), c: (f32, f32), b: (f32, f32)) {
    let near = |p: (f32, f32)| (p.0 + (c.0 - p.0) * 2. / 3., p.1 + (c.1 - p.1) * 2. / 3.);
    let (p, q) = (near(a), near(b));
    let _ = writeln!(s, "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c", p.0, p.1, q.0, q.1, b.0, b.1);
}

struct Pen<'a> { s: &'a mut String, x: f32, y: f32, k: f32, at: (f32, f32) }
impl Pen<'_> { fn p(&self, x: f32, y: f32) -> (f32, f32) { (self.x + x * self.k, self.y + y * self.k) } }
impl ttf_parser::OutlineBuilder for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) { self.at = self.p(x, y); let _ = writeln!(self.s, "{:.2} {:.2} m", self.at.0, self.at.1); }
    fn line_to(&mut self, x: f32, y: f32) { self.at = self.p(x, y); let _ = writeln!(self.s, "{:.2} {:.2} l", self.at.0, self.at.1); }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) { let (c, to) = (self.p(a, b), self.p(x, y)); bend(self.s, self.at, c, to); self.at = to; }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, e: f32, x: f32, y: f32) {
        let (p, q) = (self.p(a, b), self.p(c, e));
        self.at = self.p(x, y);
        let _ = writeln!(self.s, "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c", p.0, p.1, q.0, q.1, self.at.0, self.at.1);
    }
    fn close(&mut self) { self.s.push_str("h\n"); }
}
pub fn outline(s: &mut String, line: &str, mut x: f32, y: f32, size: f32, face: &ttf_parser::Face) -> Res<()> {
    let k = size / f32::from(face.units_per_em());
    let from = s.len();
    for c in line.chars() {
        if matches!(c, '\u{fe00}'..='\u{fe0f}' | '\u{200b}'..='\u{200d}') { continue; }
        // the page shows other fonts' characters too; here there is this font only
        let g = face.glyph_index(c).ok_or_else(|| format!("glyph:{c}"))?;
        face.outline_glyph(g, &mut Pen { s, x, y, k, at: (0., 0.) });
        x += f32::from(face.glyph_hor_advance(g).unwrap_or(0)) * k;
    }
    if s.len() > from { s.push_str("f\n"); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn font() -> Vec<u8> { std::fs::read("assets/fonts/NotoSansJP-Regular.otf").unwrap() }
    fn sheet(more: Dictionary) -> Vec<u8> {
        let mut d = Document::with_version("1.7");
        let up = d.new_object_id();
        let foreign = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Text", "Rect" => nums(&[1., 1., 9., 9.]), "Contents" => words("old") });
        let popup = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Popup", "Rect" => nums(&[1., 1., 9., 9.]), "Parent" => foreign });
        let mut p = dictionary! { "Type" => "Page", "Parent" => up, "Annots" => vec![foreign.into(), popup.into()] };
        p.extend(&more);
        let p = d.add_object(p);
        d.set_object(up, dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![p.into()], "MediaBox" => nums(&[0., 0., 200., 100.]) });
        let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => up });
        d.trailer.set("Root", root);
        let mut b = vec![];
        d.save_to(&mut b).unwrap();
        b
    }
    fn changes(s: &str) -> Vec<Change> { serde_json::from_str(s).unwrap() }
    fn annots(b: &[u8]) -> Vec<Dictionary> {
        let d = Document::load_mem(b).unwrap();
        let p = *d.get_pages().values().next().unwrap();
        d.get_page_annotations(p).unwrap().into_iter().cloned().collect()
    }
    fn rect(a: &Dictionary) -> Vec<i32> { a.get(b"Rect").unwrap().as_array().unwrap().iter().map(|o| o.as_float().unwrap().round() as i32).collect() }
    const NOTE: &str = r##"[{"page":0,"w":200,"h":100,"add":[{"t":"note","x":10,"y":5,"c":"#ffe14d","s":"確認","m":"D:20260101000000Z","own":"{}"}]}]"##;

    #[test]
    fn a_comment_by_hand_comes_back() {
        let line = Line { p: vec![10., 20., 30.5, 40.], w: 1.2, v: vec![1., 1.5], c: "#e0312d".into() };
        let m = Mark { what: What::Note { x: 5., y: 6. }, c: "#ffd400".into(), s: String::new(), m: String::new(), own: String::new(), hand: vec![line.clone()] };
        assert!(m.comment() && BY_HAND.contains(&m.told()));
        // words beside it are what others see
        assert_eq!(Mark { s: "言葉".into(), ..m.clone() }.told(), "言葉");
        let j = ascii(&serde_json::json!({ "mark": Mark { s: "山田 𠮷\"\\".into(), ..m.clone() } }).to_string());
        assert!(j.is_ascii());
        let back: Mark = serde_json::from_value(serde_json::from_str::<serde_json::Value>(&j).unwrap()["mark"].clone()).unwrap();
        assert_eq!((back.s.as_str(), &back.hand), ("山田 𠮷\"\\", &vec![line]));
        // a mark of before has none
        let old: Mark = serde_json::from_str(r##"{"t":"note","x":1,"y":2,"c":"#ffd400","s":"a"}"##).unwrap();
        assert!(old.hand.is_empty() && !serde_json::to_string(&old).unwrap().contains("hand"));
    }
    #[test]
    fn the_old_file_stays_and_the_mark_is_added() {
        let b = sheet(Dictionary::new());
        let out = write(b.clone(), &changes(NOTE), &font()).unwrap();
        assert!(out.starts_with(&b));
        let a = annots(&out);
        assert_eq!(a.len(), 3);
        assert_eq!(rect(&a[2]), [10, 75, 30, 95]);
        assert_eq!(a[2].get(b"Contents").unwrap(), &words("確認"));
        // again, on what was written; and away again
        let twice = write(out, &changes(NOTE), &font()).unwrap();
        assert_eq!(annots(&twice).len(), 4);
        let less = write(twice, &changes(r#"[{"page":0,"w":200,"h":100,"remove":[2,3]}]"#), &font()).unwrap();
        assert_eq!(annots(&less).len(), 2);
        // nothing of the marks is left in the file, wherever it was
        let d = Document::load_mem(&less).unwrap();
        assert!(!format!("{:?}", d.objects).contains("DatspinPDF"));
        let hex = |b: &[u8]| "確認".encode_utf16().flat_map(u16::to_be_bytes).map(|x| format!("{x:02X}")).collect::<String>().as_bytes().iter().eq(b);
        assert!(!less.windows(8).any(|w| hex(&w.to_ascii_uppercase())));
        assert_eq!(less.windows(5).filter(|w| w == b"%%EOF").count(), 1);
        // a mark changed: a new object, which the table's size must count
        let more = NOTE.replace("\"add\"", "\"remove\":[1],\"add\"");
        let d = Document::load_mem(&write(less, &changes(&more), &font()).unwrap()).unwrap();
        assert_eq!(d.trailer.get(b"Size").unwrap().as_i64().unwrap(), i64::from(d.objects.keys().map(|k| k.0).max().unwrap()) + 1);
    }
    #[test]
    fn a_turned_and_cut_page() {
        // 90 clockwise, cut to 20..180 x 10..90: shown 80 wide, 160 high; its top left is the cut's bottom left
        let s = NOTE.replace("200", "80").replace("\"h\":100", "\"h\":160");
        for (turn, want) in [(90, [25, 20, 45, 40].map(|v| v)), (270, [155, 60, 175, 80])] {
            let b = sheet(dictionary! { "CropBox" => nums(&[20., 10., 180., 90.]), "Rotate" => turn });
            let a = annots(&write(b, &changes(&s), &font()).unwrap());
            assert_eq!(rect(&a[2]), want, "{turn}");
        }
        let b = sheet(dictionary! { "Rotate" => 180 });
        assert_eq!(rect(&annots(&write(b, &changes(NOTE), &font()).unwrap())[2]), [170, 5, 190, 25]);
    }
    #[test]
    fn a_popup_goes_with_its_annotation_and_a_note_is_reworded() {
        let b = sheet(Dictionary::new());
        assert!(annots(&write(b.clone(), &changes(r#"[{"page":0,"w":200,"h":100,"remove":[0]}]"#), &font()).unwrap()).is_empty());
        let a = annots(&write(b.clone(), &changes(r#"[{"page":0,"w":200,"h":100,"say":[[0,"新しい"]]}]"#), &font()).unwrap());
        assert_eq!(a[0].get(b"Contents").unwrap(), &words("新しい"));
        assert_eq!(write(b, &changes(r#"[{"page":0,"w":200,"h":100,"remove":[7]}]"#), &font()).unwrap_err(), "changed");
    }
    #[test]
    fn a_file_with_a_wrong_table_is_not_added_to() {
        let mut b = sheet(Dictionary::new());
        let at = b.windows(4).position(|w| w == b" obj").unwrap();
        b.splice(at - 3..at - 3, *b"%x\n");
        assert_eq!(write(b, &changes(NOTE), &font()).unwrap_err(), "damaged");
    }
    #[test]
    fn a_line_of_changing_width() {
        let area = |o: &Vec<(f32, f32)>| (0..o.len()).map(|i| { let (a, b) = (o[i], o[(i + 1) % o.len()]); a.0 * b.1 - b.0 * a.1 }).sum::<f32>() / 2.;
        // 100 long, 2 wide at one end and 4 at the other, with round ends
        let l = shape(&[(0., 0.), (50., 0.), (100., 0.)], &[2., 3., 4.]);
        assert_eq!(l.len(), 1);
        assert!((area(&l[0]).abs() - (300. + std::f32::consts::PI * 2.5)).abs() < 2., "{}", area(&l[0]));
        // a sharp corner: two, filled the same way round
        let l = shape(&[(0., 0.), (50., 0.), (50., 50.)], &[2., 2., 2.]);
        assert!(l.iter().all(|o| area(o) * area(&l[0]) > 0.), "{:?}", l.iter().map(area).collect::<Vec<_>>());
        assert_eq!(shape(&[(5., 5.)], &[2.]).len(), 1);
        let s = r##"[{"page":0,"w":200,"h":100,"add":[{"t":"ink","p":[10,10,50,20,90,10],"w":2,"v":[1,2,1],"c":"#e0312d","s":"","m":"D:20260101000000Z"}]}]"##;
        assert!(write(sheet(Dictionary::new()), &changes(s), &font()).is_ok());
    }
    #[test]
    fn text_needs_glyphs() {
        let s = |t: &str| format!(r##"[{{"page":0,"w":200,"h":100,"add":[{{"t":"text","x":10,"y":5,"w":90,"h":20,"size":12,"lines":["{t}"],"c":"#e0312d","s":"{t}","m":"D:20260101000000Z"}}]}}]"##);
        assert!(write(sheet(Dictionary::new()), &changes(&s("採点 OK")), &font()).is_ok());
        assert_eq!(write(sheet(Dictionary::new()), &changes(&s("a😀")), &font()).unwrap_err(), "glyph:😀");
    }
}
