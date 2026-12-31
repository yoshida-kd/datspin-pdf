//! Page editing: the pages as small pictures to move, turn, take out, and to add from other PDFs. A PDF is written only
//! when it is saved: PDFium puts the pages together (pdf.rs, build), tidy.rs does what
//! PDFium cannot: bookmarks, the pages' names, nothing left of removed pages.
use super::*;
use crate::pdf::Source;
use crate::press::{self, Numbers};
use std::collections::HashSet;

const CELL: f64 = 190.;
const TILE: f64 = 170.;
const TALL: f64 = 212.;
#[derive(Clone, Copy, PartialEq)]
struct Leaf { id: u64, src: usize, page: usize, turn: i32, cut: [f32; 4] }
struct From { name: String, path: PathBuf, sizes: Vec<(f32, f32)>, names: Vec<String>, marks: Vec<Mark> }
struct Hold { id: u64, x: f64, y: f64, moving: bool, to: usize }
pub struct Editing {
    list: Vec<Leaf>, clean: Vec<Leaf>, chosen: HashSet<u64>, last: Option<u64>, at: Option<u64>, past: Vec<Vec<Leaf>>, future: Vec<Vec<Leaf>>, count: u64,
    /// the PDFs that were added; a Leaf's src counts them from 1, 0 is the document
    from: Vec<From>, pub tiles: HashMap<(usize, usize), Pic>, y: f64, hold: Option<Hold>,
    pub panel: Option<Panel>, numbers: Option<Numbers>,
    /// pages made of pictures: files of ours, to be taken away
    ours: Vec<PathBuf>,
}
/// The edited order as it is kept: the PDFs added, then for each page its source, place, turns and what is cut off.
#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
pub struct Order { from: Vec<PathBuf>, names: Vec<String>, list: Vec<(usize, usize, i32, [f32; 4])>, numbers: Option<Numbers> }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Panel { Cut, Numbers, Lighter }
impl Drop for Editing { fn drop(&mut self) { for f in &self.ours { let _ = std::fs::remove_file(f); } } }
impl Editing {
    fn new(n: usize) -> Editing {
        let list: Vec<Leaf> = (0..n).map(|page| Leaf { id: page as u64, src: 0, page, turn: 0, cut: [0.; 4] }).collect();
        Editing { clean: list.clone(), list, chosen: HashSet::new(), last: None, at: None, past: vec![], future: vec![], count: n as u64, from: vec![], tiles: HashMap::new(), y: 0., hold: None, panel: None, numbers: None, ours: vec![] }
    }
    pub fn dirty(&self) -> bool { self.list != self.clean || self.numbers.is_some() }
    pub fn forget(&mut self) { self.list = self.clean.clone(); self.numbers = None; }
    pub fn trace(&self, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        for q in &self.list { (q.id, q.turn, q.cut.map(f32::to_bits)).hash(h); }
        self.numbers.hash(h);
    }
    pub fn order(&self) -> Option<Order> { self.dirty().then(|| Order { from: self.from.iter().map(|f| f.path.clone()).collect(), names: self.from.iter().map(|f| f.name.clone()).collect(), list: self.list.iter().map(|q| (q.src, q.page, q.turn, q.cut)).collect(), numbers: self.numbers }) }
    fn change(&mut self, list: Vec<Leaf>) {
        if list == self.list { return; }
        self.past.push(std::mem::replace(&mut self.list, list));
        self.future.clear();
        self.tidy();
    }
    fn tidy(&mut self) { let l: HashSet<u64> = self.list.iter().map(|q| q.id).collect(); self.chosen.retain(|i| l.contains(i)); }
    fn place(&self, id: Option<u64>) -> Option<usize> { id.and_then(|id| self.list.iter().position(|q| q.id == id)) }
    fn choose(&mut self, i: usize, ctrl: bool, shift: bool) {
        let id = self.list[i].id;
        // last: where a row of chosen pages starts; at: its other end, which the keys move
        self.at = Some(id);
        match self.place(self.last) {
            Some(j) if shift => { if !ctrl { self.chosen.clear(); } for k in i.min(j)..=i.max(j) { self.chosen.insert(self.list[k].id); } }
            _ => { if ctrl { if !self.chosen.remove(&id) { self.chosen.insert(id); } } else { self.chosen = [id].into(); } self.last = Some(id); }
        }
    }
}
fn stem(p: &Path) -> String { p.file_stem().unwrap_or_default().to_string_lossy().into_owned() }
/// A picture turned by quarters, clockwise.
fn turned(p: &Pic, turn: i32) -> Pic {
    let (w, h) = (p.w, p.h);
    let (tw, th) = if turn & 1 == 1 { (h, w) } else { (w, h) };
    let mut px = Vec::with_capacity(w * h);
    for y in 0..th { for x in 0..tw {
        let (a, b) = match turn & 3 { 1 => (y, h - 1 - x), 2 => (w - 1 - x, h - 1 - y), 3 => (w - 1 - y, x), _ => (x, y) };
        px.push(p.px[b * w + a]);
    } }
    Pic { w: tw, h: th, px }
}
/// Bookmarks as tidy.rs wants them: those that lead to pages taken over, each at its new place.
fn carried(l: &[Mark], at: &HashMap<usize, usize>) -> Vec<tidy::Mark> {
    let mut out = vec![];
    let mut i = 0;
    while i < l.len() {
        let end = (i + 1..l.len()).find(|&k| l[k].deep <= l[i].deep).unwrap_or(l.len());
        let items = carried(&l[i + 1..end], at);
        let (page, y) = match &l[i].goes { Some(Goes::Page(p, y)) => (at.get(p).copied(), *y), _ => (None, None) };
        if page.is_some() || !items.is_empty() {
            let first = items.first().and_then(|m| m.page);
            out.push(tidy::Mark { title: l[i].words.clone(), page: page.or(first), y: page.and(y).map(f64::from), items });
        }
        i = end;
    }
    out
}

