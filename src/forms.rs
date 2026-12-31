//! Forms: the fields of a PDF (AcroForm) are found by lopdf, filled in here, and written with an appearance of their own
//! (the letters' outlines, as marks.rs does for texts), so that they look the same in every program.
use super::*;
use crate::area::{lines as broken, Area};
use crate::marks::{anew as own, err, words as written, Change, Sight};
use crate::tidy::real;
use lopdf::{dictionary, Dictionary, Document, IncrementalDocument, Object, ObjectId, Stream};
use std::fmt::Write;

#[derive(Clone, PartialEq, Debug)]
pub enum Kind { Text { lines: bool, comb: usize, most: usize, hidden: bool }, Check { on: String }, Radio { on: String }, Choice { list: Vec<(String, String)>, free: bool } }
impl Kind {
    /// What is seen of a value: the words of a choice, stars for a password.
    fn said(&self, v: &str) -> String { match self { Kind::Choice { list, .. } => list.iter().find(|o| o.0 == v).map_or(v, |o| &o.1).into(), Kind::Text { hidden: true, .. } => "*".repeat(v.chars().count()), _ => v.into() } }
}
/// A field's place on a page. id: the widget, of: what holds its value (itself, or a parent of several).
#[derive(Clone, Debug)]
pub struct Blank { pub page: usize, pub at: [f32; 4], pub kind: Kind, pub value: String, id: ObjectId, of: ObjectId, size: f32, align: u8, back: Option<u32>, rim: Option<(u32, f32)> }

/// A key of the field, or of those above it.
fn above<'a>(d: &'a Document, mut x: &'a Dictionary, k: &[u8]) -> Option<&'a Object> {
    for _ in 0..32 { if let Ok(o) = x.get(k) { return Some(real(d, o)); } x = real(d, x.get(b"Parent").ok()?).as_dict().ok()?; }
    None
}
fn words(o: &Object) -> String {
    match o {
        Object::String(b, _) => if b.starts_with(&[0xfe, 0xff]) { String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()) } else if let Some(b) = b.strip_prefix(&[0xef, 0xbb, 0xbf]) { String::from_utf8_lossy(b).into_owned() } else { b.iter().map(|c| *c as char).collect() },
        Object::Name(n) => String::from_utf8_lossy(n).into_owned(),
        _ => String::new(),
    }
}
fn sight(d: &IncrementalDocument, page: ObjectId) -> Option<(Sight, (f32, f32))> { let (w, h) = Sight::shown(d, page).ok()?; Some((Sight::of(d, page, &Change { page: 0, w, h, remove: vec![], say: vec![], add: vec![], pics: Default::default() }).ok()?, (w, h))) }

