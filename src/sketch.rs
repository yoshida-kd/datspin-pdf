//! The paper on the shelf: it is written on where it lies, and nothing else changes (the user, 2026-12-30: the window turned into a
//! new note at the first touch, and the line was elsewhere). What is on it stays, also when the program ends, until it is made a
//! note or wiped. For the rest of the program it is one more page (SKETCH), as the paper of a comment is.
use super::*;
use crate::marks::Line;
use crate::note;

pub const SKETCH: usize = usize::MAX - 1;
/// It shows a note's first sheet from here on, in points: the empty edge above is left out.
const FROM: f32 = 34.;
#[derive(Default)]
pub struct Sketch { lines: Vec<Line>, was: Vec<Vec<Line>>, pub at: Rect, view: Rect, read: bool, fresh: bool }

fn place() -> Option<PathBuf> { Some(kept_file()?.parent()?.join("sketch.json")) }
fn mark(l: &Line) -> Mark { Mark { what: What::Ink { p: l.p.clone(), w: l.w, soft: false, v: l.v.clone() }, c: l.c.clone(), s: String::new(), m: String::new(), own: String::new(), hand: vec![] } }
impl Sketch { pub fn hide(&mut self) { self.view = Rect::default(); } }
impl App {
    pub fn sketch_size(&self) -> (f32, f32) { let r = self.shelf.sketch.at; (note::SIZE.0, r.h as f32 * note::SIZE.0 / r.w.max(1) as f32) }
    pub fn sketch_view(&self) -> Rect { self.shelf.sketch.view }
    /// It is in sight, and there is a pen for it.
    pub fn sketching(&self) -> bool { self.pens && self.doc.is_none() && self.shelf.sketch.view.h > 0 }
    /// Pressed on it with a pen or a mouse. rub: with the eraser's end.
    pub fn sketch_press(&mut self, x: f64, y: f64, rub: bool) {
        if self.shelf_shut() { self.calm.set(false); }
        // nothing is drawn anew when all is as it was: the line goes on what is seen
        self.hush.set(self.calm.get());
        self.mouse = (x, y);
        self.m.at = (x, y);
        self.m.out = None;
        self.shelf.typing = false;
        let (px, py) = self.at(SKETCH, x, y);
        self.m.doing = if rub { self.sketch_step(); Doing::Rub { page: SKETCH, cut: HashMap::new(), last: (px, py) } } else {
            let nib = self.nib();
            let v = if nib.is_some() { vec![if self.press.is_some() { ink::weigh(0.2, self.felt(), 0.) } else { 0.55 }] } else { vec![] };
            let c = self.kept.marks.now_note.get(&Pen).cloned().unwrap_or_else(|| HARD[0].into());
            Doing::Ink { page: SKETCH, p: vec![px, py], v, w: self.thick(Pen), c, soft: false, nib, steady: Steady::new(x / self.s, y / self.s), press: self.press.is_some(), rest: (Instant::now(), x, y), ruled: false }
        };
        if rub { self.sketch_rub((px, py), (px, py)); }
        self.wake();
        self.hush.set(false);
    }
    /// A mouse or a finger that only pressed there wrote nothing: a new note, as long as the paper is empty.
    pub fn sketch_tapped(&mut self) -> bool {
        let Doing::Ink { page: SKETCH, p, .. } = &self.m.doing else { return false };
        if self.pen || p.chunks_exact(2).any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) > self.near(SKETCH, 4.)) { return false; }
        self.m.doing = Doing::Nothing;
        self.wake();
        if self.shelf.sketch.lines.is_empty() { self.new_note(); }
        true
    }
    fn sketch_step(&mut self) { let k = &mut self.shelf.sketch; k.was.push(k.lines.clone()); if k.was.len() > 200 { k.was.remove(0); } k.fresh = true; }
    pub fn sketch_line(&mut self, m: Mark) {
        let What::Ink { p, w, v, .. } = m.what else { return };
        self.sketch_step();
        self.shelf.sketch.lines.push(Line { p, w, v, c: m.c });
        self.wake();
    }
    pub fn sketch_rub(&mut self, a: (f32, f32), b: (f32, f32)) {
        let (r, whole) = (self.near(SKETCH, self.thick(Eraser).into()), self.kept.marks.whole);
        self.shelf.sketch.lines = std::mem::take(&mut self.shelf.sketch.lines).into_iter().flat_map(|l| match ink::rub(&l.p, &l.v, l.w, a, b, r) {
            None => vec![l],
            Some(_) if whole => vec![],
            Some(q) => q.into_iter().map(|(p, v)| { let (p, v) = ink::thin(&p, &v, 0.04); Line { p, v, w: l.w, c: l.c.clone() } }).collect(),
        }).collect();
        self.wake();
    }
    /// The eraser is lifted; it may have touched nothing.
    pub fn sketch_rubbed(&mut self) { let k = &mut self.shelf.sketch; if k.was.last() == Some(&k.lines) { k.was.pop(); } }
    pub fn act_sketch(&mut self, what: Do) {
        match what {
            Do::SketchBack => if let Some(l) = self.shelf.sketch.was.pop() { self.shelf.sketch.lines = l; self.shelf.sketch.fresh = true; },
            Do::SketchWipe => if !self.shelf.sketch.lines.is_empty() { self.sketch_step(); self.shelf.sketch.lines.clear(); },
            Do::SketchNote => {
                let add = self.shelf.sketch.lines.iter().map(|l| { let mut l = l.clone(); for y in l.p.iter_mut().skip(1).step_by(2) { *y += FROM; } Arc::new(mark(&l)) }).collect();
                let change = Change { page: 0, w: note::SIZE.0, h: note::SIZE.1, add: vec![], pics: Default::default(), remove: vec![], say: vec![] };
                let made = marks::write(note::new(self.kept.paper), &[Draft { now: when(), add, change }.change()], NOTO);
                // the paper is empty again only when all of it is in a file
                if self.note_of(made) { let k = &mut self.shelf.sketch; (k.lines, k.was, k.fresh) = (vec![], vec![], true); self.sketch_keep(false); }
            }
            _ => {}
        }
        self.wake();
    }
    /// It is written down beside the settings. wait: the program may end.
    pub fn sketch_keep(&mut self, wait: bool) {
        if !std::mem::take(&mut self.shelf.sketch.fresh) { return; }
        let (Some(to), Ok(b)) = (place(), serde_json::to_vec(&self.shelf.sketch.lines)) else { return };
        // one after the other: the last one stays
        static ONE: std::sync::Mutex<u64> = std::sync::Mutex::new(0);
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let t = std::thread::spawn(move || { let mut last = ONE.lock().unwrap(); if *last > n { return; } *last = n; if let Some(d) = to.parent() { let _ = std::fs::create_dir_all(d); } let _ = put(&to, &b); });
        if wait { let _ = t.join(); }
    }
    /// At y, as wide as a note's sheet is seen at first. Where the next thing begins.
    pub fn draw_sketch(&mut self, c: &mut Canvas, k: &Colours, x: i32, y: i32, wide: i32, h: i32) -> i32 {
        if !std::mem::replace(&mut self.shelf.sketch.read, true) { if let Some(l) = place().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()) { self.shelf.sketch.lines = l; } }
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let w = wide.min((f64::from(note::SIZE.0) * 1.25 * PT * self.dpi) as i32);
        // what can be done with it stands above it, not on it
        let (mid, z) = (y + px(17.), 13. * s as f32);
        let (some, back) = (!self.shelf.sketch.lines.is_empty(), !self.shelf.sketch.was.is_empty());
        let mut r = x + w;
        let t = tr("ノートとして開く");
        if some { r -= self.words.wide(t, 14. * s as f32) as i32 + px(20.); self.small(c, k, r, mid, t, Do::SketchNote, true); r -= px(6.); }
        if some { let t = tr("消す"); r -= self.words.wide(t, 14. * s as f32) as i32 + px(20.); self.small(c, k, r, mid, t, Do::SketchWipe, false); r -= px(4.); }
        if back { r -= px(34.); self.press_place(c, k, r, mid, tr("元に戻す"), Do::SketchBack, false, false, false); }
        let t = if some { tr("書いたものは、ここに残ります") } else { tr("ここにペンで書けます") };
        if self.words.wide(t, z) as i32 + px(8.) < r - x { self.words.put(c, t, (x + px(2.)) as f32, mid, z, k.soft); }
        // a third of the window, and enough for some lines
        let b = Rect::new(x, y + px(36.), w, (f64::from(h) * 0.36).clamp(210. * s, 400. * s) as i32);
        c.button(b, 0xffffff, k.line, px(10.));
        let all = c.clip;
        c.clip = Rect::new(b.x + 1, b.y + 1, b.w - 2, b.h - 2).within(all);
        (self.shelf.sketch.at, self.shelf.sketch.view) = (b, c.clip);
        // the ruling of the note that it may become: nothing moves then
        let f = b.w as f32 / note::SIZE.0;
        let thin = px(0.7).max(1);
        for [x0, y0, x1, y1] in note::rules(self.kept.paper) {
            let at = |x: f32, y: f32| (b.x + (x * f).round() as i32, b.y + ((note::SIZE.1 - y - FROM) * f).round() as i32);
            let (p, q) = (at(x0, y0.max(y1)), at(x1, y0.min(y1)));
            c.fill(Rect::new(p.0, p.1, (q.0 - p.0).max(thin), (q.1 - p.1).max(thin)), 0xd9e4f2);
        }
        for i in 0..self.shelf.sketch.lines.len() { let m = mark(&self.shelf.sketch.lines[i]); self.draw_mark(c, &m, b, f); }
        if self.rubbing() == Some(SKETCH) { self.draw_ring(c); }
        c.clip = all;
        self.buttons.push((c.clip.within(b), Do::Sketch));
        b.y + b.h + px(22.)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_line_lies_on_the_note_where_it_was_written() {
        let _alone = crate::pdf::alone();
        let api = crate::pdf::Api::here();
        let l = Line { p: vec![100., 60. + FROM, 300., 60. + FROM], w: 3., v: vec![], c: "#e0312d".into() };
        let change = Change { page: 0, w: note::SIZE.0, h: note::SIZE.1, add: vec![], pics: Default::default(), remove: vec![], say: vec![] };
        let b = marks::write(note::new(2), &[Draft { now: when(), add: vec![Arc::new(mark(&l))], change }.change()], NOTO).unwrap();
        let d = crate::pdf::Doc::of_bytes(&api, b).unwrap_or_else(|_| panic!());
        let q = d.draw(0, 595, 842, &[]).unwrap();
        assert!(d.note() && q.px[94 * 595 + 200] & 0xff < 0x60 && q.px[80 * 595 + 200] & 0xff_ffff == 0xff_ffff);
    }
}