impl App {
    /// false: not now (something is unsaved, or the file is protected)
    pub fn edit_mode(&mut self, on: bool) -> bool {
        if on == self.e.is_some() { return true; }
        self.commit();
        if on { self.auto_settle(); }
        if self.dirty() { self.next = Some(if on { Next::Edit } else { Next::View }); self.ask = Some((Ask::Leave, Field::default())); self.wake(); return false; }
        if !on {
            let e = self.e.take().unwrap();
            self.engine.alone();
            self.arrange();
            if let Some(q) = e.place(e.last).map(|i| e.list[i]).filter(|q| q.src == 0) { let r = self.doc.as_ref().and_then(|d| d.sheets.get(q.page)).copied(); if let Some(r) = r { self.y = r.0 - GAP * self.s; } }
            self.hold();
            self.wake();
            return true;
        }
        let Some(n) = self.doc.as_ref().map(|d| d.sizes.len()).filter(|n| *n > 0) else { return false };
        if self.m.locked { self.message = tr("この PDF は保護されています。「パスワードを外す」で保存し直すと編集できます。").into(); self.wake(); return false; }
        if self.lay.spin != 0 { self.act_look(Do::Spin(0)); self.message = tr("表示の回転を戻しました。もう一度「ページの編集」を押してください。").into(); return false; }
        if self.m.on { self.marking(false); }
        self.shut();
        let here = self.here().page;
        let mut e = Editing::new(n);
        (e.chosen, e.last) = ([here as u64].into(), Some(here as u64));
        self.e = Some(e);
        self.show_tile(here, true);
        self.wake();
        true
    }
    /// The document was read again: its pages are the originals now.
    pub fn edit_anew(&mut self) {
        let Some(n) = self.doc.as_ref().map(|d| d.sizes.len()) else { return };
        if let Some(e) = &mut self.e { let y = e.y; *e = Editing::new(n); e.y = y; self.engine.alone(); self.roll_tiles(0.); }
    }
    fn columns(&self) -> usize { ((self.size.0 - ROLL * self.s) / (CELL * self.s)).floor().max(1.) as usize }
    fn cell(&self, i: usize) -> Rect {
        let (n, s) = (self.columns(), self.s);
        let left = (self.size.0 - ROLL * s - n as f64 * CELL * s) / 2.;
        let y = self.e.as_ref().map_or(0., |e| e.y);
        Rect::new((left + (i % n) as f64 * CELL * s) as i32, (self.view().1 + 10. * s + (i / n) as f64 * TALL * s - y) as i32, (CELL * s) as i32, (TALL * s) as i32)
    }
    pub fn roll_tiles(&mut self, by: f64) {
        let rows = self.e.as_ref().map_or(0, |e| e.list.len()).div_ceil(self.columns());
        let all = rows as f64 * TALL * self.s + 20. * self.s - self.view().3;
        if let Some(e) = &mut self.e { e.y = (e.y + by).clamp(0., all.max(0.)); }
        self.wake();
    }
    fn show_tile(&mut self, i: usize, middle: bool) {
        let (r, (_, top, _, h)) = (self.cell(i), self.view());
        let (a, b) = (f64::from(r.y) - top, f64::from(r.y + r.h) - top - h);
        self.roll_tiles(if middle { a - (h - f64::from(r.h)) / 2. } else if a < 0. { a } else if b > 0. { b } else { 0. });
    }
    pub fn act_edit(&mut self, what: Do) {
        if what == Do::Edit { let on = self.e.is_none(); self.edit_mode(on); return; }
        let Some(e) = &mut self.e else { return };
        match what {
            Do::Undo => { if let Some(l) = e.past.pop() { e.future.push(std::mem::replace(&mut e.list, l)); e.tidy(); } }
            Do::Redo => { if let Some(l) = e.future.pop() { e.past.push(std::mem::replace(&mut e.list, l)); e.tidy(); } }
            Do::Left | Do::Right => { let t = if what == Do::Left { 3 } else { 1 }; let l = e.list.iter().map(|q| if e.chosen.contains(&q.id) { Leaf { turn: (q.turn + t) & 3, ..*q } } else { *q }).collect(); e.change(l); }
            Do::Take => {
                if e.chosen.is_empty() { return; }
                if e.chosen.len() == e.list.len() { self.message = tr("すべてのページは消せません。").into(); return; }
                let first = e.list.iter().position(|q| e.chosen.contains(&q.id)).unwrap_or(0);
                let l: Vec<Leaf> = e.list.iter().filter(|q| !e.chosen.contains(&q.id)).copied().collect();
                e.change(l);
                let i = first.min(e.list.len() - 1);
                e.choose(i, false, false);
                self.roll_tiles(0.);
            }
            Do::AddPdf => {
                if test::on() { return; }
                let mut d = rfd::FileDialog::new().add_filter(tr("PDF と画像"), &["pdf", "PDF", "png", "PNG", "jpg", "JPG", "jpeg", "JPEG"]);
                if let Some(w) = &self.window { d = d.set_parent(&**w); }
                for p in d.pick_files().unwrap_or_default() { self.add_pdf(&p); }
            }
            Do::EditSave => { self.edit_save(false); }
            Do::EditAs => { self.edit_save(true); }
            Do::Part => self.part(),
            _ => {}
        }
        self.name_window();
        self.wake();
    }
    /// After the pages chosen, or at the end.
    pub fn add_pdf(&mut self, p: &Path) {
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // a picture: a page as wide as the document's first
        let made;
        let p = if p.extension().is_some_and(|e| ["png", "jpg", "jpeg"].iter().any(|x| e.eq_ignore_ascii_case(x))) {
            let wide = self.points_of_first();
            let to = std::env::temp_dir().join(format!("datspin-pdf-{}-{}.pdf", std::process::id(), self.e.as_ref().map_or(0, |e| e.count)));
            if let Err(e) = std::fs::read(p).map_err(|e| e.to_string()).and_then(|b| press::picture(&b, wide)).and_then(|b| std::fs::write(&to, b).map_err(|e| e.to_string())) { self.message = say!("{name} を足せませんでした: {e}", "Could not add {name}: {e}"); self.wake(); return; }
            if let Some(e) = &mut self.e { e.ours.push(to.clone()); }
            made = to;
            made.as_path()
        } else { p };
        let Source { sizes, names, marks } = match self.engine.add(p.to_path_buf()) {
            Ok(s) => s,
            Err(locked) => { self.message = if locked { say!("{name} は保護されているので足せません。先に開いて「パスワードを外す」で保存してください。", "{name} is protected and cannot be added. Open it first and save it with \"Remove password\".") } else { say!("{name} を開けませんでした。", "Could not open {name}.") }; self.wake(); return; }
        };
        let Some(e) = &mut self.e else { return };
        e.from.push(From { name, path: p.to_path_buf(), sizes, names, marks });
        let src = e.from.len();
        let at = e.list.iter().rposition(|q| e.chosen.contains(&q.id)).map_or(e.list.len(), |i| i + 1);
        let new: Vec<Leaf> = (0..e.from[src - 1].sizes.len()).map(|page| { e.count += 1; Leaf { id: e.count, src, page, turn: 0, cut: [0.; 4] } }).collect();
        e.chosen = new.iter().map(|q| q.id).collect();
        e.last = new.first().map(|q| q.id);
        let mut l = e.list.clone();
        l.splice(at..at, new);
        e.change(l);
        self.show_tile(at, false);
        self.name_window();
    }
    /// The edited order from before the program ended. Sources that are not there any more leave their pages out.
    pub fn bring_order(&mut self, o: Order) {
        // marks of the same record are to be saved first: the page view and the edit view do not go together
        self.auto_settle();
        if self.m.dirty() || !self.edit_mode(true) { return; }
        let mut at: Vec<Option<(usize, usize)>> = vec![];
        for (p, name) in o.from.iter().zip(&o.names) {
            let s = if p.is_file() { self.engine.add(p.clone()).ok() } else { None };
            let Some(e) = &mut self.e else { return };
            at.push(s.map(|s| {
                let n = s.sizes.len();
                if p.starts_with(std::env::temp_dir()) && p.file_name().is_some_and(|f| f.to_string_lossy().starts_with("datspin-pdf-")) { e.ours.push(p.clone()); }
                e.from.push(From { name: name.clone(), path: p.clone(), sizes: s.sizes, names: s.names, marks: s.marks });
                (e.from.len(), n)
            }));
        }
        let all = self.doc.as_ref().map_or(0, |d| d.sizes.len());
        let Some(e) = &mut self.e else { return };
        let mut l = vec![];
        for (src, page, turn, cut) in o.list {
            let Some((src, n)) = (if src == 0 { Some((0, all)) } else { at.get(src - 1).copied().flatten() }) else { continue };
            if page >= n { continue; }
            e.count += 1;
            l.push(Leaf { id: if src == 0 && !l.iter().any(|q: &Leaf| q.id == page as u64) { page as u64 } else { e.count }, src, page, turn, cut });
        }
        if !l.is_empty() { e.change(l); }
        e.numbers = o.numbers;
        self.name_window();
        self.wake();
    }
    fn points_of_first(&self) -> f32 { self.doc.as_ref().and_then(|d| d.sizes.first()).map_or(595., |z| z.0) }
    /// The pages meant: those chosen, or all when it is one or none.
    fn meant(&self) -> HashSet<u64> { self.e.as_ref().map(|e| if e.chosen.len() > 1 { e.chosen.clone() } else { e.list.iter().map(|q| q.id).collect() }).unwrap_or_default() }
    /// Cuts the white around the print: as much on every page meant, so that they stay alike.
    fn cut_white(&mut self) {
        let ids = self.meant();
        let Some(e) = &self.e else { return };
        let l: Vec<(usize, usize)> = e.list.iter().filter(|q| ids.contains(&q.id)).map(|q| (q.src, q.page)).collect();
        // the least on each side; a page or two that go farther out than all others do not decide for a long document
        let all: Vec<[f32; 4]> = self.engine.edges(l).into_iter().flatten().collect();
        if all.is_empty() { self.message = tr("文字や絵が見つかりませんでした。").into(); self.wake(); return; }
        let side = |k: usize| { let mut v: Vec<f32> = all.iter().map(|e| e[k]).collect(); v.sort_by(f32::total_cmp); (v[if v.len() >= 20 { v.len() / 40 } else { 0 }] - 0.02).clamp(0., 0.45) };
        self.cut_to(&ids, |_| [side(0), side(1), side(2), side(3)]);
    }
    fn cut_to(&mut self, ids: &HashSet<u64>, f: impl Fn([f32; 4]) -> [f32; 4]) {
        let Some(e) = &mut self.e else { return };
        let l = e.list.iter().map(|q| if ids.contains(&q.id) { Leaf { cut: f(q.cut), ..*q } } else { *q }).collect();
        e.change(l);
        self.name_window();
        self.wake();
    }
    pub fn act_press(&mut self, what: Do) {
        let ids = self.meant();
        let first = self.e.as_ref().and_then(|e| e.list.iter().find(|q| ids.contains(&q.id))).copied();
        let Some(e) = &mut self.e else { return };
        let mut n = e.numbers.unwrap_or(Numbers { place: 1, form: 0, skip: 0, from: 1 });
        match what {
            Do::EditPanel(p) => { e.panel = if e.panel == Some(p) { None } else { Some(p) }; }
            Do::CutWhite => self.cut_white(),
            Do::CutNone => self.cut_to(&ids, |_| [0.; 4]),
            // a side a little more or less: 2 mm of the first page meant
            Do::Cut(k, more) => { let z = first.map_or((595., 842.), |q| self.leaf_size(q)); let by = 2. * 72. / 25.4 / if k % 2 == 0 { z.0 } else { z.1 } as f32 * if more { 1. } else { -1. }; self.cut_to(&ids, |mut c| { c[k as usize] = (c[k as usize] + by).clamp(0., 0.45); if c[k as usize] < 0.001 { c[k as usize] = 0.; } c }); }
            Do::NumPlace(p) => { n.place = p; e.numbers = Some(n); }
            Do::NumForm(f) => { n.form = f; e.numbers = Some(n); }
            Do::NumSkip(more) => { n.skip = if more { (n.skip + 1).min(e.list.len().saturating_sub(1)) } else { n.skip.saturating_sub(1) }; e.numbers = Some(n); }
            Do::NumFrom(more) => { n.from = if more { n.from + 1 } else { n.from.saturating_sub(1) }; e.numbers = Some(n); }
            Do::NumNone => { e.numbers = None; e.panel = None; }
            Do::Lighter(i) => { e.panel = None; self.make_lighter(i as usize); }
            _ => {}
        }
        self.name_window();
        self.wake();
    }
    /// A copy with smaller pictures, made while the window goes on.
    fn make_lighter(&mut self, level: usize) {
        if self.dirty() { self.message = tr("先に保存してから小さくしてください。").into(); return; }
        if self.busy.is_some() { return; }
        let Some(path) = self.doc.as_ref().map(|d| d.path.clone()) else { return };
        let Some(to) = self.where_to(&path, tr("-小")) else { return };
        if to == path { self.message = tr("元のファイルは残します。別の名前にしてください。").into(); return; }
        self.message = tr("ファイルを小さくしています…").into();
        let anew = self.engine.copier();
        self.busy = Some(std::thread::spawn(move || {
            let b = std::fs::read(&path).map_err(|e| e.to_string())?;
            // a file with a wrong table is written anew by PDFium first
            let new = press::lighter(&b, press::LEVELS[level]).or_else(|e| if e == "damaged" { press::lighter(&anew().ok_or(e)?, press::LEVELS[level]) } else { Err(e) })?;
            let mb = |n: usize| if n < 1_000_000 { format!("{} KB", n / 1000) } else { format!("{:.1} MB", n as f64 / 1e6) };
            if new.len() * 100 > b.len() * 97 { return Ok(tr("これ以上は小さくなりませんでした。ファイルは作っていません。").into()); }
            marking::replace(&to, &new).map_err(|e| e.to_string())?;
            Ok(say!("{} → {}（{} に保存しました）", "{} → {} (saved as {})", mb(b.len()), mb(new.len()), to.file_name().unwrap_or_default().to_string_lossy()))
        }));
    }
    pub fn busy_done(&mut self) { if self.busy.as_ref().is_some_and(|b| b.is_finished()) { self.message = match self.busy.take().unwrap().join() { Ok(Ok(m)) => m, Ok(Err(e)) => say!("小さくできませんでした: {e}", "Could not make it smaller: {e}"), Err(_) => tr("小さくできませんでした。").into() }; self.wake(); } }
    pub fn draw_edit_panel(&mut self, c: &mut Canvas, k: &Colours) {
        let Some(p) = self.e.as_ref().and_then(|e| e.panel).filter(|_| self.ask.is_none()) else { return };
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let z = 14. * s as f32;
        let from = self.buttons.iter().find(|b| b.1 == Do::EditPanel(p)).map_or(Rect::default(), |b| b.0);
        let n = self.e.as_ref().and_then(|e| e.numbers).unwrap_or(Numbers { place: 1, form: 0, skip: 0, from: 1 });
        let some = self.e.as_ref().is_some_and(|e| e.chosen.len() > 1);
        let set = self.e.as_ref().is_some_and(|e| e.numbers.is_some());
        let who = if some { tr("選んだページに") } else { tr("すべてのページに") };
        let skip = say!("はじめの {} ページは付けない", "None on the first {}", n.skip);
        let from1 = say!("{} から", "From {}", n.from);
        let on = |b: bool| b;
        let rows: Vec<(String, Vec<(&str, Option<Do>, bool)>)> = match p {
            Panel::Cut => vec![
                (who.into(), vec![(tr("余白を自動で切る"), Some(Do::CutWhite), true), (tr("切らない"), Some(Do::CutNone), false)]),
                (tr("左").into(), vec![(tr("狭く"), Some(Do::Cut(0, true)), false), (tr("広く"), Some(Do::Cut(0, false)), false), (tr("　右"), None, false), (tr("狭く"), Some(Do::Cut(2, true)), false), (tr("広く"), Some(Do::Cut(2, false)), false)]),
                (tr("上").into(), vec![(tr("狭く"), Some(Do::Cut(1, true)), false), (tr("広く"), Some(Do::Cut(1, false)), false), (tr("　下"), None, false), (tr("狭く"), Some(Do::Cut(3, true)), false), (tr("広く"), Some(Do::Cut(3, false)), false)]),
                ("".into(), vec![(tr("切った部分は見えなくなるだけで、ファイルには残ります"), None, false)])],
            Panel::Numbers => vec![
                (tr("場所").into(), vec![(tr("下の左"), Some(Do::NumPlace(0)), set && n.place == 0), (tr("下の中央"), Some(Do::NumPlace(1)), set && n.place == 1), (tr("下の右"), Some(Do::NumPlace(2)), set && n.place == 2)]),
                ("".into(), vec![(tr("上の左"), Some(Do::NumPlace(3)), set && n.place == 3), (tr("上の中央"), Some(Do::NumPlace(4)), set && n.place == 4), (tr("上の右"), Some(Do::NumPlace(5)), set && n.place == 5)]),
                (tr("形").into(), vec![("1", Some(Do::NumForm(0)), set && n.form == 0), ("- 1 -", Some(Do::NumForm(1)), set && n.form == 1), ("1 / 9", Some(Do::NumForm(2)), set && n.form == 2)]),
                (tr("番号").into(), vec![("－", Some(Do::NumFrom(false)), false), (&from1, None, false), ("＋", Some(Do::NumFrom(true)), false)]),
                (tr("表紙").into(), vec![("－", Some(Do::NumSkip(false)), false), (&skip, None, false), ("＋", Some(Do::NumSkip(true)), false)]),
                ("".into(), vec![(tr("付けない"), Some(Do::NumNone), false), (tr("保存すると入ります"), None, false)])],
            Panel::Lighter => vec![
                ("".into(), vec![(tr("画像を縮めて、別のファイルに保存します。文字はそのままです"), None, false)]),
                ("".into(), vec![(tr("標準"), Some(Do::Lighter(0)), on(false)), (tr("印刷もきれい（200 dpi）"), None, false)]),
                ("".into(), vec![(tr("小さく"), Some(Do::Lighter(1)), on(false)), (tr("画面で読むのに十分（150 dpi）"), None, false)]),
                ("".into(), vec![(tr("とても小さく"), Some(Do::Lighter(2)), on(false)), (tr("メールで送るとき（110 dpi）"), None, false)])],
        };
        let (w, h) = (px(if p == Panel::Lighter { 440. } else { 420. }), px(16. + 38. * rows.len() as f64));
        let b = Rect::new((from.x + from.w / 2 - w / 2).min(self.size.0 as i32 - w - px(8.)).max(px(8.)), self.view().1 as i32 + px(6.), w, h);
        c.button(b, k.panel, k.line, px(8.));
        self.buttons.push((b, Do::List));
        for (i, (t, l)) in rows.iter().enumerate() {
            let mid = b.y + px(8. + 19. + 38. * i as f64);
            let mut x = b.x + px(16.);
            if !t.is_empty() { x = (self.words.put(c, t, x as f32, mid, z, k.soft) as i32 + px(10.)).max(b.x + px(64.)); } else if p != Panel::Lighter && i > 0 { x = b.x + px(64.); if l.len() == 1 { x = b.x + px(16.); } }
            for (t, d, on) in l { x = match d { Some(d) => x + self.small(c, k, x, mid, t, *d, *on) + px(5.), None => self.words.put(c, t, (x + px(3.)) as f32, mid, 13. * s as f32, k.soft) as i32 + px(8.) }; }
        }
    }
    pub fn key_edit(&mut self, c: &str, shift: bool) {
        match c.to_lowercase().as_str() { "z" if !shift => self.act_edit(Do::Undo), "z" | "y" => self.act_edit(Do::Redo), _ => { if let Some(e) = &mut self.e { e.chosen = e.list.iter().map(|q| q.id).collect(); } self.wake(); } }
    }
    pub fn key_tiles(&mut self, key: &Key, shift: bool) {
        let (cols, h) = (self.columns() as isize, self.view().3);
        let Some(e) = &mut self.e else { return };
        let by = match key {
            Key::Named(NamedKey::Delete | NamedKey::Backspace) => { self.act_edit(Do::Take); return; }
            Key::Named(NamedKey::Escape) => { if e.hold.take().is_none() { e.chosen.clear(); } self.wake(); return; }
            Key::Named(NamedKey::PageDown) => { self.roll_tiles(h * 0.9); return; }
            Key::Named(NamedKey::PageUp) => { self.roll_tiles(-h * 0.9); return; }
            Key::Named(NamedKey::ArrowLeft) => -1,
            Key::Named(NamedKey::ArrowRight) => 1,
            Key::Named(NamedKey::ArrowUp) => -cols,
            Key::Named(NamedKey::ArrowDown) => cols,
            Key::Named(NamedKey::Home) => isize::MIN / 2,
            Key::Named(NamedKey::End) => isize::MAX / 2,
            _ => return,
        };
        let i = (e.place(e.at).or(e.place(e.last)).unwrap_or(0) as isize + by).clamp(0, e.list.len() as isize - 1) as usize;
        e.choose(i, false, shift);
        self.show_tile(i, false);
    }

