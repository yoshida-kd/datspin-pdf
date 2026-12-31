//! Comments beside the pages, as in a word processor, written by hand or typed. Each belongs to a mark: a card in the lane at
//! the right, on the mark's height. In a wide window the card itself opens and is written on; in a narrow one (a tablet held upright)
//! a band at the foot of the window is, and the pages have the rest: nothing lies on them (the user, 2026-12-30). For the rest of
//! the program that paper is one more page (PAD), so that the pen, the eraser and undo are those of the pages.
use super::*;
use crate::marks::{Line, PAPER};

/// The number of the paper among the pages.
pub const PAD: usize = usize::MAX;
/// How wide the lane is: a part of the window, between these.
const LANE: (f64, f64, f64) = (0.21, 280., 420.);
/// Narrower than this: written at the foot of the window.
const WIDE: f64 = 900.;
/// Pixels to a point of the paper at which a nib is as wide as it says.
const TRUE: f64 = 1.49;
/// A card's text is cut after so many lines, its handwriting shown to so many pixels.
const LINES: usize = 12;
const TALL: f64 = 320.;

/// off: how much of the paper is above what is seen of it; ink: that place in the window; at: all of it, as it was last drawn;
/// back: where the pages were before they made room, and where they went.
#[derive(Default)]
pub struct Pad { pub open: bool, /** the mark was made for this comment: how many steps there were before */ fresh: Option<usize>, /** how far the list at the foot is rolled, how long it is */ list: (f64, f64), /** paper was asked for, by one who types */ sheet: bool, off: f32, tall: f32, ink: Rect, y: i32, at: Rect, back: Option<(f64, f64)>, spare: Option<Tool>, wiped: Option<Vec<Line>>, cards: Vec<Id>, pub wide: f32, shots: HashMap<u64, crate::pdf::Pic> }
struct Card { id: Option<Id>, at: [f32; 4], words: String, hand: Vec<Line>, colour: u32 }

fn high(l: &[Line]) -> f32 { l.iter().flat_map(|l| l.p.chunks_exact(2).map(|q| q[1])).fold(f32::MAX, f32::min) }
fn low_of(l: &[Line]) -> f32 { l.iter().flat_map(|l| l.p.chunks_exact(2).map(|q| q[1])).fold(0., f32::max) }
/// Can it have a comment? A text is its own words; what is blacked out and a seal have none.
fn takes(m: &Mark) -> bool { !matches!(kind(m), Text | Black | Seal) }

impl Pad { /// the tool that is taken again when the paper is put away
    pub fn held(&self) -> Option<Tool> { self.spare.filter(|_| self.open) } }
