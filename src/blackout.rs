//! Blacking out for good. A page with a blacked out place is made anew from what can be seen on it: its picture with the
//! black in it, and an invisible layer of the letters that are left, so that it can still be searched. Nothing of the old
//! page goes into the new file, so nothing under the black can be found there, however the page was built. What else in the
//! file may hold the same words goes or is looked through, and the new file is read again before it is handed over.
use crate::marks::{err, nums, words as string, Change, Sight};
use crate::pdf::{Api, Doc, Pic, Ptr};
use crate::plain;
use crate::tidy::{annots, is_name as is, real};
use lopdf::{dictionary, Dictionary, Document, IncrementalDocument, Object, ObjectId, Stream};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::c_int;
use std::fmt::Write;

type Res<T> = Result<T, String>;
/// A page, and a place on it in shares of the page as shown: left, top, right, bottom.
pub type Spot = (usize, [f32; 4]);
/// What the person is to know. same: pages where words that were blacked out can still be read; other: how many other places
/// (notes, fields, names) hold them; made: how many pages were made anew.
#[derive(Default, Debug, PartialEq)]
pub struct Told { pub same: Vec<usize>, pub other: usize, pub made: usize }

static BLANK: &[u8] = include_bytes!("../assets/fonts/glyphless.ttf");
const FONT: &str = "DatspinGlyphless";
/// Dots an inch: for pages of text and drawings, and at most (a fine scan keeps its own).
const DPI: (f32, f32) = (300., 600.);
const MOST: f32 = 60e6;

fn dict(d: &Document, id: ObjectId) -> Option<&Dictionary> { real(d, d.get_object(id).ok()?).as_dict().ok() }
fn meet(a: &[f32; 4], b: &[f32; 4]) -> bool { a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3] }
/// More than a rim of the letter lies in the place.
pub fn covers(b: &[f32; 4], letter: &[f32; 4]) -> bool {
    let (w, h) = (letter[2] - letter[0], letter[3] - letter[1]);
    let (x, y) = (b[2].min(letter[2]) - b[0].max(letter[0]), b[3].min(letter[3]) - b[1].max(letter[1]));
    x > 0. && y > 0. && x >= w * 0.12 && y >= h * 0.12
}

// ---- the page as PDFium sees it
/// way: quarter turns to the left its line runs in, as shown.
struct Letter { c: char, at: [f32; 4], way: u8 }
struct Seen { page: usize, pic: Pic, letters: Vec<Letter>, out: BTreeSet<usize>, size: (f32, f32) }