    // ---- the pointer
    fn tile_at(&self, x: f64, y: f64) -> Option<usize> { let n = self.e.as_ref()?.list.len(); (0..n).find(|&i| self.cell(i).has(x, y)) }
    pub fn press_tiles(&mut self, x: f64, y: f64) {
        if let Some(e) = &mut self.e { e.panel = None; }
        let hit = self.tile_at(x, y);
        let again = self.clicks.0.is_some_and(|t| t.elapsed() < Duration::from_millis(450)) && (self.clicks.1 .0 - x).hypot(self.clicks.1 .1 - y) < 5. * self.s;
        self.clicks = (Some(Instant::now()), (x, y), 1);
        let dirty = self.dirty();
        let Some(e) = &mut self.e else { return };
        match hit {
            Some(i) if again && !dirty && e.list[i].src == 0 => { e.last = Some(e.list[i].id); self.edit_mode(false); }
            Some(i) => e.hold = Some(Hold { id: e.list[i].id, x, y, moving: false, to: i }),
            None => e.chosen.clear(),
        }
        self.wake();
    }
    /// A finger that rests on a page: it is chosen besides the others, and goes with the finger from now on. Whether it was chosen before.
    pub fn rest_on_tile(&mut self, x: f64, y: f64) -> Option<bool> {
        let i = self.tile_at(x, y)?;
        let e = self.e.as_mut()?;
        let id = e.list[i].id;
        let was = e.chosen.contains(&id);
        if !was { e.choose(i, true, false); }
        e.hold = Some(Hold { id, x, y, moving: false, to: i });
        self.wake();
        Some(was)
    }
    /// Between which pages they would go.
    fn aim(&self, x: f64, y: f64) -> usize {
        let n = self.e.as_ref().map_or(0, |e| e.list.len());
        let far = |i: usize| { let r = self.cell(i); let (cx, cy) = (f64::from(r.x) + f64::from(r.w) / 2., f64::from(r.y) + f64::from(r.h) / 2.); ((y - cy).abs() * 10. + (x - cx).abs(), x > cx) };
        (0..n).map(|i| (i, far(i))).min_by(|a, b| a.1 .0.total_cmp(&b.1 .0)).map_or(0, |(i, f)| i + usize::from(f.1))
    }
    pub fn move_tiles(&mut self, x: f64, y: f64) -> bool {
        let (to, s) = (self.aim(x, y), self.s);
        let Some(e) = &mut self.e else { return false };
        let Some(h) = &mut e.hold else { return false };
        if !h.moving && (x - h.x).hypot(y - h.y) > 6. * s {
            h.moving = true;
            if !e.chosen.contains(&h.id) { e.chosen = [h.id].into(); e.last = Some(h.id); }
        }
        h.to = to;
        self.wake();
        true
    }
    pub fn drop_tiles(&mut self) {
        let long = self.long.take();
        let (ctrl, shift) = (self.mods.control_key() || self.mods.super_key() || long.is_some(), self.mods.shift_key());
        let Some(e) = &mut self.e else { return };
        let Some(h) = e.hold.take() else { return };
        if h.moving {
            let on = |q: &&Leaf| e.chosen.contains(&q.id);
            let mut l: Vec<Leaf> = e.list[..h.to].iter().filter(|q| !on(q)).copied().collect();
            l.extend(e.list.iter().filter(on));
            l.extend(e.list[h.to..].iter().filter(|q| !on(q)));
            e.change(l);
        } else if long == Some(false) {
            // it was taken in already
        } else if let Some(i) = e.place(Some(h.id)) { e.choose(i, ctrl, shift); }
        self.name_window();
        self.wake();
    }
    /// Near the upper or lower edge the pages move while some are dragged, faster toward it.
    pub fn pull_tiles(&mut self) -> bool {
        if !self.e.as_ref().is_some_and(|e| e.hold.as_ref().is_some_and(|h| h.moving)) { return false; }
        let ((_, top, _, h), y, edge) = (self.view(), self.mouse.1, 70. * self.s);
        let d = ((y - top - edge).min(0.) + (y - top - h + edge).max(0.)) / self.s;
        if d == 0. { return false; }
        self.roll_tiles(d.signum() * (150. + 12. * d.abs() + 0.12 * d * d).min(6000.) * 0.012 * self.s);
        let (x, y) = self.mouse;
        self.move_tiles(x, y);
        true
    }