impl App {
    /// The lane's width; 0: it is not there.
    pub fn lane(&self) -> f64 { if self.lay.lane && !self.pad_low() && self.e.is_none() && self.p.is_none() && self.doc.is_some() { (self.size.0 * LANE.0).clamp(LANE.1 * self.s, LANE.2 * self.s).min(self.size.0 * 0.36).round() } else { 0. } }
    /// A card in it: from where on, how wide. The scroll bar is at the lane's right.
    fn card_place(&self) -> (i32, i32) { let (left, _, vw, _) = self.view(); ((left + vw + 2. * self.s) as i32, (self.lane() - (ROLL + 8.) * self.s) as i32) }
    pub fn lane_on(&mut self, on: bool) {
        if self.lay.lane == on { return; }
        // at the foot: the pages stay as they are
        if self.pad_low() { self.lay.lane = on; self.m.pad.list.0 = 0.; self.arrange(); self.hold(); self.wake(); return; }
        let p = self.here();
        self.lay.lane = on;
        // no room for both beside the page
        if on && self.slim() { self.side = None; }
        self.arrange();
        self.go(&p);
        self.wake();
    }
    /// Are the comments at the foot of the window, and written there? In a wide one they are at the right.
    pub fn pad_low(&self) -> bool { self.size.0 < WIDE * self.s }
    /// Is there paper to write on by hand? For one who types only when asked for: the card stays small.
    fn pad_paper(&self) -> bool { self.pens || cfg!(target_os = "android") || self.m.pad.sheet || self.m.pad.wiped.is_some() || !self.hand().is_empty() }
    /// Is the list of comments there, at the foot?
    pub fn listed(&self) -> bool { self.lay.lane && self.pad_low() && !self.m.pad.open && self.doc.is_some() && self.p.is_none() && self.e.is_none() }
    /// Where it is.
    fn list_place(&self) -> Rect { let (_, top, _, vh) = self.view(); let y = (top + vh) as i32; Rect::new(0, y, self.size.0 as i32, (self.size.1 - self.covered) as i32 - y) }
    pub fn in_list(&self) -> bool { self.listed() && self.list_place().has(self.mouse.0, self.mouse.1) }
    pub fn list_roll(&mut self, by: f64) { let h = f64::from(self.list_place().h) - 42. * self.s; let l = &mut self.m.pad.list; l.0 = (l.0 + by).clamp(0., (l.1 - h).max(0.)); self.wake(); }
    /// The next words that are gone over, or the next place that is touched, get a comment; asked for once more: they do not.
    /// The same by the button of the comments, held down, in every window (the user, 2026-12-31).
    pub fn comment_add(&mut self) {
        self.close_pad();
        if let Some(t) = self.m.adding.take() { self.take(t); return; }
        if self.p.is_some() || self.e.is_some() || self.doc.is_none() { return; }
        if !self.m.on { self.marking(true); if !self.m.on { return; } }
        // words are chosen already
        if self.reads() && self.range().is_some() { self.comment_chosen(); return; }
        let was = self.m.tool;
        self.take(Select);
        self.m.adding = Some(was);
        if !self.lay.lane { self.message = tr("コメントを付けたい文をなぞるか、付けたい所を突いてください。").into(); }
    }
    /// That was done: from (x, y) to where the pointer is now.
    pub fn comment_added(&mut self, x: f64, y: f64) {
        let Some(was) = self.m.adding else { return };
        self.message.clear();
        let far = (self.mouse.0 - x).hypot(self.mouse.1 - y) > 6. * self.s;
        if far && self.range().is_some() { self.comment_chosen(); }
        else if let (false, Some(page)) = (far, self.page_at(x, y)) {
            self.marked = None;
            let (px, py) = self.at(page, x, y);
            let steps = self.m.past.len();
            let old = self.hit(page, px, py);
            if let Some(id) = old.or_else(|| self.tied(page, px, py)) { self.open_pad(id); if old.is_none() { self.m.pad.fresh = Some(steps); } }
        }
        // what was written with before is taken again when the comment is put away
        if self.m.pad.open { self.m.adding = None; self.m.pad.spare = Some(was); }
        self.wake();
    }
    /// How much of the window's height that takes. h: what the pages and it have together.
    pub fn pad_band(&self, h: f64) -> f64 { let list = (h * 0.22).clamp(130. * self.s, 230. * self.s).min(h * 0.5).round(); if self.listed() { list } else if self.m.pad.open && self.pad_low() { if self.pad_paper() { (h * 0.4).clamp((240. * self.s).min(h * 0.75), 400. * self.s).round() } else { (146. * self.s).min(h * 0.75).round().max(if self.lay.lane { list } else { 0. }) } } else { 0. } }
    /// A line on the paper is as wide as on a page, however small the paper is shown.
    pub fn pad_fat(&self) -> f32 { let f = self.m.pad.ink.w as f32 / PAPER; if f > 0. { (TRUE * self.s) as f32 / f } else { 1. } }
    // ---- the paper as a page
    pub fn pad_sheet(&self) -> Rect { let p = &self.m.pad; let k = p.ink.w as f32 / PAPER; let up = (p.off * k).round() as i32; Rect::new(p.ink.x, p.ink.y - up, p.ink.w, p.ink.h + up) }
    pub fn pad_size(&self) -> (f32, f32) { let r = self.pad_sheet(); (PAPER, r.h as f32 * PAPER / r.w.max(1) as f32) }
    /// What of it is seen.
    pub fn pad_view(&self) -> Rect { self.m.pad.ink }
    /// For the test: a place on it, in hundredths.
    pub fn pad_spot(&self, x: f64, y: f64) -> (f64, f64) { let r = self.m.pad.ink; (f64::from(r.x) + x / 100. * f64::from(r.w), f64::from(r.y) + y / 100. * f64::from(r.h)) }
    fn hand(&self) -> Vec<Line> { self.m.chosen.and_then(|i| self.mark(i)).and_then(|m| m.1).map_or(vec![], |m| m.hand) }