unsafe fn place(a: &Api, p: Ptr, x: f32, y: f32) -> (f32, f32) { const K: i32 = 1_000_000; let (mut u, mut v) = (0, 0); unsafe { (a.FPDF_PageToDevice)(p, 0, 0, K, K, 0, x.into(), y.into(), &mut u, &mut v); } (u as f32 / K as f32, v as f32 / K as f32) }
unsafe fn boxed(a: &Api, p: Ptr, r: [f32; 4]) -> [f32; 4] { let (p, q) = unsafe { (place(a, p, r[0], r[1]), place(a, p, r[2], r[3])) }; [p.0.min(q.0), p.1.min(q.1), p.0.max(q.0), p.1.max(q.1)] }
/// Pictures (3) and groups (5) on a page: kind, box, and a picture's own size.
unsafe fn things(d: &Doc, p: Ptr) -> Vec<(c_int, [f32; 4], (u32, u32))> {
    let a = d.api;
    unsafe {
        (0..(a.FPDFPage_CountObjects)(p)).filter_map(|i| {
            let o = (a.FPDFPage_GetObject)(p, i);
            let kind = (a.FPDFPageObj_GetType)(o);
            if kind != 3 && kind != 5 { return None; }
            let mut r = [0f32; 4];
            let [l, b, x, t] = &mut r;
            if (a.FPDFPageObj_GetBounds)(o, l, b, x, t) == 0 { return None; }
            let (mut w, mut h) = (0, 0);
            if kind == 3 { (a.FPDFImageObj_GetImagePixelSize)(o, &mut w, &mut h); }
            Some((kind, boxed(a, p, r), (w, h)))
        }).collect()
    }
}
/// Does part of a picture or group (of these kinds) lie beyond the page's edge, where this page does not show it?
fn beyond(d: &Doc, page: usize, kinds: &[c_int]) -> bool {
    let p = unsafe { d.hold(page) };
    !p.is_null() && unsafe { things(d, p) }.iter().any(|t| kinds.contains(&t.0) && (t.1[0] < -0.01 || t.1[1] < -0.01 || t.1[2] > 1.01 || t.1[3] > 1.01))
}
/// How large the page's picture is to be: as fine as a scan that fills the page, else 300 dots an inch.
fn fine(size: (f32, f32), l: &[(c_int, [f32; 4], (u32, u32))]) -> (usize, usize) {
    let (iw, ih) = (size.0 / 72., size.1 / 72.);
    let mut dots = (iw * DPI.0, ih * DPI.0);
    if let Some((_, r, (w, h))) = l.iter().filter(|t| t.0 == 3 && (t.1[2] - t.1[0]) * (t.1[3] - t.1[1]) > 0.5).max_by_key(|t| t.2.0) {
        // a picture lying on its side is turned by the page
        let (rw, rh) = (r[2] - r[0], r[3] - r[1]);
        let on = |w: f32, h: f32| (w / rw, h / rh);
        let l = [on(*w as f32, *h as f32), on(*h as f32, *w as f32)];
        let odd = |q: &(f32, f32)| ((q.0 / iw) / (q.1 / ih)).ln().abs();
        let q = if odd(&l[0]) <= odd(&l[1]) { l[0] } else { l[1] };
        if q.0 / iw > DPI.0 { let k = (DPI.1 / (q.0 / iw)).min(1.); dots = (q.0 * k, q.1 * k); }
    }
    let k = (MOST / (dots.0 * dots.1)).sqrt().min(1.);
    (((dots.0 * k).round() as usize).max(1), ((dots.1 * k).round() as usize).max(1))
}
fn pixels(b: &[f32; 4], w: usize, h: usize, by: f32) -> [usize; 4] { let f = |v: f32, n: usize, by: f32| (v * n as f32 + by).clamp(0., n as f32) as usize; [f(b[0], w, -by), f(b[1], h, -by), f(b[2], w, by + 0.999), f(b[3], h, by + 0.999)] }
/// Is there something to be seen in this part of the picture, not one colour only?
fn shows(q: &Pic, b: &[f32; 4]) -> bool {
    let [x0, y0, x1, y1] = pixels(b, q.w, q.h, 0.);
    let (mut lo, mut hi) = ([255u32; 3], [0u32; 3]);
    for y in y0..y1 { for p in &q.px[y * q.w + x0..y * q.w + x1] { for (i, s) in [16, 8, 0].into_iter().enumerate() { let v = p >> s & 255; lo[i] = lo[i].min(v); hi[i] = hi[i].max(v); } } }
    (0..3).any(|i| hi[i] > lo[i] + 24)
}
/// ours: the page was made here before, its invisible letters are known to lie where they belong.
fn see(d: &Doc, page: usize, spots: &[[f32; 4]], ours: bool, gone: &mut Vec<String>) -> Res<Seen> {
    let a = d.api;
    let size = d.size(page);
    // SAFETY: a page of this document, on the library's one thread
    unsafe {
        let p = d.hold(page);
        if p.is_null() { return Err(say!("{} ページを読めませんでした", "page {} could not be read", page + 1)); }
        // marks and fields that touch the black become part of the picture; the others stay as they are
        let (mut out, mut hide) = (BTreeSet::new(), vec![]);
        for i in 0..(a.FPDFPage_GetAnnotCount)(p) {
            let n = (a.FPDFPage_GetAnnot)(p, i);
            if n.is_null() { continue; }
            let mut r = [0f32; 4];                                             // left, top, right, bottom
            let ok = (a.FPDFAnnot_GetRect)(n, r.as_mut_ptr()) != 0;
            let b = boxed(a, p, r);
            if (a.FPDFAnnot_GetSubtype)(n) != 16 && (!ok || spots.iter().any(|s| meet(s, &b))) { out.insert(i as usize); } else { hide.push(i as usize); }
            (a.FPDFPage_CloseAnnot)(n);
        }
        let (w, h) = fine(size, &things(d, p));
        let mut pic = d.draw(page, w, h, &hide).ok_or("draw")?;
        for q in &mut pic.px { *q &= 0xff_ffff; }
        for s in spots { let [x0, y0, x1, y1] = pixels(s, w, h, 0.); for y in y0..y1 { pic.px[y * w + x0..y * w + x1].fill(0); } }
        let mut letters = vec![];
        let t = (a.FPDFText_LoadPage)(p);
        if !t.is_null() {
            let mut run = String::new();
            let mut skip = false;
            for i in 0..(a.FPDFText_CountChars)(t) {
                if std::mem::take(&mut skip) { continue; }
                let mut u = (a.FPDFText_GetUnicode)(t, i);
                // a letter in two halves
                if (0xd800..0xdc00).contains(&u) { let l = (a.FPDFText_GetUnicode)(t, i + 1); if (0xdc00..0xe000).contains(&l) { u = 0x10000 + ((u - 0xd800) << 10) + (l - 0xdc00); skip = true; } }
                let Some(c) = char::from_u32(u).filter(|c| !c.is_control() && !matches!(*c, '\u{fffe}' | '\u{ffff}' | '\u{0}')) else { if !run.is_empty() { gone.push(std::mem::take(&mut run)); } continue };
                let mut r = [0f32; 4];
                let made = (a.FPDFText_IsGenerated)(t, i) == 1;
                if (a.FPDFText_GetLooseCharBox)(t, i, r.as_mut_ptr()) == 0 || made { if !run.is_empty() { run.push(' '); } continue; }
                let b = boxed(a, p, r);
                if spots.iter().any(|s| covers(s, &b)) { run.push(c); continue; }
                if !run.is_empty() && !c.is_whitespace() { gone.push(std::mem::take(&mut run)); }
                // letters nobody sees (what a machine read in a scan may lie beside its place) do not go along
                let o = (a.FPDFText_GetTextObject)(t, i);
                if !ours && !o.is_null() && (a.FPDFTextObj_GetTextRenderMode)(o) == 3 { continue; }
                if b[2] <= b[0] || b[3] <= b[1] || b[2] <= 0. || b[3] <= 0. || b[0] >= 1. || b[1] >= 1. { continue; }
                if c.is_whitespace() || shows(&pic, &b) { let turn = (f64::from((a.FPDFText_GetCharAngle)(t, i)).to_degrees() / 90.).round() as i32 - (a.FPDFPage_GetRotation)(p); letters.push(Letter { c, at: b, way: turn.rem_euclid(4) as u8 }); }
            }
            if !run.is_empty() { gone.push(run); }
            // the letters of a ligature have one box together: each its part of it
            let mut i = 0;
            while i < letters.len() {
                let b = letters[i].at;
                let n = letters[i..].iter().take_while(|l| l.at == b).count();
                if n > 1 && letters[i].way == 0 { let z = (b[2] - b[0]) / n as f32; for (k, l) in letters[i..i + n].iter_mut().enumerate() { (l.at[0], l.at[2]) = (b[0] + z * k as f32, b[0] + z * (k + 1) as f32); } }
                i += n;
            }
            (a.FPDFText_ClosePage)(t);
        }
        Ok(Seen { page, pic, letters, out, size })
    }
}