    // ---- out
    fn plan(&mut self, list: &[Leaf]) -> tidy::Plan {
        // the document's bookmarks and names come a moment after its pages
        let until = Instant::now() + Duration::from_secs(5);
        while self.doc.as_ref().is_some_and(|d| !d.known) { match self.news.recv_timeout(until.saturating_duration_since(Instant::now())) { Ok(n) => self.hear(n), Err(_) => break } }
        let (Some(e), Some(d)) = (&self.e, &self.doc) else { return tidy::Plan::default() };
        let names = |s: usize| if s == 0 { &d.names } else { &e.from[s - 1].names };
        let count = |s: usize| if s == 0 { d.sizes.len() } else { e.from[s - 1].sizes.len() };
        let home = list.iter().map(|q| q.src).min().unwrap_or(0);
        let kept: HashSet<usize> = list.iter().filter(|q| q.src == home).map(|q| q.page).collect();
        let same = list.len() == count(home) && list.iter().enumerate().all(|(i, q)| q.src == home && q.page == i);
        // names ("ii", "A-3") stay with their pages; a page without one is called by its place
        let any = list.iter().any(|q| !names(q.src).is_empty());
        let labels = (any && !same).then(|| list.iter().enumerate().map(|(i, q)| names(q.src).get(q.page).cloned().unwrap_or_else(|| (i + 1).to_string())).collect());
        let added = (1..=e.from.len()).filter(|s| *s != home).filter_map(|s| {
            let mut at = HashMap::new();
            for (i, q) in list.iter().enumerate().filter(|(_, q)| q.src == s) { at.entry(q.page).or_insert(i); }
            let f = &e.from[s - 1];
            Some(tidy::Mark { title: stem(Path::new(&f.name)), page: Some(*at.values().min()?), y: None, items: carried(&f.marks, &at) })
        }).collect();
        tidy::Plan { removed: kept.len() < count(home), labels, added }
    }
    fn put_together(&mut self, list: &[Leaf]) -> Result<Vec<u8>, String> {
        let plan = self.plan(list);
        let (Some(e), Some(d)) = (&self.e, &self.doc) else { return Err("nothing".into()) };
        if stamp(&d.path) != d.stamp { return Err(tr("このファイルは、開いたあとにほかのアプリで変わりました。開き直してから編集してください。").into()); }
        let files = std::iter::once(d.path.clone()).chain(e.from.iter().map(|f| f.path.clone())).collect();
        let b = self.engine.build(files, list.iter().map(|q| crate::pdf::Leaf { src: q.src, page: q.page, turn: q.turn, cut: q.cut }).collect())?;
        let b = tidy::tidy(&b, &plan)?;
        match self.e.as_ref().and_then(|e| e.numbers) { Some(n) => press::number(&b, n, &self.engine.dark(b.clone(), n), marking::NOTO), None => Ok(b) }
    }
    /// true: it is in the file.
    pub fn edit_save(&mut self, other: bool) -> bool {
        let (Some(e), Some(d)) = (&self.e, &self.doc) else { return false };
        if !e.dirty() && !other { return false; }
        let (list, path) = (e.list.clone(), d.path.clone());
        let to = if other { match self.where_to(&path, tr("-編集")) { Some(p) => p, None => return false } } else { path.clone() };
        if to == path && self.spares(true) { return false; }
        let done = self.put_together(&list).and_then(|b| { if to == path { self.engine.close(); } marking::replace(&to, &b).map_err(|x| x.to_string()) });
        if let Err(x) = done {
            self.message = say!("保存できませんでした: {x}", "Could not save: {x}");
            if to == path { let g = self.gen; self.engine.open(g, path, None, None, self.lay.spin); }
            self.wake();
            return false;
        }
        if to != path { self.recent(&to); }
        // the edit view goes on with the new file (edit_anew, when it is read)
        if let Some(e) = &mut self.e { e.clean = e.list.clone(); e.numbers = None; e.panel = None; }
        // the marks known so far belong to the pages as they were
        self.m.anew(false);
        self.again(to, Place { page: 0, part: 0.01, zoom: self.zoom, side: self.side, lay: self.lay });
        true
    }
    fn part(&mut self) {
        let (Some(e), Some(d)) = (&self.e, &self.doc) else { return };
        let (list, path): (Vec<Leaf>, _) = (e.list.iter().filter(|q| e.chosen.contains(&q.id)).copied().collect(), d.path.clone());
        if list.is_empty() { return; }
        let Some(to) = self.where_to(&path, tr("-抜き出し")) else { return };
        if to == path { self.message = tr("いま開いているファイルです。別の名前にしてください。").into(); return; }
        self.message = match self.put_together(&list).and_then(|b| marking::replace(&to, &b).map_err(|x| x.to_string())) { Ok(()) => say!("{} に保存しました。", "Saved as {}.", to.file_name().unwrap_or_default().to_string_lossy()), Err(x) => say!("保存できませんでした: {x}", "Could not save: {x}") };
    }
    /// A protected PDF saved without its password and limits. sure: the person said that they have the right to.
    pub fn unlock(&mut self, over: bool, sure: bool) {
        let Some(path) = self.doc.as_ref().map(|d| d.path.clone()) else { return };
        self.wake();
        let b = match self.engine.unlock(path.clone(), self.word.clone(), sure) {
            Ok(b) => b,
            Err(e) if e == "owner" => { self.ask = Some((Ask::Right { over }, Field::default())); return; }
            Err(e) => { self.message = say!("保存できませんでした: {e}", "Could not save: {e}"); return; }
        };
        let to = if over { path.clone() } else { match self.where_to(&path, tr("-パスワードなし")) { Some(p) => p, None => return } };
        if to == path {
            if self.doc.as_ref().is_some_and(|d| stamp(&path) != d.stamp) { self.message = tr("このファイルは、ほかのアプリで変わりました。「別名で保存」してください。").into(); return; }
            self.engine.close();
        }
        if let Err(e) = marking::replace(&to, &b) {
            self.message = say!("保存できませんでした: {e}", "Could not save: {e}");
            if to == path { let (g, w) = (self.gen, self.word.clone()); self.engine.open(g, path, w, None, self.lay.spin); }
            return;
        }
        if to != path { self.recent(&to); }
        let place = self.here();
        self.m.locked = false;
        self.word = None;
        self.again(to, place);
        self.message = tr("パスワードを外して保存しました。").into();
    }