    /// Opens the comment of a mark, to be written: by hand where there is a pen, else on the keyboard.
    pub fn open_pad(&mut self, id: Id) {
        let Some((page, m, _)) = self.mark(id) else { return };
        if m.as_ref().is_none_or(|m| !takes(m)) { self.choose(Some(id), m.is_some()); return; }
        if !self.m.on { self.marking(true); if !self.m.on { return; } }
        let low = self.pad_low();
        if !low { self.lane_on(true); }
        self.choose(Some(id), false);
        let m = m.unwrap();
        let spare = std::mem::replace(&mut self.m.tool, Pen);
        let shots = std::mem::take(&mut self.m.pad.shots);
        self.m.pad = Pad { open: true, spare: Some(spare), shots, ..Default::default() };
        // the row of the tool that brought it goes first, it moves the pages, too
        self.settle_row();
        if low { self.pad_clear(); } else {
            let (r, b, (_, top, _, vh)) = (self.sheet(page), around(&m), self.view());
            let head = f64::from(r.y) + f64::from(b[1] * r.w as f32 / self.points(page).0);
            // on the height of its mark, higher where there is no room below
            self.m.pad.y = (head.min(top + vh - if self.pad_paper() { 380. } else { 130. } * self.s)).max(top + 44. * self.s) as i32;
        }
        self.m.noting = !self.pens && !cfg!(target_os = "android") && m.hand.is_empty();
        self.field();
        self.wake();
    }
    /// What is commented on stays in sight above the band.
    fn pad_clear(&mut self) {
        let Some((page, Some(m), _)) = self.m.chosen.and_then(|i| self.mark(i)) else { return };
        let (r, b, (_, top, _, vh)) = (self.sheet(page), around(&m), self.view());
        let f = r.w as f32 / self.points(page).0;
        let (head, foot) = (f64::from(r.y) + f64::from(b[1] * f), f64::from(r.y) + f64::from((b[1] + b[3]) * f));
        let by = (foot + 14. * self.s - top - vh).min(head - 14. * self.s - top);
        if by > 0. { let was = self.m.pad.back.map_or(self.y, |b| b.0); self.to = None; self.fling = None; self.y += by; self.hold(); self.m.pad.back = Some((was, self.y)); }
    }
    pub fn close_pad(&mut self) {
        if !self.m.pad.open { return; }
        self.say();
        let (id, fresh) = (self.m.chosen, self.m.pad.fresh);
        self.choose(None, false);
        if let Some((id, (_, Some(m), _))) = id.and_then(|i| Some((i, self.mark(i)?))) {
            // nothing was written: what was marked only for this goes, too, as if it had never been
            if let (Some(n), false) = (fresh, m.comment()) { if self.m.past.len() == n + 1 { self.undo(true); self.m.future.clear(); } else { self.remove(&[id].into()); } self.field(); return; }
            // a sign for a comment that was never written goes
            if matches!(m.what, What::Note { .. }) && !m.comment() { self.remove(&[id].into()); }
            // the lane is not there to show it
            else if m.comment() && !self.lay.lane && !matches!(m.what, What::Note { .. }) { self.message = tr("コメントをつけました。上の吹き出しのボタンで並べて見られます。").into(); }
        }
        self.field();
    }
    /// The mark is no longer the chosen one.
    pub fn pad_left(&mut self) { if std::mem::take(&mut self.m.pad.open) { if let Some((was, went)) = self.m.pad.back.take() { if (self.y - went).abs() < 1. { self.y = was; } } self.hold(); if let Some(t) = self.m.pad.spare.take() { self.m.tool = t; } self.m.spare = None; self.m.pad.wiped = None; self.wake(); } }
    /// The words now chosen, or a place, get a mark with an open comment.
    pub fn comment_chosen(&mut self) {
        let (n, steps) = (self.m.now.items.len(), self.m.past.len());
        self.mark_chosen();
        self.marked = None;
        if self.m.now.items.len() > n { let id = self.m.now.items[n].id; self.open_pad(Id::New(id)); self.m.pad.fresh = Some(steps); }
    }
    pub fn comment_last(&mut self) { if let Some(i) = self.m.now.items.last() { let id = Id::New(i.id); self.open_pad(id); } }
    pub fn in_lane(&self) -> bool { let (left, top, w, _) = self.view(); self.lane() > 0. && self.mouse.0 >= left + w && self.mouse.1 > top }
    /// The word at a place of a page.
    fn word_at(&self, page: usize, px: f32, py: f32) -> Option<(usize, usize)> {
        let (t, (w, h)) = (self.doc.as_ref()?.texts.get(&page)?, self.points(page));
        // the nearest, a line begins beside a word as often as on it
        let off = |b: &[f32; 4]| ((b[0] * w - px).max(px - b[2] * w).max(0.)).hypot((b[1] * h - py).max(py - b[3] * h).max(0.));
        let k = (0..t.chars.len()).filter(|&i| t.boxes[i][2] > t.boxes[i][0] && matches!(class(t.chars[i]), 1..=4)).map(|i| (off(&t.boxes[i]), i)).filter(|o| o.0 < 10.).min_by(|a, b| a.0.total_cmp(&b.0))?.1;
        let (mut a, mut b) = (k, k + 1);
        while a > 0 && class(t.chars[a - 1]) == class(t.chars[k]) { a -= 1; }
        while b < t.chars.len() && class(t.chars[b]) == class(t.chars[k]) { b += 1; }
        Some((a, b))
    }
    /// What a comment is tied to there: a mark that has none yet, else the word (it is marked), else the place itself.
    fn tied(&mut self, page: usize, px: f32, py: f32) -> Option<Id> {
        if let Some(id) = self.hit(page, px, py) { if self.mark(id).and_then(|m| m.1).is_some_and(|m| takes(&m) && !m.comment()) { return Some(id); } }
        let n = self.m.now.items.len();
        if let Some((a, b)) = self.word_at(page, px, py) { self.marked = Some(((page, a), (page, b))); self.mark_chosen(); self.marked = None; }
        if self.m.now.items.len() == n {
            let (pw, ph) = self.points(page);
            self.add(page, Mark { what: What::Note { x: px.min(pw - NOTE), y: py.min(ph - NOTE) }, c: self.colour(Note), s: String::new(), m: String::new(), own: String::new(), hand: vec![] });
        }
        self.m.now.items.last().map(|i| Id::New(i.id))
    }
    /// A line was drawn from the page into the lane: it goes, and a comment opens on what it began on.
    pub fn comment_led(&mut self, (page, px, py): (usize, f32, f32)) {
        self.undo(true);
        self.m.future.clear();
        let steps = self.m.past.len();
        if let Some(id) = self.tied(page, px, py) { self.open_pad(id); if self.m.past.len() > steps { self.m.pad.fresh = Some(steps); } }
        self.wake();
    }
    /// A card's line was pulled to another place: the comment belongs there from now on. One step to undo.
    pub fn tie(&mut self, n: usize) {
        let (x, y) = self.mouse;
        let (Some(id), Some(page)) = (self.m.pad.cards.get(n).copied(), self.page_at(x, y)) else { return };
        let Some((_, Some(was), _)) = self.mark(id) else { return };
        self.commit();
        self.choose(None, false);
        let (steps, (px, py)) = (self.m.past.len(), self.at(page, x, y));
        if self.hit(page, px, py) == Some(id) { return; }
        let Some(to) = self.tied(page, px, py) else { return };
        if let Some((_, Some(mut m), _)) = self.mark(to) { (m.s, m.hand) = (was.s.clone(), was.hand.clone()); self.change(to, m); }
        if matches!(was.what, What::Note { .. }) { self.remove(&[id].into()); } else { let mut m = was; (m.s, m.hand) = (String::new(), vec![]); self.change(id, m); }
        self.m.past.truncate(steps + 1);
        self.wake();
    }
    pub fn comment_at(&mut self, x: f64, y: f64) {
        let Some(page) = self.page_at(x, y) else { return };
        let (px, py) = self.at(page, x, y);
        if let Some(id) = self.hit(page, px, py) { self.open_pad(id); return; }
        self.comment_new(x, y);
    }
    fn comment_new(&mut self, x: f64, y: f64) {
        let Some(page) = self.page_at(x, y) else { return };
        let (px, py) = self.at(page, x, y);
        if !self.m.on { self.marking(true); if !self.m.on { return; } }
        let (pw, ph) = self.points(page);
        let id = self.add(page, Mark { what: What::Note { x: px.min(pw - NOTE), y: py.min(ph - NOTE) }, c: self.colour(Note), s: String::new(), m: String::new(), own: String::new(), hand: vec![] });
        self.open_pad(id);
    }