// ---- its picture and letters in PDF
fn deflate(b: &[u8]) -> Vec<u8> { let mut e = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::new(6)); let _ = std::io::Write::write_all(&mut e, b); e.finish().unwrap_or_default() }
fn picture(q: &Pic) -> Stream {
    let grey = q.px.iter().all(|p| { let (r, g, b) = (p >> 16 & 255, p >> 8 & 255, p & 255); r == g && g == b });
    let two = grey && q.px.iter().all(|p| matches!(p & 255, 0 | 255));
    let x = |space: &str, bits: i64| dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => q.w as i64, "Height" => q.h as i64, "ColorSpace" => space, "BitsPerComponent" => bits, "Filter" => "FlateDecode" };
    if two {
        let mut b = Vec::with_capacity(q.w.div_ceil(8) * q.h);
        for row in q.px.chunks_exact(q.w) { for c in row.chunks(8) { b.push(c.iter().enumerate().fold(0u8, |v, (i, p)| v | ((p & 1) as u8) << (7 - i))); } }
        return Stream::new(x("DeviceGray", 1), deflate(&b)).with_compression(false);
    }
    let b: Vec<u8> = if grey { q.px.iter().map(|p| *p as u8).collect() } else { q.px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect() };
    let (space, flat) = (if grey { "DeviceGray" } else { "DeviceRGB" }, deflate(&b));
    // text and drawings stay without loss; photographs and grainy scans would be too large so
    if flat.len() * 8 > b.len() && q.w < 65_536 && q.h < 65_536 {
        let mut j = vec![];
        let e = jpeg_encoder::Encoder::new(&mut j, 90);
        if e.encode(&b, q.w as u16, q.h as u16, if grey { jpeg_encoder::ColorType::Luma } else { jpeg_encoder::ColorType::Rgb }).is_ok() && j.len() * 3 < flat.len() * 2 {
            let mut d = x(space, 8);
            d.set("Filter", "DCTDecode");
            return Stream::new(d, j).with_compression(false);
        }
    }
    Stream::new(x(space, 8), flat).with_compression(false)
}
#[derive(Default)]
pub struct Script { code: HashMap<char, u16>, l: Vec<char> }
impl Script {
    pub fn of(&mut self, c: char) -> Option<u16> {
        if let Some(n) = self.code.get(&c) { return Some(*n); }
        if self.l.len() >= 65_000 { return None; }
        self.l.push(c);
        self.code.insert(c, self.l.len() as u16);
        Some(self.l.len() as u16)
    }
    /// The font for lines across, and for lines down.
    pub fn fonts(&self, d: &mut Document) -> [ObjectId; 2] {
        let mut m = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
        for (k, l) in self.l.chunks(100).enumerate() {
            let _ = writeln!(m, "{} beginbfchar", l.len());
            for (i, c) in l.iter().enumerate() { let _ = write!(m, "<{:04X}> <", k * 100 + i + 1); for u in c.encode_utf16(&mut [0; 2]) { let _ = write!(m, "{u:04X}"); } m.push_str(">\n"); }
            m.push_str("endbfchar\n");
        }
        m.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
        let gid: Vec<u8> = [0, 0].into_iter().chain(self.l.iter().flat_map(|_| [0, 1])).collect();
        let mut put = |x: Dictionary, b: &[u8]| { let mut x = x; x.set("Filter", "FlateDecode"); d.add_object(Stream::new(x, deflate(b)).with_compression(false)) };
        let (file, words, gid) = (put(dictionary! { "Length1" => BLANK.len() as i64 }, BLANK), put(dictionary! {}, m.as_bytes()), put(dictionary! {}, &gid));
        let about = d.add_object(dictionary! { "Type" => "FontDescriptor", "FontName" => FONT, "Flags" => 4, "FontBBox" => nums(&[0., 0., 1000., 1000.]), "ItalicAngle" => 0, "Ascent" => 1000, "Descent" => 0, "CapHeight" => 1000, "StemV" => 80, "FontFile2" => file });
        let cid = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => FONT, "CIDSystemInfo" => dictionary! { "Registry" => Object::string_literal("Adobe"), "Ordering" => Object::string_literal("Identity"), "Supplement" => 0 }, "FontDescriptor" => about, "DW" => 1000, "DW2" => nums(&[880., -1000.]), "CIDToGIDMap" => gid });
        ["Identity-H", "Identity-V"].map(|e| d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type0", "BaseFont" => FONT, "Encoding" => e, "DescendantFonts" => vec![cid.into()], "ToUnicode" => words }))
    }
}
/// What a page draws: the picture over all of it, then the letters, each in its place.
fn content(s: &Seen, m: [f32; 6], (w, h): (f32, f32), script: &mut Script) -> Vec<u8> {
    let m = m.map(|v| format!("{v:.5}")).join(" ");
    let mut t = format!("q\n{m} cm\n{w:.4} 0 0 {h:.4} 0 0 cm\n/Page Do\nQ\n");
    if s.letters.is_empty() { return t.into_bytes(); }
    let _ = write!(t, "q\n{m} cm\nBT\n3 Tr\n");
    let at: Vec<[f32; 4]> = s.letters.iter().map(|l| [l.at[0] * w, h - l.at[3] * h, l.at[2] * w, h - l.at[1] * h]).collect();
    // one below the other: a line that runs down
    let below = |i: usize, j: usize| { let (Some(a), Some(b)) = (at.get(i), at.get(j)) else { return false }; let (z, by) = (a[2] - a[0], a[3] - b[3]); !s.letters[i].c.is_ascii() && !s.letters[j].c.is_ascii() && ((a[0] + a[2]) - (b[0] + b[2])).abs() < 0.6 * z && by > 0.5 * z && by < 1.8 * z };
    let mut last = (0, 0.);
    for (i, (l, b)) in s.letters.iter().zip(&at).enumerate() {
        let Some(n) = script.of(l.c) else { continue };
        let (wide, tall) = (b[2] - b[0], b[3] - b[1]);
        let down = l.way == 0 && (below(i, i + 1) || i > 0 && below(i - 1, i));
        let (z, long) = if down { (wide, wide) } else if l.way % 2 == 0 { (tall, wide) } else { (wide, tall) };
        let z = (z * 100.).round().max(1.) / 100.;
        if (i32::from(down), z) != last { let _ = writeln!(t, "/{} {z} Tf", if down { "V" } else { "F" }); last = (i32::from(down), z); }
        let (turn, x, y) = match l.way { _ if down => ("1 0 0 1", (b[0] + b[2]) / 2., (b[1] + b[3]) / 2. + 0.38 * z), 1 => ("0 1 -1 0", b[2], b[1]), 2 => ("-1 0 0 -1", b[2], b[3]), 3 => ("0 -1 1 0", b[0], b[3]), _ => ("1 0 0 1", b[0], b[1]) };
        let _ = writeln!(t, "{:.1} Tz {turn} {x:.2} {y:.2} Tm <{n:04X}> Tj", 100. * long / z);
    }
    t.push_str("ET\nQ\n");
    t.into_bytes()
}