pub fn find(bytes: &[u8]) -> Option<Vec<Blank>> {
    let doc = Document::load_mem(bytes).ok()?;
    if doc.trailer.has(b"Encrypt") || doc.encryption_state.is_some() { return None; }
    let form = doc.catalog().ok()?.get(b"AcroForm").ok().and_then(|o| real(&doc, o).as_dict().ok())?.clone();
    let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
    let inc = IncrementalDocument::create_from(vec![], doc);
    let d = inc.get_prev_documents();
    let mut out = vec![];
    for (page, pid) in pages.iter().enumerate() {
        let Some(l) = d.get_dictionary(*pid).ok().and_then(|p| p.get(b"Annots").ok()).and_then(|o| real(d, o).as_array().ok()) else { continue };
        if l.is_empty() { continue; }
        let Some((see, _)) = sight(&inc, *pid) else { continue };
        for o in l {
            let Ok(id) = o.as_reference() else { continue };
            let Ok(w) = d.get_dictionary(id) else { continue };
            if !w.get(b"Subtype").and_then(Object::as_name).is_ok_and(|n| n == b"Widget") { continue; }
            // hidden, or not to be changed
            let flag = w.get(b"F").ok().and_then(|o| real(d, o).as_i64().ok()).unwrap_or(0);
            let ff = above(d, w, b"Ff").and_then(|o| o.as_i64().ok()).unwrap_or(0);
            if flag & 2 != 0 || ff & 1 != 0 { continue; }
            let r: Vec<f32> = w.get(b"Rect").ok().and_then(|o| real(d, o).as_array().ok()).map(|a| a.iter().filter_map(|o| real(d, o).as_float().ok()).collect()).unwrap_or_default();
            let [a, b, c, e] = r[..] else { continue };
            let (p, q) = (see.back(a, b), see.back(c, e));
            let at = [p.0.min(q.0), p.1.min(q.1), (p.0 - q.0).abs(), (p.1 - q.1).abs()];
            if at[2] < 2. || at[3] < 2. { continue; }
            // the value is the field's; a widget without a name of its own is one of several of its parent
            let of = if w.has(b"T") { id } else { w.get(b"Parent").and_then(Object::as_reference).unwrap_or(id) };
            let bit = |n: u32| ff >> (n - 1) & 1 == 1;
            let kind = match above(d, w, b"FT").and_then(|o| o.as_name().ok()) {
                Some(b"Tx") => { let most = above(d, w, b"MaxLen").and_then(|o| o.as_i64().ok()).unwrap_or(0).max(0) as usize; Kind::Text { lines: bit(13), comb: if bit(25) { most } else { 0 }, most, hidden: bit(14) } }
                Some(b"Btn") if !bit(17) => {
                    let on = w.get(b"AP").ok().and_then(|o| real(d, o).as_dict().ok()).and_then(|a| a.get(b"N").ok()).and_then(|o| real(d, o).as_dict().ok()).and_then(|n| n.iter().map(|(k, _)| k).find(|k| k.as_slice() != b"Off").map(|k| String::from_utf8_lossy(k).into_owned()));
                    let Some(on) = on else { continue };
                    if bit(16) { Kind::Radio { on } } else { Kind::Check { on } }
                }
                Some(b"Ch") if !bit(22) => Kind::Choice { free: bit(18) && bit(19), list: above(d, w, b"Opt").and_then(|o| o.as_array().ok()).map(|a| a.iter().map(|o| match real(d, o) { Object::Array(p) if p.len() == 2 => (words(real(d, &p[0])), words(real(d, &p[1]))), o => (words(o), words(o)) }).collect()).unwrap_or_default() },
                _ => continue,
            };
            let value = match &kind {
                Kind::Check { .. } | Kind::Radio { .. } => w.get(b"AS").ok().map(|o| words(real(d, o))).unwrap_or_default(),
                _ => above(d, w, b"V").map(|o| words(match o { Object::Array(a) if !a.is_empty() => real(d, &a[0]), o => o })).unwrap_or_default().replace("\r\n", "\n").replace('\r', "\n"),
            };
            // "/Helv 12 Tf 0 g": the size, 0 for one that fits
            let da = above(d, w, b"DA").or(form.get(b"DA").ok()).map(words).unwrap_or_default();
            let t: Vec<&str> = da.split_whitespace().collect();
            let size = t.iter().position(|x| *x == "Tf").and_then(|i| t.get(i.wrapping_sub(1))).and_then(|v| v.parse().ok()).unwrap_or(0f32).abs();
            let align = above(d, w, b"Q").or(form.get(b"Q").ok()).and_then(|o| o.as_i64().ok()).unwrap_or(0).clamp(0, 2) as u8;
            let paint = |k: &[u8]| w.get(b"MK").ok().and_then(|o| real(d, o).as_dict().ok()).and_then(|m| m.get(k).ok()).and_then(|o| real(d, o).as_array().ok()).and_then(|a| { let v: Vec<f32> = a.iter().filter_map(|o| real(d, o).as_float().ok()).collect(); let f = |x: f32| (x.clamp(0., 1.) * 255.).round() as u32; match v[..] { [g] => Some(f(g) * 0x01_0101), [r, g, b] => Some(f(r) << 16 | f(g) << 8 | f(b)), _ => None } });
            let thick = w.get(b"BS").ok().and_then(|o| real(d, o).as_dict().ok()).and_then(|b| b.get(b"W").ok()).and_then(|o| real(d, o).as_float().ok()).unwrap_or(1.).clamp(0., 10.);
            let (back, rim) = (paint(b"BG"), paint(b"BC").filter(|_| thick > 0.).map(|c| (c, thick)));
            out.push(Blank { page, at, kind, value, id, of, size, align, back, rim });
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The words in a box: size, and for each line its letters, from where on.
fn laid(f: &Blank, s: &str, step: &dyn Fn(char) -> f32) -> (f32, Vec<(f32, f32, String)>) {
    let [x, y, w, h] = f.at;
    let pad = 2f32;
    let Kind::Text { lines, comb, .. } = f.kind else {
        let size = if f.size > 0. { f.size } else { (h * 0.65).clamp(4., 12.) };
        return (size, vec![(x + pad, y + (h + size * 0.72) / 2., s.to_string())]);
    };
    let one = |size: f32| s.chars().map(step).sum::<f32>() * size;
    if comb > 1 {
        let size = if f.size > 0. { f.size } else { (h * 0.7).min(w / comb as f32 * 1.1) };
        let cell = w / comb as f32;
        return (size, s.chars().enumerate().map(|(i, c)| (x + cell * i as f32 + (cell - step(c) * size) / 2., y + (h + size * 0.72) / 2., c.to_string())).collect());
    }
    if !lines {
        let mut size = if f.size > 0. { f.size } else { (h * 0.65).clamp(4., 14.) };
        // what does not fit is written smaller, not cut off
        let long = one(size);
        if long > w - 2. * pad { size = (size * (w - 2. * pad) / long).max(3.); }
        let left = match f.align { 1 => (w - one(size)) / 2., 2 => w - pad - one(size), _ => pad };
        return (size, vec![(x + left, y + (h + size * 0.72) / 2., s.to_string())]);
    }
    let t: Vec<char> = s.chars().collect();
    let mut size = if f.size > 0. { f.size } else { 11. };
    loop {
        let l = broken(&t, (w - 2. * pad) / size, step);
        if l.len() as f32 * size * 1.25 <= h || size <= 5. {
            return (size, l.into_iter().enumerate().map(|(i, (a, b))| { let s: String = t[a..b].iter().collect(); let long = s.chars().map(step).sum::<f32>() * size; (x + match f.align { 1 => (w - long) / 2., 2 => w - pad - long, _ => pad }, y + pad + size * (0.95 + 1.25 * i as f32), s) }).collect());
        }
        size *= 0.94;
    }
}

/// The file with the values put in: as an update when nothing was in a field before, else written anew (what was there is
/// not to stay in the file).
pub fn fill(bytes: Vec<u8>, l: &[(Blank, String)], font: &[u8]) -> Result<Vec<u8>, String> {
    let doc = Document::load_mem(&bytes).map_err(err)?;
    let face = ttf_parser::Face::parse(font, 0).map_err(err)?;
    let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
    let cat = doc.trailer.get(b"Root").and_then(Object::as_reference).map_err(err)?;
    let anew = l.iter().any(|(f, _)| !f.value.is_empty() && matches!(f.kind, Kind::Text { .. } | Kind::Choice { .. })) || !marks::sound(&bytes, &doc);
    let mut d = IncrementalDocument::create_from(bytes, doc);
    let step = |c: char| face.glyph_index(c).and_then(|g| face.glyph_hor_advance(g)).map_or(1., |a| f32::from(a) / f32::from(face.units_per_em()));
    for (f, v) in l {
        let page = *pages.get(f.page).ok_or("changed")?;
        match &f.kind {
            Kind::Check { on } | Kind::Radio { on } => {
                let yes = v == on;
                let name = |s: &str| Object::Name(s.as_bytes().to_vec());
                own(&mut d, f.id)?.set("AS", name(if yes { on } else { "Off" }));
                // of several with one value: the one that is on has set it
                let x = own(&mut d, f.of)?;
                if yes { x.set("V", name(on)); } else if x.get(b"V").and_then(Object::as_name).is_ok_and(|n| n == on.as_bytes()) { x.set("V", name("Off")); }
            }
            _ => {
                let label = f.kind.said(v);
                let (see, (_, h)) = sight(&d, page).ok_or("page")?;
                let mut s = String::new();
                let g = |c: u32| [16, 8, 0].map(|s| format!("{:.3}", (c >> s & 255) as f32 / 255.)).join(" ");
                if let Some(c) = f.back { let _ = writeln!(s, "{} rg {:.2} {:.2} {:.2} {:.2} re f", g(c), f.at[0], h - f.at[1] - f.at[3], f.at[2], f.at[3]); }
                if let Some((c, t)) = f.rim { let _ = writeln!(s, "{} RG {t:.2} w {:.2} {:.2} {:.2} {:.2} re S", g(c), f.at[0] + t / 2., h - f.at[1] - f.at[3] + t / 2., f.at[2] - t, f.at[3] - t); }
                let _ = writeln!(s, "/Tx BMC q {:.2} {:.2} {:.2} {:.2} re W n 0 g", f.at[0], h - f.at[1] - f.at[3], f.at[2], f.at[3]);
                let (size, lines) = laid(f, &label, &step);
                for (x, y, t) in lines { marks::outline(&mut s, &t, x, h - y, size, &face)?; }
                s.push_str("Q EMC\n");
                let mut look = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "Matrix" => marks::nums(&see.m), "Resources" => Dictionary::new(), "BBox" => marks::nums(&[f.at[0], h - f.at[1] - f.at[3], f.at[0] + f.at[2], h - f.at[1]]) }, s.into_bytes());
                let _ = look.compress();
                let look = d.new_document.add_object(look);
                own(&mut d, f.id)?.set("AP", dictionary! { "N" => look });
                let x = own(&mut d, f.of)?;
                x.set("V", written(&v.replace('\n', "\r")));
                x.remove(b"I");
                x.remove(b"RV");
            }
        }
    }
    // the appearances are there; and a form in XML beside this one would hide what was written
    let was = d.get_prev_documents().get_dictionary(cat).map_err(err)?.get(b"AcroForm").map_err(err)?.clone();
    let fix = |x: &mut Dictionary| { x.remove(b"XFA"); x.set("NeedAppearances", false); };
    match was {
        Object::Reference(id) => fix(own(&mut d, id)?),
        Object::Dictionary(mut x) => { fix(&mut x); own(&mut d, cat)?.set("AcroForm", x); }
        _ => return Err("form".into()),
    }
    if anew { return marks::whole(d); }
    let mut out = vec![];
    d.save_to(&mut out).map_err(err)?;
    Ok(out)
}

/// The fields of the document looked at, and what was put into them.
#[derive(Default)]
pub struct Forms { coming: Option<std::thread::JoinHandle<Option<Vec<Blank>>>>, pub list: Vec<Blank>, new: HashMap<usize, String>, focus: Option<usize>, area: Area, rows: Vec<(usize, usize)>, menu: Option<usize>, saved: HashMap<usize, Vec<(Blank, String)>>, back: Vec<(usize, String)> }
impl Forms {
    pub fn dirty(&self) -> bool { !self.new.is_empty() }
    pub fn typing(&self) -> bool { self.focus.is_some() }
    pub fn area(&mut self) -> Option<&mut Area> { self.focus.is_some().then_some(&mut self.area) }
    pub fn changed(&self) -> Vec<(Blank, String)> { let mut l: Vec<_> = self.new.iter().map(|(i, v)| (*i, self.list[*i].clone(), v.clone())).collect(); l.sort_by_key(|x| (!matches!(x.1.kind, Kind::Radio { .. }) || x.2 == "Off", x.0)); l.into_iter().rev().map(|x| (x.1, x.2)).collect() }
    /// stay: saved; the values are shown until each page is drawn with them.
    pub fn anew(&mut self, stay: bool) { let mut saved: HashMap<usize, Vec<(Blank, String)>> = HashMap::new(); if stay { for (f, v) in self.changed() { saved.entry(f.page).or_default().push((f, v)); } } *self = Forms { saved, ..Default::default() }; }
    pub fn arrived(&mut self, page: usize) { self.saved.remove(&page); }
    /// What was put in, the field being written in as well.
    pub fn values(&self) -> Vec<(usize, String)> {
        let mut m = self.new.clone();
        if let Some(i) = self.focus { let s = self.area.string(); if s != self.list[i].value { m.insert(i, s); } }
        let mut l: Vec<_> = m.into_iter().collect();
        l.sort();
        l
    }
    /// For when the fields are known.
    pub fn put_later(&mut self, l: Vec<(usize, String)>) { self.back = l; }
    fn value(&self, i: usize) -> &str { self.new.get(&i).unwrap_or(&self.list[i].value) }
}
impl App {
    /// The document has fields: they are looked for behind the first picture.
    pub fn form_begin(&mut self) { if let Some(p) = self.doc.as_ref().map(|d| d.path.clone()) { self.m.forms.coming = Some(std::thread::spawn(move || find(&std::fs::read(p).ok()?))); } }
    /// true: still coming
    pub fn form_come(&mut self) -> bool {
        if self.m.forms.coming.is_none() && !self.m.forms.list.is_empty() {
            for (i, v) in std::mem::take(&mut self.m.forms.back) { if i < self.m.forms.list.len() { self.put_value(i, v); } }
        }
        match &self.m.forms.coming { None => false, Some(h) if !h.is_finished() => true, _ => { let l = self.m.forms.coming.take().and_then(|h| h.join().ok()).flatten().unwrap_or_default(); self.m.forms.list = l; self.wake(); !self.m.forms.back.is_empty() && !self.m.forms.list.is_empty() } }
    }
    fn put_value(&mut self, i: usize, v: String) {
        let f = &mut self.m.forms;
        // the same field shown at several places has one value
        let same: Vec<usize> = (0..f.list.len()).filter(|&j| j == i || f.list[j].of == f.list[i].of && !matches!(f.list[j].kind, Kind::Radio { .. } | Kind::Check { .. })).collect();
        for j in same { if f.list[j].value == v { f.new.remove(&j); } else { f.new.insert(j, v.clone()); } }
        self.name_window();
        self.wake();
    }
    /// Done with the field that is written in.
    pub fn form_end(&mut self) {
        if self.m.forms.focus.is_some() { self.settle_words(); }
        self.m.forms.menu = None;
        let Some(i) = self.m.forms.focus.take() else { return };
        let s = self.m.forms.area.string();
        self.m.caret = None;
        self.put_value(i, s);
        self.field();
    }
    pub fn form_press(&mut self, i: usize) {
        if self.m.forms.focus == Some(i) { return; }
        let open = self.m.forms.menu;
        self.form_end();
        let Some(f) = self.m.forms.list.get(i).cloned() else { return };
        match &f.kind {
            Kind::Text { .. } => { let mut a = Area::of(self.m.forms.value(i)); a.all = !a.text.is_empty(); (self.m.forms.area, self.m.forms.focus) = (a, Some(i)); self.field(); }
            Kind::Check { on } => { let v = if self.m.forms.value(i) == on { "Off" } else { on }.to_string(); self.put_value(i, v); }
            Kind::Radio { on } => {
                let l: Vec<usize> = (0..self.m.forms.list.len()).filter(|&j| self.m.forms.list[j].of == f.of && j != i).collect();
                for j in l { if self.m.forms.value(j) != "Off" { self.put_value(j, "Off".into()); } }
                self.put_value(i, on.clone());
            }
            Kind::Choice { .. } => self.m.forms.menu = (open != Some(i)).then_some(i),
        }
        self.wake();
    }
    pub fn form_option(&mut self, k: usize) { if let Some(i) = self.m.forms.menu.take() { if let Kind::Choice { list, .. } = &self.m.forms.list[i].kind { let v = if k == 0 { String::new() } else { list[k - 1].0.clone() }; self.put_value(i, v); } } }
    /// true: the key was for a field
    pub fn form_key(&mut self, key: &Key, text: Option<&str>, shift: bool) -> bool {
        if self.m.forms.menu.is_some() && *key == Key::Named(NamedKey::Escape) { self.m.forms.menu = None; self.wake(); return true; }
        let Some(i) = self.m.forms.focus else { return false };
        let Kind::Text { lines, most, .. } = self.m.forms.list[i].kind else { return false };
        match key {
            Key::Named(NamedKey::Escape) => { self.form_end(); return true; }
            Key::Named(NamedKey::Tab) => { self.form_next(i, shift); return true; }
            Key::Named(NamedKey::Enter) if !lines => { self.form_next(i, shift); return true; }
            _ => {}
        }
        let rows = self.m.forms.rows.clone();
        self.m.forms.area.key(key, text, &rows);
        self.form_trim(most);
        self.wake();
        true
    }
    pub fn form_trim(&mut self, most: usize) { let a = &mut self.m.forms.area; if most > 0 && a.text.len() > most { a.text.truncate(most); a.caret = a.caret.min(most); } }
    pub fn form_limit(&self) -> usize { self.m.forms.focus.and_then(|i| if let Kind::Text { most, .. } = self.m.forms.list[i].kind { Some(most) } else { None }).unwrap_or(0) }
    /// The next field to write in, as they stand on the pages.
    fn form_next(&mut self, i: usize, back: bool) {
        self.form_end();
        let l = &self.m.forms.list;
        let mut o: Vec<usize> = (0..l.len()).filter(|&j| matches!(l[j].kind, Kind::Text { .. })).collect();
        o.sort_by(|&a, &b| { let k = |j: usize| (l[j].page, (l[j].at[1] / 8.) as i32); k(a).cmp(&k(b)).then(l[a].at[0].total_cmp(&l[b].at[0])) });
        let at = o.iter().position(|j| *j == i).unwrap_or(0);
        let Some(&j) = (if back { at.checked_sub(1).and_then(|k| o.get(k)) } else { o.get(at + 1) }) else { return };
        let (page, y) = (l[j].page, l[j].at[1]);
        self.form_press(j);
        // into sight
        let ((_, top, _, h), r) = (self.view(), self.sheet(page));
        let at = f64::from(r.y) + f64::from(y / self.points(page).1) * f64::from(r.h) - top;
        if at < 20. || at > h - 60. { self.y += at - h / 3.; self.to = None; self.hold(); }
    }
    /// Fields and what is in them, over a page.
    pub fn draw_forms(&mut self, c: &mut Canvas, page: usize, r: Rect) {
        let k = r.w as f32 / self.points(page).0;
        let show = |v: f32, o: i32| o + (v * k).round() as i32;
        let live = !self.draws() && self.p.is_none() && self.e.is_none();
        let main = if self.dark { DARK.main } else { LIGHT.main };
        let n = self.m.forms.list.len();
        let mut l: Vec<(Option<usize>, Blank, Option<String>)> = self.m.forms.saved.get(&page).into_iter().flatten().map(|(f, v)| (None, f.clone(), Some(v.clone()))).collect();
        l.extend((0..n).filter(|&i| self.m.forms.list[i].page == page).map(|i| (Some(i), self.m.forms.list[i].clone(), self.m.forms.new.get(&i).cloned())));
        for (i, f, new) in l {
            let b = Rect::new(show(f.at[0], r.x), show(f.at[1], r.y), (f.at[2] * k).round() as i32, (f.at[3] * k).round() as i32);
            let on = i.is_some() && i == self.m.forms.focus;
            let v = if on { None } else { new };
            if on || v.is_some() {
                let small = b.w.min(b.h);
                // a box or ring that is there stays
                let e = match f.kind { Kind::Check { .. } | Kind::Radio { .. } => small / 7, _ => f.rim.map_or(0, |r| (r.1 * k).ceil() as i32).max((small > 8).into()) };
                if matches!(f.kind, Kind::Radio { .. }) { c.line(&[(b.x as f32 + b.w as f32 / 2., b.y as f32 + b.h as f32 / 2.)], (small - 2 * e) as f32, f.back.unwrap_or(0xffffff), false); }
                else { c.fill(Rect::new(b.x + e, b.y + e, b.w - 2 * e, b.h - 2 * e), f.back.unwrap_or(0xffffff)); }
            }
            if live && i.is_some() && !on { c.marker(b, 0xdfeaff); }
            match &f.kind {
                Kind::Check { on: name } | Kind::Radio { on: name } => if v.as_deref() == Some(name) {
                    let (x, y, z) = (b.x as f32 + b.w as f32 / 2., b.y as f32 + b.h as f32 / 2., b.w.min(b.h) as f32);
                    if matches!(f.kind, Kind::Radio { .. }) { c.line(&[(x, y)], z * 0.5, 0x101010, false); } else { let p = [(x - z * 0.28, y), (x - z * 0.08, y + z * 0.22), (x + z * 0.3, y - z * 0.26)]; c.line(&p[..2], z * 0.12, 0x101010, false); c.line(&p[1..], z * 0.12, 0x101010, false); }
                },
                _ if on => {
                    let a = self.m.forms.area.clone();
                    let (t, caret) = a.shown();
                    let hidden = matches!(f.kind, Kind::Text { hidden: true, .. });
                    let t: Vec<char> = if hidden { vec!['*'; t.len()] } else { t };
                    let s: String = t.iter().collect();
                    let font = &self.m.font;
                    let (size, lines) = laid(&f, &s, &|c| font.step(c));
                    let z = size * k;
                    // rows for the keys up and down; the caret after the letters before it
                    let multi = matches!(f.kind, Kind::Text { lines: true, .. });
                    let rows = if multi { broken(&t, (f.at[2] - 4.) / size, |c| font.step(c)) } else { vec![(0, t.len())] };
                    let comb = if let Kind::Text { comb, .. } = f.kind { comb > 1 } else { false };
                    let (row, from) = if comb { (caret.min(lines.len().saturating_sub(1)), caret.min(lines.len().saturating_sub(1))) } else { let w = rows.iter().rposition(|r| r.0 <= caret).unwrap_or(0); (w, rows[w].0) };
                    let (x, y) = lines.get(row).map_or((f.at[0] + 2., f.at[1] + (f.at[3] + size * 0.72) / 2.), |l| (l.0, l.1));
                    let gone: f32 = t[from..caret.max(from)].iter().map(|c| font.step(*c)).sum::<f32>() * size;
                    if a.all { for l in &lines { let w: f32 = l.2.chars().map(|c| font.step(c)).sum::<f32>() * z; c.fill(Rect::new(show(l.0, r.x), show(l.1, r.y) - (z * 0.95) as i32, w as i32, (z * 1.2) as i32), 0xb8d4f8); } }
                    for l in &lines { self.m.font.base(c, &l.2, r.x as f32 + l.0 * k, show(l.1, r.y), z, 0x101010); }
                    let at = Rect::new(show(x + gone, r.x), show(y, r.y) - (z * 0.95) as i32, (self.s.round() as i32).max(1), (z * 1.2) as i32);
                    c.fill(at, 0x101010);
                    c.frame(Rect::new(b.x - 1, b.y - 1, b.w + 2, b.h + 2), main, (1.5 * self.s).round() as i32);
                    self.m.caret = Some(at);
                    self.m.forms.rows = rows;
                }
                _ => if let Some(v) = &v {
                    let label = f.kind.said(v);
                    let font = &self.m.font;
                    let (size, lines) = laid(&f, &label, &|c| font.step(c));
                    for l in lines { self.m.font.base(c, &l.2, r.x as f32 + l.0 * k, show(l.1, r.y), size * k, 0x101010); }
                }
            }
            if let (true, Some(i)) = (live, i) {
                // only what is in sight: not under the bar
                let (x, y) = (b.x.max(c.clip.x), b.y.max(c.clip.y));
                let q = Rect::new(x, y, (b.x + b.w).min(c.clip.x + c.clip.w) - x, (b.y + b.h).min(c.clip.y + c.clip.h) - y);
                if q.w > 0 && q.h > 0 { self.buttons.push((q, Do::Blank(i))); }
            }
        }
    }
    /// The list of a field with choices.
    pub fn draw_menu(&mut self, c: &mut Canvas, k: &Colours) {
        let Some(i) = self.m.forms.menu else { return };
        let f = self.m.forms.list[i].clone();
        let Kind::Choice { list, .. } = &f.kind else { return };
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let r = self.sheet(f.page);
        let m = r.w as f32 / self.points(f.page).0;
        let z = 14. * s as f32;
        let most = ((self.size.1 / s / 30.) as usize).saturating_sub(5).max(4);
        let w = list.iter().take(most).map(|o| self.words.wide(&o.1, z) as i32).max().unwrap_or(0).max((f.at[2] * m) as i32 - px(24.)) + px(28.);
        let h = (list.len().min(most) as i32 + 1) * px(30.) + px(10.);
        let (x, y) = (r.x + (f.at[0] * m) as i32, r.y + ((f.at[1] + f.at[3]) * m) as i32 + 2);
        let b = Rect::new(x.min(self.size.0 as i32 - w - 4), if y + h > self.size.1 as i32 { (y - h - (f.at[3] * m) as i32 - 4).max(0) } else { y }, w, h);
        c.button(b, k.panel, k.line, px(6.));
        self.buttons.push((b, Do::List));
        let now = self.m.forms.value(i).to_string();
        for (n, (v, t)) in std::iter::once((String::new(), tr("（なし）").to_string())).chain(list.iter().take(most).cloned()).enumerate() {
            let q = Rect::new(b.x + px(4.), b.y + px(5.) + px(30.) * n as i32, b.w - px(8.), px(30.));
            if v == now || q.has(self.mouse.0, self.mouse.1) { c.button(q, if v == now { k.over } else { k.button }, k.line, px(4.)); }
            self.words.put(c, &t, (q.x + px(10.)) as f32, q.y + q.h / 2, z, if n == 0 { k.soft } else { k.text });
            self.buttons.push((q, Do::Option(n)));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A page with a text, a check box, two radio buttons and a list.
    pub fn form(turn: i64) -> Vec<u8> {
        let mut d = Document::with_version("1.7");
        let up = d.new_object_id();
        let mark = |d: &mut Document, s: &str| d.add_object(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 20.into(), 20.into()] }, s.as_bytes().to_vec()));
        let (yes, no) = (mark(&mut d, "0 0 0 rg 4 4 12 12 re f 0 0 20 20 re S"), mark(&mut d, "0 0 20 20 re S"));
        let rect = |x: i64, y: i64, w: i64, h: i64| Object::Array(vec![x.into(), y.into(), (x + w).into(), (y + h).into()]);
        let look = |on: &str| { let mut n = Dictionary::new(); n.set(on, yes); n.set("Off", no); dictionary! { "N" => n } };
        let name = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal("name"), "Rect" => rect(60, 300, 200, 22), "F" => 4, "DA" => Object::string_literal("/Helv 0 Tf 0 g") });
        let more = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "Ff" => 4096, "T" => Object::string_literal("more"), "V" => Object::string_literal("old secret"), "Rect" => rect(60, 180, 200, 80), "F" => 4, "DA" => Object::string_literal("/Helv 10 Tf 0 g") });
        let zip = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "Ff" => 1 << 24, "MaxLen" => 7, "T" => Object::string_literal("zip"), "Rect" => rect(300, 300, 140, 22), "F" => 4 });
        let check = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Btn", "T" => Object::string_literal("ok"), "Rect" => rect(300, 240, 20, 20), "F" => 4, "AS" => "Off", "AP" => look("Yes") });
        let group = d.new_object_id();
        let radio: Vec<ObjectId> = ["a", "b"].iter().enumerate().map(|(i, n)| d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "Parent" => group, "Rect" => rect(300 + 40 * i as i64, 200, 20, 20), "F" => 4, "AS" => if i == 0 { "a" } else { "Off" }, "AP" => look(n) })).collect();
        d.set_object(group, dictionary! { "FT" => "Btn", "Ff" => 1 << 15, "T" => Object::string_literal("which"), "V" => "a", "Kids" => radio.iter().map(|r| Object::from(*r)).collect::<Vec<_>>() });
        let list = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Ch", "Ff" => 1 << 17, "T" => Object::string_literal("city"), "Rect" => rect(300, 160, 140, 22), "F" => 4, "Opt" => vec![Object::Array(vec![Object::string_literal("t"), written("東京")]), Object::Array(vec![Object::string_literal("k"), written("京都")])] });
        let all: Vec<Object> = [name, more, zip, check, radio[0], radio[1], list].map(Object::from).to_vec();
        let page = d.add_object(dictionary! { "Type" => "Page", "Parent" => up, "MediaBox" => vec![0.into(), 0.into(), 500.into(), 400.into()], "Rotate" => turn, "Annots" => all });
        d.set_object(up, dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![page.into()] });
        let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => up, "AcroForm" => dictionary! { "Fields" => vec![name.into(), more.into(), zip.into(), check.into(), group.into(), list.into()], "XFA" => Object::string_literal("x"), "NeedAppearances" => true } });
        d.trailer.set("Root", root);
        let mut b = vec![];
        d.save_to(&mut b).unwrap();
        b
    }
    #[test]
    fn a_form_is_found_and_filled() {
        if let Some(f) = std::env::var_os("FORM_OUT") { std::fs::write(f, form(0)).unwrap(); }
        for turn in [0, 90] {
            let b = form(turn);
            let l = find(&b).unwrap();
            assert_eq!(l.len(), 7);
            if turn == 0 { assert_eq!(l[0].at, [60., 78., 200., 22.]); } else { assert_eq!(l[0].at, [300., 60., 22., 200.]); }
            assert_eq!((l[1].value.as_str(), l[4].value.as_str(), l[2].kind.clone()), ("old secret", "a", Kind::Text { lines: false, comb: 7, most: 7, hidden: false }));
            let v = [(l[0].clone(), "山田 太郎".to_string()), (l[1].clone(), "一行目\n二行目".into()), (l[3].clone(), "Yes".into()), (l[4].clone(), "Off".into()), (l[5].clone(), "b".into()), (l[6].clone(), "k".into())];
            let out = fill(b, &v, marking::NOTO).unwrap();
            let n: Vec<String> = find(&out).unwrap().into_iter().map(|f| f.value).collect();
            assert_eq!(n, ["山田 太郎", "一行目\n二行目", "", "Yes", "Off", "b", "k"]);
            // what was in a field before is gone from the file
            assert!(!out.windows(10).any(|w| w == b"old secret"));
            let d = Document::load_mem(&out).unwrap();
            let f = d.catalog().unwrap().get(b"AcroForm").unwrap().as_dict().unwrap();
            assert!(!f.has(b"XFA"));
        }
        assert!(find(&crate::press::picture(include_bytes!("../assets/icons/32x32.png"), 100.).unwrap()).is_none());
    }
    #[test]
    fn long_words_get_smaller() {
        let f = Blank { page: 0, at: [0., 0., 100., 20.], kind: Kind::Text { lines: false, comb: 0, most: 0, hidden: false }, value: String::new(), id: (1, 0), of: (1, 0), size: 12., align: 2, back: None, rim: None };
        let (z, l) = laid(&f, "あいうえおかきくけこさしすせそたちつてと", &|_| 1.);
        assert!((z - 4.8).abs() < 0.01 && (l[0].0 - 2.).abs() < 0.1);
        assert!((laid(&f, "あ", &|_| 1.).1[0].0 - 86.).abs() < 0.01);
    }
}