    /// A free place of the lane is touched: a comment on that height of the page.
    pub fn press_lane(&mut self, x: f64, y: f64) -> bool {
        let (left, top, vw, _) = self.view();
        if self.lane() == 0. || x < left + vw || y < top { return false; }
        if let Some(r) = self.on_screen().map(|i| self.sheet(i)).find(|r| f64::from(r.y) <= y && y < f64::from(r.y + r.h)) {
            // the sign stands at the page's edge; not on a mark that is there
            let far = (f64::from(NOTE) + 2.) * f64::from(r.w) / 600.;
            self.comment_new(f64::from(r.x + r.w) - far, y - 8. * self.s);
        }
        true
    }
    // ---- writing on it
    pub fn press_pad(&mut self, x: f64, y: f64) {
        // a hand that rests on it does nothing once there is a pen
        if self.pens && !self.pen && !self.fingers.is_empty() { return; }
        self.m.at = (x, y);
        self.m.out = None;
        self.settle_words();
        self.say();
        if self.m.noting { self.m.noting = false; self.field(); }
        self.m.doing = if self.m.tool == Eraser { Doing::Rub { page: PAD, cut: HashMap::new(), last: self.at(PAD, x, y) } } else {
            let (px, py) = self.at(PAD, x, y);
            let nib = self.nib();
            let v = if nib.is_some() { vec![if self.press.is_some() { ink::weigh(0.2, self.felt(), 0.) } else { 0.55 }] } else { vec![] };
            Doing::Ink { page: PAD, p: vec![px, py], v, w: self.thick(Pen) * self.pad_fat(), c: self.colour(Pen), soft: false, nib, steady: Steady::new(x / self.s, y / self.s), press: self.press.is_some(), rest: (Instant::now(), x, y), ruled: false }
        };
        if self.m.tool == Eraser { self.move_mark(x, y); }
        self.wake();
    }
    /// A finished line; it is a step to undo as any other.
    pub fn pad_line(&mut self, m: Mark) {
        let What::Ink { p, w, v, .. } = m.what else { return };
        self.set_hand(|l| l.push(Line { p, w, v, c: m.c }));
    }
    fn set_hand(&mut self, f: impl FnOnce(&mut Vec<Line>)) {
        self.say();
        let Some(id) = self.m.chosen else { return };
        if let Some((_, Some(mut m), _)) = self.mark(id) { f(&mut m.hand); self.change(id, m); }
    }
    /// The eraser goes from a to b: what is left of the lines, seen at once and kept when it is lifted.
    pub fn pad_rub(&mut self, a: (f32, f32), b: (f32, f32)) {
        let r = self.near(PAD, self.thick(Eraser).into());
        let whole = self.kept.marks.whole;
        let l = self.m.pad.wiped.take().unwrap_or_else(|| self.hand());
        self.m.pad.wiped = Some(l.into_iter().flat_map(|l| match ink::rub(&l.p, &l.v, l.w, a, b, r) {
            None => vec![l],
            Some(_) if whole => vec![],
            Some(q) => q.into_iter().map(|(p, v)| { let (p, v) = ink::thin(&p, &v, 0.04); Line { p, v, w: l.w, c: l.c.clone() } }).collect(),
        }).collect());
    }
    pub fn pad_rubbed(&mut self) { if let Some(l) = self.m.pad.wiped.take() { if l != self.hand() { self.set_hand(|h| *h = l); } } }
    pub fn act_pad(&mut self, what: Do) {
        match what {
            Do::Comment => self.comment_add(),
            Do::Lane => { self.close_pad(); let on = !self.lay.lane; self.lane_on(on); }
            Do::Card(i) => if let Some(id) = self.m.pad.cards.get(i).copied() { self.close_pad(); self.open_pad(id); },
            Do::PadPen(pen) => { if !std::mem::replace(&mut self.m.pad.sheet, true) && self.pad_low() { self.pad_clear(); } self.m.tool = if pen { Pen } else { Eraser }; }
            Do::PadShut => self.close_pad(),
            // the comments of all pages are needed: they are read while the list is open
            Do::Beside => { self.close_pad(); self.commit(); self.beside = true; if self.side != Some(Side::Notes) { self.set_side(Some(Side::Notes)); } if self.read_all() { self.beside_done(); } else { self.message = tr("ページを読んでいます…").into(); } }
            Do::PadType => { self.m.noting = true; self.field(); }
            // the comment goes; what was marked for it stays, unless it is only the sign of the comment
            Do::PadGone => if let Some((_, Some(m), _)) = self.m.chosen.and_then(|i| self.mark(i)) {
                let id = self.m.chosen.unwrap();
                self.m.note = Area::default();
                self.close_pad();
                if matches!(m.what, What::Note { .. }) { self.remove(&[id].into()); } else { self.change(id, Mark { s: String::new(), hand: vec![], ..m }); }
            },
            _ => {}
        }
        self.wake();
    }