// ---- the document around it
/// The streams a page's contents are in.
fn contents(d: &Document, page: ObjectId) -> BTreeSet<ObjectId> {
    let mut out = BTreeSet::new();
    if let Some(c) = dict(d, page).and_then(|x| x.get(b"Contents").ok()) {
        if let (Object::Reference(id), Object::Stream(_)) = (c, real(d, c)) { out.insert(*id); }
        if let Ok(a) = real(d, c).as_array() { out.extend(a.iter().filter_map(|o| o.as_reference().ok())); }
    }
    out
}
/// A page's /Resources, its own or from the nodes above it.
fn resources(d: &Document, page: ObjectId) -> Option<&Dictionary> {
    let mut x = dict(d, page)?;
    for _ in 0..64 { if let Ok(r) = x.get(b"Resources") { return real(d, r).as_dict().ok(); } x = real(d, x.get(b"Parent").ok()?).as_dict().ok()?; }
    None
}
/// Every stream that can be reached from here, but not through fonts or back to pages.
fn reach(d: &Document, o: &Object) -> BTreeSet<ObjectId> {
    let (mut out, mut seen, mut todo) = (BTreeSet::new(), HashSet::new(), vec![o]);
    while let Some(o) = todo.pop() {
        match o {
            Object::Reference(id) => if seen.insert(*id) { if let Ok(o) = d.get_object(*id) { if o.as_stream().is_ok() { out.insert(*id); } todo.push(o); } },
            Object::Array(a) => todo.extend(a),
            Object::Dictionary(x) | Object::Stream(Stream { dict: x, .. }) => todo.extend(x.iter().filter(|(k, _)| !matches!(k.as_slice(), b"Parent" | b"Font" | b"P" | b"Pg")).map(|x| x.1)),
            _ => {}
        }
    }
    out
}
/// The pictures and groups a page's resources name: the name, is it a group, does the page draw it, all that is in it.
fn named(d: &Document, page: ObjectId) -> Vec<(Vec<u8>, bool, bool, BTreeSet<ObjectId>)> {
    let Some(x) = resources(d, page).and_then(|r| r.get(b"XObject").ok()).and_then(|o| real(d, o).as_dict().ok()) else { return vec![] };
    let text = d.get_page_content(page);
    let drawn = |k: &[u8]| !k.iter().all(u8::is_ascii_alphanumeric) || text.windows(k.len() + 1).enumerate().any(|(i, w)| w[0] == b'/' && w[1..] == *k && text.get(i + k.len() + 1).is_none_or(|c| !c.is_ascii_alphanumeric()));
    x.iter().map(|(k, o)| (k.clone(), real(d, o).as_stream().is_ok_and(|s| is(&s.dict, b"Subtype", b"Form")), drawn(k), reach(d, o))).collect()
}
/// The words of a PDF string.
fn said(b: &[u8]) -> String {
    if let Some(b) = b.strip_prefix(&[0xfe, 0xff]) { return String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()); }
    if let Some(b) = b.strip_prefix(&[0xff, 0xfe]) { return String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()); }
    std::str::from_utf8(b).map_or_else(|_| b.iter().map(|c| *c as char).collect(), Into::into)
}
fn holds(l: &[Vec<char>], s: &str) -> bool { if l.is_empty() || s.is_empty() { return false; } let t = plain(s.chars()).0; l.iter().any(|w| t.windows(w.len()).any(|x| x == w)) }
/// A title with the words taken out.
fn masked(l: &[Vec<char>], s: &str) -> Option<String> {
    let all: Vec<char> = s.chars().collect();
    let (t, at) = plain(all.iter().copied());
    let mut hit = vec![false; all.len()];
    for w in l { for i in 0..(t.len() + 1).saturating_sub(w.len()) { if t[i..i + w.len()] == w[..] { hit[at[i]..=at[i + w.len() - 1]].fill(true); } } }
    hit.contains(&true).then(|| all.iter().zip(hit).map(|(c, h)| if h && !c.is_whitespace() { '■' } else { *c }).collect())
}
/// Every string in an object, not going through references.
fn strings<'a>(o: &'a Object, f: &mut dyn FnMut(&'a [u8])) {
    match o { Object::String(s, _) | Object::Name(s) => f(s), Object::Array(a) => a.iter().for_each(|o| strings(o, f)), Object::Dictionary(x) => x.iter().for_each(|x| strings(x.1, f)), Object::Stream(s) => s.dict.iter().for_each(|x| strings(x.1, f)), _ => {} }
}
/// Out of every dictionary: what programs keep beside the page (their own copy of it, small pictures, descriptions).
fn strip(o: &mut Object) {
    let x = match o { Object::Dictionary(x) => x, Object::Stream(s) => &mut s.dict, Object::Array(a) => { a.iter_mut().for_each(strip); return; } _ => return };
    for k in [&b"PieceInfo"[..], b"Thumb", b"Metadata", b"AF"] { x.remove(k); }
    x.iter_mut().for_each(|x| strip(x.1));
}
/// The field a box on the page belongs to.
fn field(d: &Document, mut id: ObjectId) -> ObjectId { for _ in 0..32 { match dict(d, id) { Some(x) if !x.has(b"T") => match x.get(b"Parent").and_then(Object::as_reference) { Ok(p) => id = p, Err(_) => break }, _ => break } } id }