    // ---- drawing
    /// How many are still to be drawn.
    pub fn ask_tiles(&mut self) -> usize {
        let h = self.size.1 as i32;
        let Some(n) = self.e.as_ref().map(|e| e.list.len()) else { return 0 };
        let mut want = vec![];
        for i in 0..n {
            let r = self.cell(i);
            if r.y > h + r.h { break; }
            if r.y + r.h < -r.h { continue; }
            let e = self.e.as_ref().unwrap();
            let q = e.list[i];
            if e.tiles.contains_key(&(q.src, q.page)) { continue; }
            let (w, t) = self.leaf_size(q);
            let k = TILE * self.s / w.max(t);
            want.push((q.src, q.page, ((w * k).round() as usize).max(1), ((t * k).round() as usize).max(1)));
        }
        let left = want.len();
        self.summon(left > 3);
        self.engine.tiles(want);
        left
    }
    fn leaf_size(&self, q: Leaf) -> (f64, f64) {
        let z = if q.src == 0 { self.doc.as_ref().and_then(|d| d.sizes.get(q.page)) } else { self.e.as_ref().and_then(|e| e.from.get(q.src - 1)).and_then(|f| f.sizes.get(q.page)) };
        z.map_or((1., 1.), |z| (z.0.into(), z.1.into()))
    }
    pub fn draw_tiles(&mut self, c: &mut Canvas, k: &Colours) {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let (_, top, w, h) = self.view();
        self.buttons.push((Rect::new(0, top as i32, w as i32, h as i32 + 1), Do::Tiles));
        let e = self.e.take().unwrap();
        self.e = Some({ let mut n = Editing::new(0); n.y = e.y; n });
        let moving = e.hold.as_ref().filter(|h| h.moving);
        for (i, q) in e.list.iter().enumerate() {
            let r = self.cell(i);
            if r.y + r.h < top as i32 { continue; }
            if r.y > (top + h) as i32 { break; }
            let on = e.chosen.contains(&q.id);
            if on { c.button(Rect::new(r.x + px(2.), r.y, r.w - px(4.), r.h - px(4.)), k.tint, k.main, px(6.)); }
            let pic = e.tiles.get(&(q.src, q.page));
            let size = if q.src == 0 { self.doc.as_ref().and_then(|d| d.sizes.get(q.page)).copied() } else { e.from[q.src - 1].sizes.get(q.page).copied() }.unwrap_or((1., 1.));
            let f = TILE * s / f64::from(size.0.max(size.1));
            let (mut pw, mut ph) = ((f64::from(size.0) * f) as i32, (f64::from(size.1) * f) as i32);
            if q.turn & 1 == 1 { std::mem::swap(&mut pw, &mut ph); }
            let t = Rect::new(r.x + (r.w - pw) / 2, r.y + px(5.) + (px(TILE) - ph) / 2, pw, ph);
            c.fill(Rect::new(t.x - 1, t.y - 1, t.w + 2, t.h + 2), k.line);
            match pic { Some(p) if q.turn == 0 => c.picture(t, p), Some(p) => c.picture(t, &turned(p, q.turn)), None => c.fill(t, 0xffffff) }
            // what is cut off lies in grey
            if q.cut != [0.; 4] {
                let c4 = match q.turn & 3 { 1 => [q.cut[3], q.cut[0], q.cut[1], q.cut[2]], 2 => [q.cut[2], q.cut[3], q.cut[0], q.cut[1]], 3 => [q.cut[1], q.cut[2], q.cut[3], q.cut[0]], _ => q.cut };
                let (l, u, r, b) = ((c4[0] * t.w as f32) as i32, (c4[1] * t.h as f32) as i32, (c4[2] * t.w as f32) as i32, (c4[3] * t.h as f32) as i32);
                for g in [Rect::new(t.x, t.y, t.w, u), Rect::new(t.x, t.y + t.h - b, t.w, b), Rect::new(t.x, t.y + u, l, t.h - u - b), Rect::new(t.x + t.w - r, t.y + u, r, t.h - u - b)] { c.marker(g, 0x9098a4); }
                c.frame(Rect::new(t.x + l, t.y + u, t.w - l - r, t.h - u - b), k.main, 1);
            }
            if let Some(n) = e.numbers.and_then(|n| n.of(i, e.list.len())) {
                let z = (t.h as f32 / 26.).max(8. * s as f32);
                let (w, place) = (self.words.wide(&n, z), e.numbers.map_or(1, |n| n.place));
                let x = match place % 3 { 0 => t.x as f32 + z, 1 => t.x as f32 + (t.w as f32 - w) / 2., _ => (t.x + t.w) as f32 - w - z };
                self.words.put(c, &n, x, if place < 3 { t.y + t.h - z as i32 } else { t.y + z as i32 }, z, 0xc62f2f);
            }
            if on && moving.is_some() { c.marker(t, 0xc8c8c8); }
            let name = if q.src > 0 { say!("{}（{} の {}）", "{} ({}, {})", i + 1, e.from[q.src - 1].name, q.page + 1) } else if q.page != i { say!("{}（元 {}）", "{} (was {})", i + 1, q.page + 1) } else { (i + 1).to_string() };
            let z = 13. * s as f32;
            let all = c.clip;
            c.clip = Rect::new(r.x + px(4.), r.y.max(top as i32), r.w - px(8.), r.h);
            let tw = self.words.wide(&name, z);
            self.words.put(c, &name, (r.x as f32 + (r.w as f32 - tw) / 2.).max((r.x + px(6.)) as f32), r.y + r.h - px(20.), z, k.text);
            c.clip = all;
        }
        if let Some(h) = moving {
            // where they would go
            let r = if h.to < e.list.len() { self.cell(h.to) } else { let r = self.cell(e.list.len() - 1); Rect { x: r.x + r.w, ..r } };
            c.fill(Rect::new(r.x - px(2.), r.y, px(4.), r.h - px(4.)), k.main);
            let t = say!("{} ページ", "{} pages", e.chosen.len());
            let z = 13. * s as f32;
            let b = Rect::new(self.mouse.0 as i32 + px(14.), self.mouse.1 as i32 + px(10.), self.words.wide(&t, z) as i32 + px(18.), px(26.));
            c.button(b, k.main, k.main, px(5.));
            self.words.put(c, &t, (b.x + px(9.)) as f32, b.y + b.h / 2, z, 0xffffff);
        }
        self.e = Some(e);
    }
    pub fn draw_edit_row(&mut self, c: &mut Canvas, k: &Colours) {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let (mid, two) = self.row_ground(c, k);
        let (wide, z) = (self.size.0 as i32, 14. * s as f32);
        let Some(e) = &self.e else { return };
        let (some, n, all, undo, redo) = (!e.chosen.is_empty(), e.chosen.len(), e.list.len(), !e.past.is_empty(), !e.future.is_empty());
        let mut x = px(10.);
        for (t, d, ok) in [(tr("PDF・画像を足す"), Do::AddPdf, true), (tr("元に戻す"), Do::Undo, undo), (tr("やり直す"), Do::Redo, redo), (tr("左へ回転"), Do::Left, some), (tr("右へ回転"), Do::Right, some), (tr("削除"), Do::Take, some)] { x += self.maybe(c, k, x, mid, t, d, false, ok) + px(5.); }
        let mid = if two { x = px(10.); mid + px(marking::ROW - 2.) } else { mid };
        let (panel, numbered) = (self.e.as_ref().and_then(|e| e.panel), self.e.as_ref().is_some_and(|e| e.numbers.is_some()));
        for (t, p) in [(tr("余白"), Panel::Cut), (tr("ページ番号"), Panel::Numbers), (tr("小さくする"), Panel::Lighter)] { x += self.small(c, k, x, mid, t, Do::EditPanel(p), panel == Some(p) || p == Panel::Numbers && numbered) + px(5.); }
        let t = if some { say!("{all} ページ、{n} ページを選択", "{all} pages, {n} chosen") } else { say!("{all} ページ", "{all} pages") };
        let mut r = wide - px(10.);
        for (t, d, on, ok) in [(tr("抜き出す"), Do::Part, false, some)] { r -= self.words.wide(t, z) as i32 + px(18.); if r < x { break; } self.maybe(c, k, r, mid, t, d, on, ok); r -= px(5.); }
        // where there is room
        if r - x > self.words.wide(&t, z) as i32 + px(16.) { self.words.put(c, &t, (x + px(8.)) as f32, mid, z, k.soft); }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn maybe(&mut self, c: &mut Canvas, k: &Colours, x: i32, mid: i32, t: &str, d: Do, on: bool, ok: bool) -> i32 {
        if ok { return self.small(c, k, x, mid, t, d, on); }
        let (px, z) = (|v: f64| (v * self.s).round() as i32, 14. * self.s as f32);
        let (a, b) = (px(10.), px(20.));
        self.words.put(c, t, (x + a) as f32, mid, z, k.line);
        self.words.wide(t, z) as i32 + b
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_picture_is_turned() {
        let p = Pic { w: 3, h: 2, px: vec![1, 2, 3, 4, 5, 6] };
        let t = |n| { let q = turned(&p, n); (q.w, q.h, q.px) };
        assert_eq!(t(1), (2, 3, vec![4, 1, 5, 2, 6, 3]));
        assert_eq!(t(2), (3, 2, vec![6, 5, 4, 3, 2, 1]));
        assert_eq!(t(3), (2, 3, vec![3, 6, 2, 5, 1, 4]));
    }
    #[test]
    fn bookmarks_go_with_their_pages() {
        let m = |deep, words: &str, p| Mark { deep, words: words.into(), goes: Some(Goes::Page(p, Some(0.5))) };
        let l = [m(0, "a", 0), m(1, "b", 1), m(2, "c", 2), m(0, "d", 3)];
        let out = carried(&l, &[(2, 7), (3, 4)].into());
        assert_eq!(out.len(), 2);                                    // a, for the sake of c in it; d
        assert_eq!((out[0].page, out[0].items[0].items[0].page, out[1].page, out[1].y), (Some(7), Some(7), Some(4), Some(0.5)));
    }
}