    /// Another PDF in which everybody sees the comments, handwriting too: printed beside the pages (export.rs).
    pub fn beside_done(&mut self) {
        self.beside = false;
        self.auto_take(true);
        self.message.clear();
        self.wake();
        if self.blacks() { self.message = tr("墨消しの印があります。先に「墨消しして保存」してください。").into(); return; }
        let Some((path, sizes)) = self.doc.as_ref().map(|d| (d.path.clone(), d.sizes.clone())) else { return };
        let cards: Vec<Vec<crate::export::Card>> = (0..sizes.len()).map(|p| self.cards(p).into_iter().map(|c| crate::export::Card { at: c.at, words: c.words, hand: c.hand, colour: c.colour }).collect()).collect();
        if cards.iter().all(Vec::is_empty) { self.message = tr("コメントがまだありません。").into(); return; }
        let Some(to) = self.where_to(&path, tr("-コメントつき")) else { return };
        if to == path || to.exists() && path.canonicalize().ok() == to.canonicalize().ok() { self.message = tr("元のファイルは残します。別の名前にしてください。").into(); return; }
        let made = std::fs::read(self.source().unwrap_or(path.clone())).map_err(|e| e.to_string()).and_then(|b| self.with_marks(b)).and_then(|b| crate::export::beside(&b, &sizes, &cards, NOTO).or_else(|e| {
            // a file with a wrong table is written anew by PDFium first
            if e != "damaged" || self.m.dirty() { return Err(e); }
            crate::export::beside(&self.engine.copy().ok_or(e)?, &sizes, &cards, NOTO)
        }));
        self.message = match made.and_then(|b| replace(&to, &b).map_err(|e| e.to_string())) {
            Ok(()) => say!("書き出しました: {}", "Written: {}", to.file_name().unwrap_or_default().to_string_lossy()),
            Err(e) => say!("書き出せませんでした: {e}", "Could not write it: {e}"),
        };
    }
    // ---- drawing
    fn draw_hand(&mut self, c: &mut Canvas, l: &[Line], r: Rect, k: f32) {
        // the inks are made for white paper
        c.glow = self.dark;
        for l in l { self.draw_mark(c, &Mark { what: What::Ink { p: l.p.clone(), w: l.w, soft: false, v: l.v.clone() }, c: l.c.clone(), s: String::new(), m: String::new(), own: String::new(), hand: vec![] }, r, k); }
        c.glow = false;
    }
    fn cards(&self, page: usize) -> Vec<Card> {
        let one = |id: Option<Id>, m: &Mark, words: &str| Card { id, at: around(m), words: words.trim().into(), hand: m.hand.clone(), colour: rgb(&m.c) };
        let mut l: Vec<Card> = self.m.now.items.iter().filter(|i| i.page == page && takes(&i.mark) && (i.mark.comment() || self.m.pad.open && self.m.chosen == Some(Id::New(i.id)))).map(|i| one(Some(Id::New(i.id)), &i.mark, &i.mark.s)).collect();
        for o in self.m.old.get(&page).into_iter().flatten().filter(|o| !self.m.now.gone.contains(&(page, o.i))) {
            let words = self.m.now.said.get(&(page, o.i)).unwrap_or(&o.words);
            match &o.mark {
                Some(m) if takes(m) && !(words.trim().is_empty() && m.hand.is_empty()) => l.push(one(Some(Id::Old(page, o.i)), m, words)),
                // 3: a text of another program is on the page already
                None if o.kind != 3 && !words.trim().is_empty() => l.push(Card { id: Some(Id::Old(page, o.i)), at: o.area, words: words.trim().into(), hand: vec![], colour: 0x909090 }),
                _ => {}
            }
        }
        l.extend(self.m.seen.get(&page).into_iter().flatten().filter(|m| m.comment()).map(|m| one(None, m, &m.s)));
        l.sort_by(|a, b| a.at[1].total_cmp(&b.at[1]).then(a.at[0].total_cmp(&b.at[0])));
        l
    }
    /// The handwriting of a card as a picture, kept: it is there in every frame while the pages move.
    fn shot(&mut self, l: &[Line], w: i32, h: i32, back: u32) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut key = std::hash::DefaultHasher::new();
        (w, h, back, self.dark).hash(&mut key);
        for l in l { l.p.iter().chain(&l.v).for_each(|v| v.to_bits().hash(&mut key)); (l.w.to_bits(), &l.c).hash(&mut key); }
        let key = key.finish();
        if !self.m.pad.shots.contains_key(&key) {
            if self.m.pad.shots.len() > 200 { self.m.pad.shots.clear(); }
            let mut px = vec![back; (w * h) as usize];
            let mut c = Canvas { px: &mut px, w, h, clip: Rect::new(0, 0, w, h), night: false, glow: false };
            // from its first line on
            let k = w as f32 / PAPER;
            self.draw_hand(&mut c, l, Rect::new(0, -((high(l) - 8.) * k) as i32, w, h), k);
            self.m.pad.shots.insert(key, crate::pdf::Pic { w: w as usize, h: h as usize, px });
        }
        key
    }
    /// How high the words and the handwriting of a card are, so many lines at the most.
    fn card_tall(&self, card: &Card, inner: i32, most: (usize, i32)) -> (i32, i32) {
        let z = 13. * self.s as f32;
        let t: Vec<char> = card.words.chars().collect();
        let n = if t.is_empty() { 0 } else { broken(&t, inner as f32 / z, |c| self.words.step(c)).len().min(most.0) };
        let hand = if card.hand.is_empty() { 0 } else { (((low_of(&card.hand) - high(&card.hand) + 16.) * inner as f32 / PAPER) as i32).clamp((16. * self.s) as i32, most.1) };
        ((n as f32 * z * 1.5) as i32, hand)
    }
    fn draw_card(&mut self, c: &mut Canvas, k: &Colours, b: Rect, card: &Card, on: bool, (words, hand): (i32, i32)) {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let (inner, z) = (b.w - px(22.), 13. * s as f32);
        let t: Vec<char> = card.words.chars().collect();
        let rows = if t.is_empty() { vec![] } else { broken(&t, inner as f32 / z, |c| self.words.step(c)) };
        let n = (words as f32 / (z * 1.5)).round() as usize;
        let over = b.has(self.mouse.0, self.mouse.1);
        c.button(b, k.panel, if on { k.main } else if over { k.soft } else { k.line }, px(6.));
        c.fill(Rect::new(b.x + px(5.), b.y + px(8.), px(3.), b.h - px(16.)), card.colour);
        let (tx, ty) = (b.x + px(14.), b.y + px(8.));
        for (i, (a, e)) in rows.iter().take(n).enumerate() {
            let mut l: String = t[*a..*e].iter().collect();
            if i + 1 == n && rows.len() > n { l.pop(); l.push('…'); }
            self.words.base(c, &l, tx as f32, (ty as f32 + z * (1.5 * i as f32 + 1.1)) as i32, z, k.text);
        }
        if hand > 0 {
            let key = self.shot(&card.hand, inner, hand, k.panel);
            if let Some(q) = self.m.pad.shots.get(&key) { c.picture(Rect::new(tx, ty + words + if words > 0 { px(6.) } else { 0 }, inner, hand), q); }
        }
    }
    /// The button that begins a comment, in both places the same.
    fn draw_add(&mut self, c: &mut Canvas, k: &Colours, x: i32, mid: i32) -> i32 { let on = self.m.adding.is_some(); self.small(c, k, x, mid, tr("＋ コメント"), Do::Comment, on) }
    fn hint(&self) -> &'static str { if self.m.adding.is_some() { tr("付けたい文をなぞるか、付けたい所を突いてください。") } else { tr("「＋ コメント」を押して、文をなぞるか、付けたい所を突くと書けます。") } }
    /// The comments of the pages in sight, at the foot of a narrow window.
    pub fn draw_list(&mut self, c: &mut Canvas, k: &Colours) {
        if !self.listed() { return; }
        self.m.pad.cards.clear();
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let all = self.list_place();
        c.fill(all, k.back);
        c.fill(Rect::new(0, all.y, all.w, px(2.)), k.main);
        self.buttons.push((all, Do::List));
        let (x, w, mid, z) = (px(12.), all.w - px(24.), all.y + px(22.), 13. * s as f32);
        let from = x + self.draw_add(c, k, x, mid);
        let clip = c.clip;
        let place = Rect::new(0, all.y + px(42.), all.w, (all.h - px(42.)).max(0));
        let (mut y, mut any) = (place.y - self.m.pad.list.0 as i32, false);
        c.clip = place.within(clip);
        for page in self.on_screen() {
            for card in self.cards(page) {
                any = true;
                let tall = self.card_tall(&card, w - px(22.), (3, px(110.)));
                let h = px(16.) + (tall.0 + tall.1 + if tall.0 > 0 && tall.1 > 0 { px(6.) } else { 0 }).max(px(18.));
                let b = Rect::new(x, y, w, h);
                y += h + px(6.);
                if b.y > place.y + place.h || b.y + b.h < place.y { continue; }
                self.draw_card(c, k, b, &card, card.id.is_some() && card.id == self.m.chosen, tall);
                if let Some(id) = card.id { self.buttons.push((b.within(place), Do::Card(self.m.pad.cards.len()))); self.m.pad.cards.push(id); }
            }
        }
        c.clip = clip;
        self.m.pad.list.1 = f64::from(y - place.y) + self.m.pad.list.0;
        // the pages were turned: fewer comments than before
        let most = (self.m.pad.list.1 - f64::from(place.h)).max(0.);
        if self.m.pad.list.0 > most { self.m.pad.list.0 = most; self.wake(); }
        if !any || self.m.adding.is_some() {
            let t: Vec<char> = self.hint().chars().collect();
            let (x, room) = if any { (from + px(12.), all.w - from - px(20.)) } else { (x + px(4.), w - px(8.)) };
            for (i, (a, e)) in broken(&t, room as f32 / z, |c| self.words.step(c)).iter().enumerate() { let y = if any { mid + (z * 0.36) as i32 } else { place.y + px(18.) }; self.words.base(c, &t[*a..*e].iter().collect::<String>(), x as f32, y + (z * 1.5 * i as f32) as i32, z, k.soft); if any { break; } }
        }
    }
    pub fn draw_lane(&mut self, c: &mut Canvas, k: &Colours) {
        self.m.pad.cards.clear();
        if self.lane() == 0. { return; }
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let (left, top, vw, vh) = self.view();
        let lane = Rect::new((left + vw) as i32, top as i32, (self.size.0 - left - vw) as i32 + 1, vh as i32 + 1);
        let all = c.clip;
        c.clip = Rect::new(left as i32, top as i32, vw as i32 + lane.w, lane.h).within(all);
        c.fill(lane, k.back);
        let (x, w) = self.card_place();
        let (inner, z) = (w - px(22.), 13. * s as f32);
        // above them, always there: a new one
        let head = lane.y + px(44.);
        let (mut y, mut any) = (head, false);
        let open = self.m.pad.open && !self.pad_low();
        for page in self.on_screen() {
            let r = self.sheet(page);
            let f = r.w as f32 / self.points(page).0;
            for card in self.cards(page) {
                any = true;
                let on = card.id.is_some() && card.id == self.m.chosen;
                let mark = Rect::new(r.x + (card.at[0] * f) as i32, r.y + (card.at[1] * f) as i32, (card.at[2] * f) as i32, (card.at[3] * f) as i32);
                let (words, hand) = self.card_tall(&card, inner, (LINES, px(TALL)));
                let h = px(16.) + (words + hand + if words > 0 && hand > 0 { px(6.) } else { 0 }).max(px(18.));
                let mut b = Rect::new(x, y.max(mark.y), w, h);
                // it is open and written on: drawn by draw_pad, the others go below it
                if open && on { b = self.m.pad.at; }
                y = b.y + b.h + px(7.);
                if b.y > lane.y + lane.h || b.y + b.h < lane.y { if let Some(id) = card.id { self.m.pad.cards.push(id); } else { continue; } continue; }
                // from the mark to its card
                let (from, to) = ((mark.x + mark.w, mark.y + mark.h.min(px(18.)) / 2), (b.x, b.y + px(12.)));
                let col = if on { k.main } else { k.line };
                c.line(&[(from.0 as f32, from.1 as f32), (lane.x as f32 - 6. * s as f32, from.1 as f32), (to.0 as f32, to.1 as f32)], if on { 1.6 } else { 1. } * s as f32, col, false);
                if open && on { continue; }
                self.draw_card(c, k, b, &card, on, (words, hand));
                if let Some(id) = card.id { self.buttons.push((b, Do::Card(self.m.pad.cards.len()))); self.m.pad.cards.push(id); }
            }
        }
        // a line on its way: from the page to here, or from a card to the page
        let (mx, my) = (self.mouse.0 as f32, self.mouse.1 as f32);
        if let (Some((_, at)), Some(false)) = (self.m.lead, self.m.out) {
            let on = self.in_lane();
            if on { c.frame(Rect::new(x, lane.y, w, lane.h), k.main, px(2.)); }
            c.line(&[(at.0 as f32, at.1 as f32), (mx, my)], 2. * s as f32, if on { k.main } else { k.soft }, false);
            if on { let t = tr("離すとコメント"); let w = self.words.wide(t, z) as i32 + px(18.); let b = Rect::new((mx as i32 + px(14.)).min(lane.x + lane.w - w - px(4.)), my as i32 - px(36.), w, px(28.)); c.button(b, k.main, k.main, px(7.)); self.words.put(c, t, (b.x + px(9.)) as f32, b.y + b.h / 2, z, 0xffffff); any = true; }
        }
        if let Drag::Link(n, fx, fy) = self.drag {
            if let Some(b) = self.buttons.iter().find(|b| b.1 == Do::Card(n)).map(|b| b.0).filter(|_| (f64::from(mx) - fx).hypot(f64::from(my) - fy) >= 8. * self.s) {
                c.line(&[(b.x as f32, (b.y + px(12.)) as f32), (mx, my)], 2. * s as f32, k.main, false);
                c.button(Rect::new(mx as i32 - px(5.), my as i32 - px(5.), px(10.), px(10.)), k.main, k.main, px(5.));
            }
        }
        c.fill(Rect::new(lane.x, lane.y, lane.w, px(40.)), k.back);
        self.buttons.push((Rect::new(lane.x, lane.y, lane.w - px(ROLL), px(40.)), Do::List));
        self.draw_add(c, k, x, lane.y + px(22.));
        if !any || self.m.adding.is_some() && !self.m.pad.open {
            let t: Vec<char> = self.hint().chars().collect();
            for (i, (a, e)) in broken(&t, w as f32 / z, |c| self.words.step(c)).iter().enumerate() { self.words.base(c, &t[*a..*e].iter().collect::<String>(), x as f32, lane.y + px(58.) + (z * 1.6 * i as f32) as i32, z, k.soft); }
        }
        c.clip = all;
    }
    pub fn draw_pad(&mut self, c: &mut Canvas, k: &Colours) {
        if !self.m.pad.open { return; }
        let Some((_, Some(_), _)) = self.m.chosen.and_then(|i| self.mark(i)) else { self.pad_left(); return };
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let (_, top, _, vh) = self.view();
        let (low, bottom) = (self.pad_low(), (top + vh) as i32);
        let edge = px(if low { 12. } else { 8. });
        let w = if low { px(620.).min(self.size.0 as i32) } else { self.card_place().1 };
        let inner = w - 2 * edge;
        let f = inner as f32 / PAPER;
        let z = if low { 15. } else { 13. } * s as f32;
        // the words: one line until there are more
        let (t, caret) = self.m.note.shown();
        self.m.pad.wide = (inner - px(16.)) as f32 / z;
        let rows = broken(&t, self.m.pad.wide, |c| self.words.step(c));
        let most = if low { 3 } else { 8 };
        let paper = self.pad_paper();
        let words = (rows.len().min(most).max(if paper { 1 } else { 3 }) as f32 * z * 1.5) as i32 + px(12.);
        // in the card what ends it stands below, there is no room beside the tools
        let (head, foot) = (px(if low { 46. } else if paper { 40. } else { 8. }), if low { 0 } else { px(36.) });
        let hand = self.m.pad.wiped.clone().unwrap_or_else(|| self.hand());
        let fixed = head + words + px(if paper { 20. } else { 6. }) + foot;
        let band = if low { (self.size.1 - self.covered) as i32 - bottom } else { 0 };
        let least = if low { (band - fixed).max(px(60.)) } else { px(210.) };
        // longer than what is written; it never gets shorter under the hand
        let tall = (low_of(&hand) + 60. * s as f32 / f).max(least as f32 / f).max(self.m.pad.tall);
        self.m.pad.tall = tall;
        let end = bottom - px(6.);
        let y = if low { bottom } else { self.m.pad.y.min(end - fixed - if paper { px(60.) } else { 0 }).max(top as i32 + px(44.)) };
        let seen = if !paper { 0 } else if low { least } else { ((tall * f) as i32).min(end - y - fixed).max(px(60.)) };
        let b = if low { Rect::new((self.size.0 as i32 - w) / 2, y, w, band) } else { Rect::new(self.card_place().0, y, w, fixed + seen) };
        if low {
            let all = Rect::new(0, y, self.size.0 as i32, band + 1);
            c.fill(all, k.panel);
            c.fill(Rect::new(0, y, all.w, px(2.)), k.main);
            self.buttons.push((all, Do::List));
        } else {
            c.button(Rect::new(b.x - 1, b.y - 1, b.w + 2, b.h + 2), k.main, k.main, px(9.));
            c.button(b, k.panel, k.panel, px(8.));
            self.buttons.push((b, Do::List));
        }
        // the cards below it make room for it
        if std::mem::replace(&mut self.m.pad.at, b) != b { if let Some(w) = &self.window { w.request_redraw(); } self.calm.set(false); }
        let mid = b.y + head / 2;
        let rub = self.m.tool == Eraser;
        let mut x = b.x + edge;
        if !paper { let t = tr("手書き"); self.small(c, k, x, if low { mid } else { b.y + b.h - foot / 2 - px(2.) }, t, Do::PadPen(true), false); }
        if paper { for (t, d, on) in [(Pen, Do::PadPen(true), !rub), (Eraser, Do::PadPen(false), rub)] {
            let q = Rect::new(x, mid - px(15.), px(32.), px(30.));
            c.flat(q, on, q.has(self.mouse.0, self.mouse.1), k, px(7.));
            self.icon(c, t, ((q.x + q.w / 2) as f32, mid as f32), if on { k.ink } else { k.soft });
            self.buttons.push((q, d));
            x += px(33.);
        }
        { let q = Rect::new(x, mid - px(15.), px(30.), px(30.)); c.flat(q, false, q.has(self.mouse.0, self.mouse.1), k, px(7.)); icons::draw(c, 0.9 * s as f32, Do::SketchBack, ((q.x + q.w / 2) as f32, mid as f32), k.soft); self.buttons.push((q, Do::Undo)); x += px(36.); }
        if !rub { let all = c.clip; c.clip = b.within(all); self.pen_dots(c, k, x, mid); c.clip = all; } }
        let (mut r, at) = (b.x + b.w - edge, if low { mid } else { b.y + b.h - foot / 2 - px(2.) });
        for (t, d, on) in [(tr("閉じる"), Do::PadShut, true), (tr("削除"), Do::PadGone, false)] { r -= self.words.wide(t, 14. * s as f32) as i32 + px(18.); self.small(c, k, r, at, t, d, on); r -= px(5.); }
        // typed
        let q = Rect::new(b.x + edge, b.y + head, inner, words);
        c.button(q, k.back, if self.m.noting { k.main } else { k.line }, px(4.));
        let all = c.clip;
        c.clip = q.within(all);
        let to = (q.x as f32 + 8. * s as f32, q.y as f32 + 6. * s as f32);
        if t.is_empty() && !self.m.noting { self.words.base(c, tr("文字で書く"), to.0, (to.1 + z * 1.08) as i32, z, k.soft); }
        else {
            // the line with the caret stays in sight
            let line = rows.iter().rposition(|r| r.0 <= caret).unwrap_or(0).saturating_sub(most - 1);
            let at = write_rows(c, &mut self.words, &t, &rows, if self.m.noting { caret } else { usize::MAX }, (to.0, to.1 - line as f32 * z * 1.5), z, z * 1.5, 1.08, k.text, self.m.noting && self.m.note.all);
            if self.m.noting { self.m.caret = Some(at); }
        }
        c.clip = all;
        self.buttons.push((q, Do::PadType));
        // by hand
        if !paper { self.m.pad.ink = Rect::default(); return; }
        let r = Rect::new(q.x, q.y + q.h + px(8.), inner, seen);
        self.m.pad.ink = r;
        self.m.pad.off = (tall - seen as f32 / f).max(0.);
        c.button(Rect::new(r.x - 1, r.y - 1, r.w + 2, r.h + 2), k.panel, k.line, px(4.));
        c.clip = r.within(all);
        let sheet = self.pad_sheet();
        // lines some 10 mm apart, whatever the paper's size
        let step = 42. * s as f32;
        for i in 1..=(tall * f / step) as i32 { c.fill(Rect::new(r.x + px(10.), sheet.y + (i as f32 * step) as i32, r.w - px(20.), 1), if self.dark { 0x33373e } else { 0xeceff3 }); }
        if hand.is_empty() && self.inking() != Some(PAD) { self.words.base(c, tr("ここに手書きできます"), (r.x + px(14.)) as f32, r.y + step as i32 - px(8.), z, k.soft); }
        self.draw_hand(c, &hand, sheet, f);
        if self.rubbing() == Some(PAD) { self.draw_ring(c); }
        c.clip = all;
        self.buttons.push((r, Do::Pad));
    }
}