/// The PDF with the spots black and what was under them gone. The file is not encrypted.
pub fn out(api: &Api, bytes: Vec<u8>, spots: &[Spot]) -> Res<(Vec<u8>, Told)> {
    let d = Document::load_mem(&bytes).map_err(|e| format!("read: {e}"))?;
    if d.trailer.has(b"Encrypt") || d.encryption_state.is_some() { return Err("protected".into()); }
    if !crate::marks::sound(&bytes, &d) { return Err("read: damaged".into()); }
    let doc = Doc::of_bytes(api, bytes).map_err(|_| "read: PDFium")?;
    let pages: Vec<ObjectId> = d.get_pages().into_values().collect();
    let mut by: BTreeMap<usize, Vec<[f32; 4]>> = BTreeMap::new();
    for (p, b) in spots {
        if *p >= pages.len() { return Err(format!("page {p}")); }
        let z = doc.size(*p);
        // a hair wider: letters lean out of their boxes
        by.entry(*p).or_default().push([b[0] - 0.4 / z.0, b[1] - 0.2 / z.1, b[2] + 0.4 / z.0, b[3] + 0.2 / z.1].map(|v| v.clamp(0., 1.)));
    }
    let black = by.clone();
    let base = IncrementalDocument::create_from(vec![], d);
    let d = base.get_prev_documents();
    let sight = |p: usize| -> Res<([f32; 6], (f32, f32))> { let (w, h) = Sight::shown(&base, pages[p])?; Ok((Sight::of(&base, pages[p], &Change { page: 0, w, h, remove: vec![], say: vec![], add: vec![], pics: Default::default() })?.m, (w, h))) };
    // what lies under the black: the contents of these pages, and the pictures (3) or groups (5) drawn there
    let (mut whole, mut parts) = (BTreeSet::new(), BTreeSet::new());
    for (p, l) in &black {
        whole.extend(contents(d, pages[*p]));
        let at = unsafe { doc.hold(*p) };
        let under: Vec<c_int> = if at.is_null() { vec![3, 5] } else { unsafe { things(&doc, at) }.iter().filter(|t| l.iter().any(|s| meet(s, &t.1))).map(|t| t.0).collect() };
        for (_, group, drawn, all) in named(d, pages[*p]) { if drawn && under.contains(&if group { 5 } else { 3 }) { parts.extend(all); } }
    }
    // other pages may hold the same picture. One that only names it loses the name; one that shows another part of it (a cut
    // spread) is made anew; one that shows all of it keeps it
    let mut others = BTreeSet::new();
    let mut unname: Vec<(usize, Vec<Vec<u8>>)> = vec![];
    for (i, id) in pages.iter().enumerate().filter(|(i, _)| !black.contains_key(i)) {
        // contents used by several pages (a letterhead): seen there as here when the pages show the same part
        let own = contents(d, *id);
        if !own.is_disjoint(&whole) {
            let me = sight(i)?;
            if black.keys().any(|p| !own.is_disjoint(&contents(d, pages[*p])) && sight(*p).map_or(true, |s| s != me)) { by.insert(i, vec![]); continue; }
            others.extend(own);
        }
        let Some(r) = resources(d, *id).filter(|_| !parts.is_empty()) else { continue };
        if r.iter().any(|(k, o)| *k != b"XObject" && *k != b"Font" && !reach(d, o).is_disjoint(&parts)) { by.insert(i, vec![]); continue; }
        if !r.get(b"XObject").is_ok_and(|o| !reach(d, o).is_disjoint(&parts)) { continue; }
        let l: Vec<_> = named(d, *id).into_iter().filter(|x| !x.3.is_disjoint(&parts)).collect();
        let kinds: Vec<c_int> = l.iter().filter(|x| x.2).map(|x| if x.1 { 5 } else { 3 }).collect();
        if !kinds.is_empty() && beyond(&doc, i, &kinds) { by.insert(i, vec![]); continue; }
        unname.push((i, l.into_iter().filter(|x| !x.2).map(|x| x.0).collect()));
    }
    // pages that stay may have a piece byte for byte the same (an empty frame, a footer): that is theirs
    let bytes_of = |l: &BTreeSet<ObjectId>| l.iter().filter_map(|id| d.get_object(*id).ok()?.as_stream().ok()).map(|s| s.content.clone()).collect::<HashSet<_>>();
    let mut secret: HashSet<Vec<u8>> = bytes_of(&whole.difference(&others).copied().collect()).into_iter().filter(|s| s.len() > 24).collect();
    for (i, id) in pages.iter().enumerate() { if secret.is_empty() { break; } if !by.contains_key(&i) { for id in contents(d, *id) { if let Ok(s) = d.get_object(id).and_then(Object::as_stream) { secret.remove(&s.content); } } } }

    let mut sights = HashMap::new();
    for p in by.keys() { sights.insert(*p, sight(*p)?); }
    let mut d = base.get_prev_documents().clone();
    drop(base);
    d.max_id = d.objects.keys().map(|k| k.0).max().unwrap_or(0);

    if !parts.is_empty() {
        // each page with resources of its own, so that no list above the pages holds what is to go
        let own: Vec<(ObjectId, Dictionary)> = pages.iter().filter(|p| dict(&d, **p).is_some_and(|x| !x.has(b"Resources"))).filter_map(|p| Some((*p, resources(&d, *p)?.clone()))).collect();
        for (p, r) in own { d.get_object_mut(p).and_then(Object::as_dict_mut).map_err(err)?.set("Resources", r); }
        for o in d.objects.values_mut() { if let Object::Dictionary(x) = o { if is(x, b"Type", b"Pages") { x.remove(b"Resources"); } } }
        for (i, names) in unname.into_iter().filter(|x| !x.1.is_empty()) {
            let Some(mut r) = resources(&d, pages[i]).cloned() else { continue };
            let Some(mut x) = r.get(b"XObject").ok().and_then(|o| real(&d, o).as_dict().ok()).cloned() else { continue };
            for k in names { x.remove(&k); }
            r.set("XObject", x);
            d.get_object_mut(pages[i]).and_then(Object::as_dict_mut).map_err(err)?.set("Resources", r);
        }
    }
    let (mut gone, mut script, mut fields) = (vec![], Script::default(), HashSet::new());
    let mut made: Vec<(usize, ObjectId, ObjectId)> = vec![];
    let list: Vec<(usize, Vec<[f32; 4]>)> = by.into_iter().collect();
    // PDFium draws one after the other; packing a page takes longer and is shared out
    let cores = std::thread::available_parallelism().map_or(4, usize::from).clamp(1, 8);
    for part in list.chunks(cores) {
        let seen: Vec<Seen> = part.iter().map(|(p, s)| { let ours = dict(&d, pages[*p]).is_some_and(|x| is(x, b"DatspinPDF", b"Black") || is(x, b"SaitenPDF", b"Black")); see(&doc, *p, s, ours, &mut gone) }).collect::<Res<_>>()?;
        let pics: Vec<Stream> = std::thread::scope(|t| { let l: Vec<_> = seen.iter().map(|s| t.spawn(|| picture(&s.pic))).collect(); l.into_iter().map(|h| h.join().map_err(|_| "picture".to_string())).collect::<Res<_>>() })?;
        for (s, pic) in seen.into_iter().zip(pics) {
            let (m, size) = sights[&s.page];
            let id = pages[s.page];
            let marks: Vec<Object> = dict(&d, id).and_then(|x| x.get(b"Annots").ok()).and_then(|o| real(&d, o).as_array().ok()).cloned().unwrap_or_default();
            let ids: HashSet<ObjectId> = s.out.iter().filter_map(|i| marks.get(*i)?.as_reference().ok()).collect();
            fields.extend(ids.iter().filter(|i| dict(&d, **i).is_some_and(|x| is(x, b"Subtype", b"Widget"))).map(|i| field(&d, *i)));
            // with a mark go its window and the answers to it
            let keep: Vec<Object> = marks.iter().enumerate().filter(|(i, o)| !s.out.contains(i) && real(&d, o).as_dict().is_ok_and(|x| ![&b"Parent"[..], b"IRT"].iter().any(|k| x.get(k).and_then(Object::as_reference).is_ok_and(|r| ids.contains(&r))))).map(|x| x.1.clone()).collect();
            let old = dict(&d, id).cloned().unwrap_or_default();
            let mut x = dictionary! { "Type" => "Page", "DatspinPDF" => "Black" };
            for k in [&b"Parent"[..], b"UserUnit", b"Trans", b"Dur"] { if let Ok(v) = old.get(k) { x.set(k, v.clone()); } }
            // the page as shown: its box from the way there and back
            let (a, b) = ((m[4], m[5]), (m[0] * size.0 + m[2] * size.1 + m[4], m[1] * size.0 + m[3] * size.1 + m[5]));
            let r = nums(&[a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)]);
            x.set("Rotate", if m[0].abs() > m[1].abs() { if m[0] > 0. { 0 } else { 180 } } else if m[1] > 0. { 90 } else { 270 });
            x.set("MediaBox", r.clone());
            x.set("CropBox", r);
            if !keep.is_empty() { x.set("Annots", keep); }
            let pic = d.add_object(pic);
            let c = d.add_object(Stream::new(dictionary! { "Filter" => "FlateDecode" }, deflate(&content(&s, m, size, &mut script))).with_compression(false));
            x.set("Contents", c);
            d.set_object(id, x);
            made.push((s.page, id, pic));
            debug_assert!(s.size.0 > 0.);
        }
    }
    drop(doc);
    let font = (!script.l.is_empty()).then(|| script.fonts(&mut d));
    for (_, id, pic) in &made {
        let mut r = dictionary! { "XObject" => dictionary! { "Page" => *pic } };
        if let Some([f, v]) = font { r.set("Font", dictionary! { "F" => f, "V" => v }); }
        d.get_object_mut(*id).and_then(Object::as_dict_mut).map_err(err)?.set("Resources", r);
    }

    // the words that went, line by line: one letter alone, or two figures, are everywhere
    let long = |w: &Vec<char>| w.len() >= if w.iter().all(char::is_ascii) { 3 } else { 2 };
    let words: Vec<Vec<char>> = gone.iter().map(|s| plain(s.chars()).0).filter(long).collect::<BTreeSet<_>>().into_iter().collect();
    // looked for in the rest of the file: also what stands between commas, a name in a short piece of a sentence
    let looked: Vec<Vec<char>> = words.iter().filter(|w| w.len() <= 60).flat_map(|w| w.split(|c| !c.is_alphanumeric() && !matches!(c, '-' | '@' | '.' | '_' | '/' | '・')).map(<[char]>::to_vec)).filter(long).chain(words.iter().cloned()).collect::<BTreeSet<_>>().into_iter().collect();
    around(&mut d, &pages, &fields, &words)?;
    d.prune_objects();
    d.max_id = d.objects.keys().map(|k| k.0).max().unwrap_or(0);
    let mut new = vec![];
    d.save_to(&mut new).map_err(|e| format!("write: {e}"))?;
    drop(d);
    let mut told = proof(api, &new, &black, &looked, &secret, pages.len())?;
    told.made = made.len();
    Ok((new, told))
}
/// What lies around the pages and may hold the same words.
fn around(d: &mut Document, pages: &[ObjectId], fields: &HashSet<ObjectId>, words: &[Vec<char>]) -> Res<()> {
    let root = d.trailer.get(b"Root").and_then(Object::as_reference).map_err(err)?;
    d.trailer.remove(b"Info");
    d.trailer.remove(b"Prev");
    d.trailer.remove(b"XRefStm");
    let names = dict(d, root).and_then(|c| c.get(b"Names").ok()).and_then(|o| real(d, o).as_dict().ok()).cloned();
    if let Ok(c) = d.get_object_mut(root).and_then(Object::as_dict_mut) {
        for k in [&b"StructTreeRoot"[..], b"MarkInfo", b"Threads", b"AA", b"Perms", b"Collection", b"SpiderInfo", b"DSS", b"DPartRoot"] { c.remove(k); }
        // files put into the PDF, and its scripts
        if let Some(mut n) = names { n.remove(b"EmbeddedFiles"); n.remove(b"JavaScript"); n.remove(b"AlternatePresentations"); n.remove(b"Renditions"); if n.is_empty() { c.remove(b"Names"); } else { c.set("Names", n); } }
    }
    d.objects.values_mut().for_each(strip);
    // pages that are no longer in the tree but still pointed at (what a program left behind)
    let live: HashSet<ObjectId> = pages.iter().copied().collect();
    for (id, o) in &mut d.objects { if !live.contains(id) && o.as_dict().is_ok_and(|x| is(x, b"Type", b"Page")) { *o = Object::Null; } }
    let mut live = HashSet::new();
    for p in pages {
        let l = annots(d, *p);
        let keep: Vec<Object> = l.iter().filter(|o| {
            let Ok(x) = real(d, o).as_dict() else { return false };
            if is(x, b"Subtype", b"FileAttachment") { return false; }
            !(is(x, b"Subtype", b"Widget") && o.as_reference().is_ok_and(|i| fields.contains(&field(d, i))))
        }).cloned().collect();
        live.extend(keep.iter().filter_map(|o| o.as_reference().ok()));
        if keep.len() != l.len() { if let Ok(x) = d.get_object_mut(*p).and_then(Object::as_dict_mut) { x.set("Annots", keep); } }
    }
    crate::tidy::prune_fields(d, root, &live);
    // bookmarks: the words in them turn black, too
    let first = dict(d, root).and_then(|c| c.get(b"Outlines").ok()).and_then(|o| o.as_reference().ok());
    let (mut todo, mut seen) = (vec![first], HashSet::new());
    while let Some(id) = todo.pop() {
        let Some(id) = id.filter(|i| seen.insert(*i)) else { continue };
        let Some(x) = dict(d, id) else { continue };
        for k in [&b"First"[..], b"Next"] { todo.push(x.get(k).and_then(Object::as_reference).ok()); }
        let title = x.get(b"Title").ok().and_then(|o| if let Object::String(b, _) = real(d, o) { masked(words, &said(b)) } else { None });
        if let (Some(t), Ok(x)) = (title, d.get_object_mut(id).and_then(Object::as_dict_mut)) { x.set("Title", string(&t)); }
    }
    Ok(())
}
/// The new file read again: is it black where it should be, are the letters gone, is nothing of the old pages in it?
fn proof(api: &Api, new: &[u8], black: &BTreeMap<usize, Vec<[f32; 4]>>, words: &[Vec<char>], secret: &HashSet<Vec<u8>>, n: usize) -> Res<Told> {
    let bad = |s: &str| Err(say!("消えたことを確かめられなかったので、保存していません（{s}）", "it could not be confirmed that everything is gone, nothing was saved ({s})"));
    let mut told = Told::default();
    let d = Document::load_mem(new).map_err(err)?;
    if d.get_pages().len() != n { return bad("pages"); }
    for (id, o) in &d.objects {
        if o.as_stream().is_ok_and(|s| secret.contains(&s.content)) { return bad("contents"); }
        // the letters of the file's own machinery (fonts, their names) do not count
        if o.as_dict().is_ok_and(|x| is(x, b"Type", b"Font") || is(x, b"Type", b"FontDescriptor")) || d.trailer.get(b"Root").and_then(Object::as_reference).is_ok_and(|r| r == *id) && words.is_empty() { continue; }
        let mut hit = false;
        strings(o, &mut |b| hit |= holds(words, &said(b)));
        told.other += usize::from(hit);
    }
    drop(d);
    let doc = match Doc::of_bytes(api, new.to_vec()) { Ok(d) => d, Err(_) => return bad("PDFium") };
    for (p, l) in black {
        let z = doc.size(*p);
        let k = 1400. / z.0.max(z.1);
        let (w, h) = (((z.0 * k) as usize).max(1), ((z.1 * k) as usize).max(1));
        let Some(q) = doc.draw(*p, w, h, &[]) else { return bad("draw") };
        for b in l {
            // without its rim, where the black meets the page
            let [x0, y0, x1, y1] = pixels(b, w, h, -1.5);
            for y in y0..y1.max(y0) { for v in &q.px[y * w + x0..y * w + x1.max(x0)] { if [16, 8, 0].iter().any(|s| v >> s & 255 > 60) { return bad("black"); } } }
        }
        let t = doc.text(*p);
        if t.chars.iter().zip(&t.boxes).any(|(c, r)| !c.is_whitespace() && !c.is_control() && r[2] > r[0] && l.iter().any(|b| { let (x, y) = ((r[0] + r[2]) / 2., (r[1] + r[3]) / 2.); x > b[0] && x < b[2] && y > b[1] && y < b[3] })) { return bad("letters"); }
    }
    if !words.is_empty() { for p in 0..n { if holds(words, &doc.text(p).chars.iter().collect::<String>()) { told.same.push(p); } } }
    Ok(told)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn boxof(v: [i64; 4]) -> Object { Object::Array(v.iter().map(|x| (*x).into()).collect()) }
    /// Page 1: words, one of them secret, in the contents, a group, a note, a field, a mark nearby, and all around the page.
    /// Page 2: the same word again. Pages 3 and 4: the halves of one picture. Page 5: a scan with invisible words beside it.
    fn sample(turn: i64) -> Vec<u8> {
        let mut d = Document::with_version("1.7");
        let tree = d.new_object_id();
        let font = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
        let group = d.add_object(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => boxof([0, 0, 600, 600]), "Resources" => dictionary! { "Font" => dictionary! { "F" => font } } }, b"BT /F 20 Tf 100 200 Td (inside SECRETWORD group) Tj ET".to_vec()));
        let px: Vec<u8> = (0..200 * 100).map(|i| if (i % 200) / 10 % 2 == 0 { 30 } else { 220 }).collect();
        let img = d.add_object(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 200, "Height" => 100, "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8 }, px));
        let res = dictionary! { "Font" => dictionary! { "F" => font }, "XObject" => dictionary! { "G" => group, "I" => img } };
        let page = |d: &mut Document, s: &str, area: [i64; 4]| { let c = d.add_object(Stream::new(dictionary! {}, s.as_bytes().to_vec())); d.add_object(dictionary! { "Type" => "Page", "Parent" => tree, "MediaBox" => boxof(area), "Rotate" => turn, "Contents" => c, "Resources" => res.clone() }) };
        let l = [page(&mut d, "BT /F 20 Tf 100 400 Td (keepone ) Tj /Span << /ActualText (SECRETWORD) >> BDC (SECRETWORD) Tj EMC ( keeptwo) Tj ET /G Do 1 0 0 rg 300 500 40 40 re f 1 1 1 rg BT /F 9 Tf 100 100 Td (WHITEWORD) Tj ET", [50, 60, 650, 660]),
            page(&mut d, "BT /F 20 Tf 100 400 Td (again SECRETWORD here) Tj ET", [50, 60, 650, 660]),
            page(&mut d, "q 400 0 0 200 0 0 cm /I Do Q", [0, 0, 200, 200]), page(&mut d, "q 400 0 0 200 -200 0 cm /I Do Q", [0, 0, 200, 200]),
            page(&mut d, "q 400 0 0 200 0 0 cm /I Do Q BT 3 Tr /F 20 Tf 50 100 Td (READBYMACHINE) Tj ET", [0, 0, 400, 200])];
        let note = |r: [i64; 4], s: &str| dictionary! { "Type" => "Annot", "Subtype" => "Square", "Rect" => boxof(r), "Contents" => Object::string_literal(s), "F" => 4 };
        let (n1, n2) = (d.add_object(note([190, 395, 330, 425], "SECRETWORD in a note")), d.add_object(note([500, 500, 560, 560], "far away")));
        let answer = { let mut x = note([10, 10, 20, 20], "answer SECRETWORD"); x.set("IRT", n1); d.add_object(x) };
        let w = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal("f"), "V" => Object::string_literal("SECRETWORD"), "Rect" => boxof([200, 402, 260, 412]) });
        d.get_object_mut(l[0]).unwrap().as_dict_mut().unwrap().set("Annots", vec![n1.into(), n2.into(), answer.into(), w.into()]);
        let mark = d.new_object_id();
        let outlines = d.add_object(dictionary! { "Type" => "Outlines", "First" => mark, "Last" => mark, "Count" => 1 });
        d.set_object(mark, dictionary! { "Title" => Object::string_literal("On SECRETWORD now"), "Parent" => outlines, "Dest" => vec![l[1].into(), "Fit".into()] });
        let file = d.add_object(Stream::new(dictionary! { "Type" => "EmbeddedFile" }, b"SECRETWORD in a file".to_vec()));
        let xmp = d.add_object(Stream::new(dictionary! { "Type" => "Metadata" }, b"<x>SECRETWORD</x>".to_vec()));
        d.set_object(tree, dictionary! { "Type" => "Pages", "Count" => 5, "Kids" => l.iter().map(|i| (*i).into()).collect::<Vec<Object>>() });
        let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree, "Outlines" => outlines, "Metadata" => xmp, "AcroForm" => dictionary! { "Fields" => vec![w.into()] },
            "StructTreeRoot" => dictionary! { "Type" => "StructTreeRoot", "K" => dictionary! { "S" => "P", "Alt" => Object::string_literal("SECRETWORD") } },
            "Names" => dictionary! { "EmbeddedFiles" => dictionary! { "Names" => vec![Object::string_literal("a.txt"), dictionary! { "Type" => "Filespec", "EF" => dictionary! { "F" => file } }.into()] } } });
        // an old version of page 1, pointed at by a name only
        let mut old = d.get_dictionary(l[0]).unwrap().clone();
        old.remove(b"Parent");
        let old = d.add_object(old);
        if let Ok(n) = d.get_object_mut(root).unwrap().as_dict_mut().unwrap().get_mut(b"Names").and_then(Object::as_dict_mut) { n.set("Dests", dictionary! { "Names" => vec![Object::string_literal("x"), vec![old.into(), "Fit".into()].into()] }); }
        let info = d.add_object(dictionary! { "Title" => Object::string_literal("SECRETWORD") });
        d.trailer.set("Root", root);
        d.trailer.set("Info", info);
        let mut b = vec![];
        d.save_to(&mut b).unwrap();
        b
    }
    fn words(doc: &Doc, p: usize) -> String { doc.text(p).chars.iter().collect() }
    fn count(b: &[u8], w: &str) -> usize {
        // everywhere: streams unpacked, strings, and the raw bytes
        let d = Document::load_mem(b).unwrap();
        let find = |b: &[u8]| b.windows(w.len()).filter(|x| *x == w.as_bytes()).count();
        d.objects.values().map(|o| { let mut n = 0; strings(o, &mut |s| n += usize::from(said(s).contains(w))); if let Ok(s) = o.as_stream() { n += find(&s.decompressed_content().unwrap_or_else(|_| s.content.clone())); } n }).sum()
    }
    #[test]
    fn nothing_is_left_under_the_black() {
        let _alone = crate::pdf::alone();
        let api = Api::here();
        for turn in [0, 90, 180, 270] {
            let b = sample(turn);
            let doc = Doc::of_bytes(&api, b.clone()).unwrap();
            let t = doc.text(0);
            let all: String = t.chars.iter().collect();
            let spots: Vec<Spot> = all.match_indices("SECRETWORD").map(|(i, _)| { let l = &t.boxes[i..i + 10]; (0, l.iter().fold([1f32, 1., 0., 0.], |r, b| [r[0].min(b[0]), r[1].min(b[1]), r[2].max(b[2]), r[3].max(b[3])])) }).collect();
            assert_eq!(spots.len(), 2, "{turn} {all}");
            let was = doc.size(0);
            drop(doc);
            let (new, told) = out(&api, b.clone(), &spots).unwrap();
            // page 2 has it once more; that is told, not changed
            assert_eq!(told, Told { same: vec![1], other: 0, made: 1 }, "{turn}");
            assert_eq!(count(&new, "SECRETWORD"), 1, "{turn}");
            let doc = Doc::of_bytes(&api, new.clone()).unwrap();
            let s = words(&doc, 0);
            // PDFium puts single letters that stand on their heads in the order they are seen
            assert!((turn == 180 || ["keepone", "keeptwo", "inside", "group"].iter().all(|w| s.contains(w))) && !s.contains("SECRET") && !s.contains("WHITE"), "{turn} {s:?}");
            assert_eq!(doc.size(0), was);
            if turn == 180 { continue; }
            // the letters that stayed lie where they were
            let (i, j) = (all.find("keeptwo").unwrap(), s.find("keeptwo").unwrap());
            let (x, y) = (t.boxes[i], doc.text(0).boxes[j]);
            assert!((0..4).all(|k| (x[k] - y[k]).abs() < 0.004), "{turn} {x:?} {y:?}");
            // and look the same outside the black
            let (p, q) = (Doc::of_bytes(&api, b).unwrap().draw(0, 600, 600, &[]).unwrap(), doc.draw(0, 600, 600, &[]).unwrap());
            let near = |i: usize| { let (x, y) = ((i % 600) as f32 / 600., (i / 600) as f32 / 600.); spots.iter().any(|s| x > s.1[0] - 0.01 && x < s.1[2] + 0.01 && y > s.1[1] - 0.01 && y < s.1[3] + 0.01) };
            let odd = (0..360_000).filter(|i| !near(*i) && [16, 8, 0].iter().any(|s| (p.px[*i] >> s & 255).abs_diff(q.px[*i] >> s & 255) > 100)).count();
            println!("{turn}: {odd} dots are otherwise");
            assert!(odd < if cfg!(target_os = "macos") { 400 } else { 200 }, "{turn} {odd}");      // the letters are not in the file: a Mac has others
            assert_eq!(doc.text(0).notes.len(), 1, "{turn}");
            drop(doc);
            // once more on the page made here: its letters are still known
            let (new, _) = out(&api, new, &[(0, x)]).unwrap();
            let s = words(&Doc::of_bytes(&api, new).unwrap(), 0);
            assert!(s.contains("keepone") && !s.contains("keeptwo"), "{turn} {s:?}");
        }
        // half of a spread: the other page has the whole picture and is made anew, too
        let (new, told) = out(&api, sample(0), &[(2, [0.2, 0.2, 0.6, 0.6])]).unwrap();
        assert_eq!((told.made, told.same.len()), (2, 0));
        let doc = Doc::of_bytes(&api, new).unwrap();
        assert!(words(&doc, 0).contains("SECRETWORD"));
        // page 1 names the picture without drawing it, page 5 draws all of it: that is not hidden there
        drop(doc);
        let (new, _) = out(&api, sample(0), &[(4, [0.5, 0.5, 0.6, 0.6])]).unwrap();
        assert!(!words(&Doc::of_bytes(&api, new).unwrap(), 4).contains("READ"));
    }
    /// BLACK=file.pdf: a place on every page of it; how long that takes, and the file beside it.
    #[test]
    #[ignore]
    fn how_long() {
        let f = std::env::var("BLACK").unwrap();
        let _alone = crate::pdf::alone();
        let api = Api::here();
        let b = std::fs::read(&f).unwrap();
        let n = Document::load_mem(&b).unwrap().get_pages().len();
        let (t, was) = (std::time::Instant::now(), b.len());
        let (new, told) = out(&api, b, &(0..n).map(|p| (p, [0.3, 0.3, 0.5, 0.35])).collect::<Vec<_>>()).unwrap();
        println!("{n} pages, {:.0} ms, {was} -> {} bytes, {told:?}", t.elapsed().as_secs_f64() * 1000., new.len());
        std::fs::write(f.replace(".pdf", "-black.pdf"), new).unwrap();
    }
    /// BLACKS=a file with paths: a word on the first page with words goes from each; what else changes?
    #[test]
    #[ignore]
    fn many() {
        let _alone = crate::pdf::alone();
        let api = Api::here();
        let (mut good, mut dull) = (0, 0);
        for f in std::fs::read_to_string(std::env::var("BLACKS").unwrap()).unwrap().lines() {
            let one = || -> Result<Option<String>, String> {
                let b = std::fs::read(f).map_err(err)?;
                let doc = Doc::of_bytes(&api, b.clone()).map_err(|_| "open")?;
                let n = unsafe { (api.FPDF_GetPageCount)(doc.doc) } as usize;
                for p in 0..n.min(6) {
                    let t = doc.text(p);
                    let l: Vec<char> = t.chars.clone();
                    // a word of five letters or more, on one line
                    let Some(i) = (0..l.len().saturating_sub(5)).find(|i| l[*i..i + 5].iter().all(|c| c.is_alphabetic()) && (t.boxes[*i][1] - t.boxes[i + 4][1]).abs() < 0.004 && t.boxes[*i][0] > 0.01 && t.boxes[i + 4][2] < 0.99 && t.boxes[*i][1] > 0.01 && t.boxes[i + 4][3] < 0.99 && t.boxes[i + 4][2] - t.boxes[*i][0] > 0.01) else { continue };
                    let r = t.boxes[i..i + 5].iter().fold([1f32, 1., 0., 0.], |r, b| [r[0].min(b[0]), r[1].min(b[1]), r[2].max(b[2]), r[3].max(b[3])]);
                    let z = doc.size(p);
                    let k = 700. / z.0.max(z.1);
                    let (w, h) = (((z.0 * k) as usize).max(1), ((z.1 * k) as usize).max(1));
                    let was = doc.draw(p, w, h, &[]).ok_or("draw")?;
                    let b = if crate::marks::whole_file(&b) { b } else { doc.copy().ok_or("copy")? };
                    let (new, told) = out(&api, b, &[(p, r)])?;
                    if let Ok(d) = std::env::var("BLACK_TO") { std::fs::write(format!("{d}/{}-{}.pdf", std::path::Path::new(f).file_stem().unwrap().to_string_lossy(), p + 1), &new).unwrap(); }
                    let doc = Doc::of_bytes(&api, new).map_err(|_| "open again")?;
                    let now = doc.draw(p, w, h, &[]).ok_or("draw again")?;
                    let near = |i: usize| { let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32); x > r[0] - 0.01 && x < r[2] + 0.01 && y > r[1] - 0.01 && y < r[3] + 0.01 };
                    let odd = (0..w * h).filter(|i| !near(*i) && [16, 8, 0].iter().any(|s| (was.px[*i] >> s & 255).abs_diff(now.px[*i] >> s & 255) > 110)).count();
                    let count = |l: &[char]| l.iter().filter(|c| c.is_alphanumeric()).count();
                    let (a, b) = (count(&l), count(&doc.text(p).chars));
                    if odd * 1000 > w * h * 4 { return Ok(Some(format!("looks different: {odd} of {}", w * h))); }
                    if b > a || (a - b) * 100 > a * 3 + 1500 { return Ok(Some(format!("letters {a} -> {b}"))); }
                    if told.made > 1 { return Ok(Some(format!("made {}", told.made))); }
                    return Ok(Some(String::new()));
                }
                Ok(None)
            };
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(one)) { Ok(Ok(Some(s))) if s.is_empty() => good += 1, Ok(Ok(None)) => dull += 1, Ok(Ok(Some(s))) => println!("~ {s}: {f}"), Ok(Err(e)) => println!("! {e}: {f}"), Err(_) => println!("PANIC {f}") }
        }
        println!("{good} good, {dull} without words");
    }
}
