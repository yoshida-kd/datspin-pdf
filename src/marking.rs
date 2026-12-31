//! Marks on the pages: highlighter, underline, pen, eraser, text, notes. Until they are saved they lie over the pages'
//! pictures; marks.rs then writes them into the PDF as its standard annotations.
//! In points of the page as shown, from its top left.
use super::*;
#[path = "comments.rs"]
mod comments;
pub use comments::{Pad, PAD};
#[path = "sketch.rs"]
mod sketch;
pub use sketch::{Sketch, SKETCH};
use crate::area::{lines as broken, Area};
use crate::ink::{self, Steady};
use crate::marks::{self, Change, Mark, What, BASE, LINE, NOTE};
use crate::layers::{self, Layers};
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

pub const ROW: f64 = 44.;
const SOFT: [&str; 5] = ["#ffe14d", "#9be37a", "#7fd4ff", "#ffa8c9", "#ffbe6b"];
const HARD: [&str; 5] = ["#17181a", "#e0312d", "#1f6fd6", "#1e8f4e", "#f08a00"];
/// The colours that stand ready, in an order that never changes by itself (the user, 2026-12-29): black, red, blue, green, orange as on a
/// pen of many colours, until the person puts others there or moves them.
#[derive(Serialize, Deserialize, Clone)]
pub struct Rows(Vec<String>, Vec<String>);
impl Default for Rows { fn default() -> Rows { let l = |a: &[&str]| a.iter().map(|c| c.to_string()).collect(); Rows(l(&HARD), l(&SOFT)) } }
/// How many at the most.
const MANY: usize = 9;
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub enum Tool { #[default] Select, Highlight, Underline, Pen, Eraser, Text, Note, Loop, Strike, Black, Seal,
    // the alias: settings written by a trial version that had stamps
    #[serde(alias = "Stamp")] Shape }
impl Tool { pub fn name(self) -> &'static str { TOOLS.iter().find(|t| t.0 == self).map_or("", |x| tr(x.1)) } }
/// How a marker goes: along the words (a straight line where there are none), always straight, as the hand goes.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
pub enum Along { #[default] Words, Straight, Free }
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
pub enum Form { #[default] Line, Arrow, Box, Round }
use Tool::*;
/// The tools: name, key.
/// Behind a text: nothing, white, or a light colour.
const GROUNDS: [&str; 5] = ["", "#ffffff", "#fff3b0", "#dcf3d2", "#dbeaff"];
pub const TOOLS: [(Tool, &str, &str); 12] = [(Select, "選ぶ", "V"), (Loop, "囲んで選ぶ", "L"), (Highlight, "蛍光ペン", "H"), (Underline, "下線", "U"), (Strike, "取り消し線", "K"), (Pen, "ペン", "P"), (Shape, "図形", "S"), (Eraser, "消しゴム", "E"), (Text, "文字", "T"), (Note, "付箋", "N"), (Seal, "印影・署名", "I"), (Black, "墨消し", "B")];
fn sizes(t: Tool) -> &'static [(f32, &'static str)] {
    match t { Shape => &[(0.6, "極細"), (1., "細"), (1.6, "中"), (3., "太")], Highlight => &[(8., "細"), (14., "中"), (24., "太")], Pen => &[(0.6, "極細"), (1., "細"), (1.6, "中"), (3., "太")], Text => &[(10., "10"), (14., "14"), (20., "20"), (28., "28")],
        // the eraser's radius, in CSS pixels
        Eraser => &[(5., "小"), (11., "中"), (24., "大")], _ => &[] }
}
/// Is the tool to be had? Seals and signatures are not, for now (the user, 2026-12-31); those in a file are shown and moved as before.
fn offered(t: Tool) -> bool { t != Seal }
/// From this width on everything is in one bar; how much of it is kept for the settings.
const ONE: f64 = 900.;
pub const SETS: f64 = 350.;
/// The nibs that stand in the bar, by their code and the letters on them. ink::NIBS has more: one more line here shows another
/// (the user, 2026-12-31: four, more may come).
pub const SHOWN: [(&str, &str); 4] = [("ef", "EF"), ("f", "F"), ("m", "M"), ("b", "B")];
/// What takes the place of one that was chosen before and is not shown.
fn shown(code: &str) -> &'static str {
    SHOWN.iter().map(|s| s.0).find(|s| *s == code).unwrap_or(match code { "bb" | "brush" | "stub" | "music" => "b", "mf" | "soft-m" => "m", _ => "f" })
}
/// The colour and size last taken for each tool.
impl Default for Taken { fn default() -> Taken { Taken { colour: BTreeMap::new(), size: BTreeMap::new(), whole: false, nib: fine(), own: BTreeMap::new(), hand: ink::HAND, last: Pen, now: BTreeMap::new(), now_note: BTreeMap::new(), rows: Default::default(), form: Form::Line, along: Along::Words, seal: String::new(), seal_wide: BTreeMap::new() } } }
#[derive(Serialize, Deserialize, Clone)]
pub struct Taken { colour: BTreeMap<Tool, usize>, size: BTreeMap<Tool, usize>,
    /// the pen is as wide everywhere; the eraser takes whole lines
    #[serde(default)] whole: bool,
    /// the nib's code; none: a ball pen, as wide everywhere
    #[serde(default = "fine")] nib: Option<String>,
    /// the tool a pen writes with where none was chosen; each tool's colour; the colours that stand ready, for lines and for markers
    #[serde(default = "pen")] last: Tool, #[serde(default)] now: BTreeMap<Tool, String>, #[serde(default)] now_note: BTreeMap<Tool, String>, #[serde(default)] rows: Rows,
    /// how hard the pen is usually pressed
    #[serde(default = "usual")] hand: f32,
    /// a colour of one's own for a tool (the sixth)
    #[serde(default)] own: BTreeMap<Tool, String>, #[serde(default)] form: Form, #[serde(default)] pub along: Along,
    /// the seal last used, and how wide each was last
    #[serde(default)] pub seal: String, #[serde(default)] pub seal_wide: BTreeMap<String, f32> }
fn pen() -> Tool { Pen }
fn usual() -> f32 { ink::HAND }
fn fine() -> Option<String> { Some("f".into()) }

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Id { New(u64), Old(usize, usize) }
#[derive(Clone)]
struct Item { id: u64, page: usize, mark: Arc<Mark> }
/// What was done since the last save. Never changed in place: undo keeps the earlier ones.
#[derive(Clone, Default)]
struct State { n: u64, items: Vec<Item>, gone: BTreeSet<(usize, usize)>, said: BTreeMap<(usize, usize), String> }
/// A page's changes, its new marks still to be put into words.
pub struct Draft { now: String, add: Vec<Arc<Mark>>, change: Change }
impl Draft {
    pub fn change(self) -> Change {
        let Draft { now, add, mut change } = self;
        let (w, h) = (change.w, change.h);
        change.add = add.iter().map(|m| { let own = marks::ascii(&serde_json::json!({ "v": 1, "m": now, "w": w, "h": h, "mark": **m }).to_string()); Mark { m: now.clone(), own, ..(**m).clone() } }).collect();
        change
    }
}
/// How often a line is evened out.
const EVEN: usize = 2;
/// How many steps can be undone.
const STEPS: usize = 1000;
/// An annotation in the file: one made here, or another program's.
struct Old { i: usize, mark: Option<Mark>, kind: i32, area: [f32; 4], words: String }
enum Doing { Nothing, Ink { page: usize, p: Vec<f32>, v: Vec<f32>, w: f32, c: String, soft: bool, nib: Option<&'static ink::Nib>, steady: Steady, press: bool, rest: (Instant, f64, f64), ruled: bool },
    /// the width of a text's lines, by the grip at its right
    Widen { id: Id, page: usize, mark: Mark, now: Option<Mark> },
    /// cut: the lines the eraser has touched, and what is left of each
    Rub { page: usize, cut: HashMap<Id, Vec<Arc<Mark>>>, last: (f32, f32) }, Move { id: Id, page: usize, mark: Mark, from: (f32, f32), now: Option<Mark>, again: bool }, Words,
    /// a loop around marks; the marks chosen by it carried along; a figure from one corner to the other
    Loop { page: usize, p: Vec<f32> }, Carry { page: usize, from: (f32, f32), by: (f32, f32) }, Shape { page: usize, a: (f32, f32), b: (f32, f32) } }
/// A text being written on the page.
struct Edit { id: Option<Id>, page: usize, x: f32, y: f32, size: f32, c: String, was: String, area: Area, wide: f32, bg: String }
impl Edit {
    fn room(&self, page: f32) -> f32 { if self.wide > 0. { self.wide.min(page - self.x) } else { page - self.x - 4. }.max(self.size * 2.) }
    fn mark(&self, s: &str, font: &Words, page: f32) -> Mark {
        let mut m = Mark { what: What::Text { x: self.x, y: self.y, w: 0., h: 0., size: self.size, lines: vec![], wide: self.wide, bg: self.bg.clone() }, c: self.c.clone(), s: s.into(), m: String::new(), own: String::new(), hand: vec![] };
        relay(font, &mut m, page);
        m
    }
}

pub struct Marking {
    pub on: bool, pub tool: Tool, now: State, past: Vec<State>, future: Vec<State>, count: u64, old: HashMap<usize, Vec<Old>>,
    pub chosen: Option<Id>, note: Area, noting: bool, edit: Option<Edit>, doing: Doing,
    turn: u64, need: HashMap<usize, u64>, leaving: HashMap<usize, Vec<Arc<Mark>>>, pub layers: Layers, pub pad: Pad, pub seen: HashMap<usize, Vec<Arc<Mark>>>, pub held: Option<std::thread::JoinHandle<Option<Vec<u8>>>>,
    /// words that were still being made when the text was closed, and when
    pub had: Option<(String, Instant)>,
    pub locked: bool, pub font: Words, pub caret: Option<Rect>, pub warned: bool, spare: Option<Tool>, /* what is in the file already; the first state; since when something waits; not for this file */ pub filed: Option<(u64, HashMap<u64, Arc<Mark>>)>, pub base: Option<crate::auto::Base>, pub stir: Option<(u64, Instant, Instant)>, pub no_auto: bool, /* the engine reads the copy: asked for, done */ pub apart: Option<bool>, /* the second row is there */ /* the pen took the tool by itself; reading was chosen with it; the other tools are shown */ pub by_pen: bool, pub chose: bool, pub kit: bool, /* a comment is about to be put somewhere; what was written with before */ pub adding: Option<Tool>, /* the width can be changed a little */ /* the colour that is being changed */ slot: Option<usize>, /* where the hand was last; it left the paper (the comment's) while it writes; the pressure of this stroke, added up */ pub at: (f64, f64), pub out: Option<bool>, /* a line went from there (page, points) over the edge (window) */ pub lead: Option<((usize, f32, f32), (f64, f64))>, felt: (f32, f32), group: HashSet<Id>,
    /// a table of colours is open: for what is chosen, or for the tool
    palette: Option<bool>,
    pub forms: crate::forms::Forms,
    /// the marks of all pages for the list at the side, and what it was made of
    pub list: Vec<crate::listing::Row>, pub listed: (u64, u64, usize),
}
pub static NOTO: &[u8] = include_bytes!("../assets/fonts/NotoSansJP-Regular.otf");
impl Marking {
    pub fn new() -> Marking {
        Marking { on: false, tool: Select, now: State::default(), past: vec![], future: vec![], count: 0, old: HashMap::new(), chosen: None, note: Area::default(), noting: false, edit: None, doing: Doing::Nothing,
            turn: 0, need: HashMap::new(), leaving: HashMap::new(), layers: Layers::default(), pad: Pad::default(), seen: HashMap::new(), held: None, locked: false, had: None, filed: None, base: None, stir: None, no_auto: false, apart: None, by_pen: false, chose: false, kit: false, adding: None, slot: None, at: (0., 0.), out: None, lead: None, felt: (0., 0.), font: Words::of(NOTO), caret: None, warned: false, spare: None, group: HashSet::new(), palette: None, forms: Default::default(), list: vec![], listed: (0, 0, usize::MAX) }
    }
    pub fn dirty(&self) -> bool { self.now.n != 0 || self.forms.dirty() }
    pub fn typing(&self) -> bool { self.edit.is_some() || self.noting || self.forms.typing() }
    /// Some page read so far has marks.
    pub fn marked(&self) -> bool { !self.now.items.is_empty() || self.old.values().any(|l| !l.is_empty()) }
    /// A text, a note or a field is being written.
    pub fn drafting(&self) -> bool { self.edit.as_ref().is_some_and(|e| e.area.string().trim_end() != e.was) || self.noting && self.chosen.is_some() || self.forms.typing() }
    /// Something small is open over the page.
    pub fn popped(&self) -> bool { self.kit || self.palette.is_some() || self.chosen.is_some() || !self.group.is_empty() || self.edit.is_some() || self.pad.open }
    /// All that was made here since the file was opened, as a file has it.
    pub fn all_made(&self) -> Vec<(usize, Mark)> { self.now.items.iter().map(|i| (i.page, Mark { m: String::new(), own: String::new(), ..(*i.mark).clone() })).collect() }
    pub fn took_away(&self) -> bool { !self.now.gone.is_empty() || !self.now.said.is_empty() }
    pub fn now_len(&self) -> usize { self.now.items.len() }
    /// The marks made here, by their numbers.
    pub fn arcs(&self) -> HashMap<u64, Arc<Mark>> { self.now.items.iter().map(|i| (i.id, i.mark.clone())).collect() }
    pub fn trace(&self, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        self.now.n.hash(h);
        if let Some(e) = &self.edit { e.area.string().hash(h); }
        if self.noting { self.note.string().hash(h); }
        self.forms.values().hash(h);
    }
    pub fn needs(&self, page: usize) -> u64 { self.need.get(&page).copied().unwrap_or(0) }
    /// The page's picture has the saved marks in it.
    pub fn arrived(&mut self, page: usize) { self.layers.drop_page(page); self.leaving.remove(&page); self.forms.arrived(page); }
    /// Another file, or this one read again (`stay`: just saved, its marks shown until each page is drawn with them).
    pub fn anew(&mut self, stay: bool) {
        self.leaving.clear();
        self.layers.clear();
        if !stay { self.seen.clear(); }
        self.forms.anew(stay);
        if stay { for i in &self.now.items { self.leaving.entry(i.page).or_default().push(if matches!(i.mark.what, What::Black { .. }) { Arc::new(Mark { c: "#000000".into(), ..(*i.mark).clone() }) } else { i.mark.clone() }); } }
        self.now = State::default();
        self.past.clear();
        self.future.clear();
        self.old.clear();
        self.need.clear();
        (self.chosen, self.edit, self.held, self.noting, self.warned) = (None, None, None, false, false);
        (self.filed, self.base, self.stir, self.no_auto, self.apart) = (None, None, None, false, None);
        self.doing = Doing::Nothing;
        self.group.clear();
        self.palette = None;
    }
}

/// The line being drawn as the last frame showed it: its points, is it a straight one, where its end was, and all of it.
#[derive(Clone)]
pub struct Wet { real: usize, line: bool, place: Rect, all: Rect }
/// A window while it is written on: as it is without the line, and the line in the last frame, with the window's and the page's
/// size and place then.
#[derive(Default)]
pub struct Film { pub under: Vec<u32>, pub wet: Option<((i32, i32, Rect), Wet)>, /** the line is finished, but not yet in `under` */ pub done: bool }
impl Film {
    /// The finished line becomes part of what is under the next one. false: the window is not the one it was drawn in.
    pub fn settle(&mut self, c: &Canvas) -> bool {
        self.done = false;
        let Some(((w, h, _), o)) = self.wet.take() else { return false };
        if (w, h) != (c.w, c.h) || self.under.len() != c.px.len() { return false; }
        let r = o.all.with(o.place).within(Rect::new(0, 0, w, h));
        for y in r.y..r.y + r.h { let (a, b) = ((y * w + r.x) as usize, (y * w + r.x + r.w) as usize); self.under[a..b].copy_from_slice(&c.px[a..b]); }
        true
    }
}
/// A line being drawn, out of the way for a moment.
pub struct Held(Doing);
fn rgb(c: &str) -> u32 { c.strip_prefix('#').and_then(|h| u32::from_str_radix(h, 16).ok()).unwrap_or(0) }
fn kind(m: &Mark) -> Tool { match &m.what { What::Highlight { .. } | What::Ink { soft: true, .. } => Highlight, What::Underline { .. } => Underline, What::Strike { .. } => Strike, What::Ink { .. } => Pen, What::Text { .. } => Text, What::Note { .. } => Note, What::Black { .. } => Black, What::Seal { .. } => Seal } }
/// Around several boxes: x0, y0, x1, y1
fn corners(l: impl Iterator<Item = [f32; 4]>) -> [f32; 4] { marks::around(l.flat_map(|b| [(b[0], b[1]), (b[0] + b[2], b[1] + b[3])]), 0.) }
/// x, y, width, height
fn around(m: &Mark) -> [f32; 4] {
    let of = |p: &mut dyn Iterator<Item = (f32, f32)>, by: f32| { let r = marks::around(p, by); [r[0], r[1], r[2] - r[0], r[3] - r[1]] };
    match &m.what {
        What::Highlight { q } | What::Underline { q } | What::Strike { q } | What::Black { q } => of(&mut q.iter().flat_map(|q| [(q[0], q[1]), (q[0] + q[2], q[1] + q[3])]), 0.),
        What::Ink { p, w, v, .. } => of(&mut p.chunks_exact(2).map(|c| (c[0], c[1])), v.iter().fold(*w, |a, b| a.max(*b)) / 2.),
        What::Text { x, y, w, h, bg, .. } => { let by = if bg.is_empty() { 0. } else { marks::PAD }; [x - by, y - by, w + 2. * by, h + 2. * by] }
        What::Note { x, y } => [*x, *y, NOTE, NOTE],
        What::Seal { x, y, w, h, .. } => [*x, *y, *w, *h],
    }
}
fn inside(b: [f32; 4], x: f32, y: f32, by: f32) -> bool { x >= b[0] - by && x <= b[0] + b[2] + by && y >= b[1] - by && y <= b[1] + b[3] + by }
fn touches(m: &Mark, x: f32, y: f32, by: f32) -> bool {
    if !inside(around(m), x, y, by) { return false; }
    match &m.what {
        What::Highlight { q } | What::Underline { q } | What::Strike { q } | What::Black { q } => q.iter().any(|q| inside([q[0], q[1], q[2], q[3]], x, y, by)),
        What::Ink { p, w, .. } => {
            let far = (w / 2. + by).powi(2);
            let at = |i: usize| (p[2 * i], p[2 * i + 1]);
            let n = p.len() / 2;
            (0..n).any(|i| {
                let ((ax, ay), (bx, by)) = (at(i), at((i + 1).min(n - 1)));
                let (dx, dy) = (bx - ax, by - ay);
                let l = dx * dx + dy * dy;
                let f = if l > 0. { (((x - ax) * dx + (y - ay) * dy) / l).clamp(0., 1.) } else { 0. };
                (ax + f * dx - x).powi(2) + (ay + f * dy - y).powi(2) <= far
            })
        }
        _ => true,
    }
}
fn k_soft(dark: bool) -> u32 { if dark { DARK.soft } else { LIGHT.soft } }
/// Is a point inside a closed line?
fn within(p: &[f32], x: f32, y: f32) -> bool {
    let n = p.len() / 2;
    (0..n).filter(|&i| { let ((ax, ay), (bx, by)) = ((p[2 * i], p[2 * i + 1]), (p[2 * ((i + 1) % n)], p[2 * ((i + 1) % n) + 1])); (ay > y) != (by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax }).count() % 2 == 1
}
/// The other corner so that a box is a square, a round a circle, a line level, upright or halfway.
fn square(f: Form, a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    if matches!(f, Form::Box | Form::Round) { let l = dx.abs().max(dy.abs()); return (a.0 + l.copysign(dx), a.1 + l.copysign(dy)); }
    let (l, t) = (dx.hypot(dy), (dy.atan2(dx) / std::f32::consts::FRAC_PI_4).round() * std::f32::consts::FRAC_PI_4);
    (a.0 + l * t.cos(), a.1 + l * t.sin())
}
/// A figure, as a line of one width drawn in one go (sharp corners stay sharp: marks.rs, shape).
fn figure(f: Form, a: (f32, f32), b: (f32, f32), w: f32, c: String) -> Mark {
    let p: Vec<(f32, f32)> = match f {
        Form::Line => vec![a, b],
        Form::Arrow => {
            let (t, l) = ((b.1 - a.1).atan2(b.0 - a.0), (w * 5.).max(7.).min((b.0 - a.0).hypot(b.1 - a.1) * 0.6));
            let wing = |s: f32| (b.0 - l * (t + s * 0.5).cos(), b.1 - l * (t + s * 0.5).sin());
            vec![a, b, wing(1.), b, wing(-1.)]
        }
        Form::Box => vec![a, (b.0, a.1), b, (a.0, b.1), a],
        Form::Round => (0..=48).map(|i| { let t = std::f32::consts::TAU * i as f32 / 48.; ((a.0 + b.0) / 2. + (b.0 - a.0) / 2. * t.cos(), (a.1 + b.1) / 2. + (b.1 - a.1) / 2. * t.sin()) }).collect(),
    };
    if f == Form::Round { inked(&p, w, c) } else { pointed(p, w, c) }
}
fn near(r: Rect, by: f64) -> Rect { let b = by as i32; Rect::new(r.x - b, r.y - b, r.w + 2 * b, r.h + 2 * b) }
/// A line with sharp corners.
const GREY: &str = "#a0a0a0";
fn pointed(p: Vec<(f32, f32)>, w: f32, c: String) -> Mark {
    // straight to the corners: a point close to each end keeps the curve through the points from cutting them
    let mut q = vec![p[0]];
    for e in p.windows(2) {
        let l = (e[1].0 - e[0].0).hypot(e[1].1 - e[0].1).max(0.01);
        let at = |t: f32| (e[0].0 + (e[1].0 - e[0].0) * t, e[0].1 + (e[1].1 - e[0].1) * t);
        let t = (0.4 / l).min(0.3);
        q.extend([at(t), at(1. - t), e[1]]);
    }
    inked(&q, w, c)
}
fn inked(p: &[(f32, f32)], w: f32, c: String) -> Mark {
    let r = |v: f32| (v * 100.).round() / 100.;
    Mark { what: What::Ink { v: vec![r(w); p.len()], p: p.iter().flat_map(|q| [r(q.0), r(q.1)]).collect(), w: r(w), soft: false }, c, s: String::new(), m: String::new(), own: String::new(), hand: vec![] }
}
fn dashes(c: &mut Canvas, r: Rect, col: u32, wide: f32, step: f32) {
    let q = [(r.x, r.y), (r.x + r.w, r.y), (r.x + r.w, r.y + r.h), (r.x, r.y + r.h), (r.x, r.y)].map(|q| (q.0 as f32, q.1 as f32));
    for e in q.windows(2) {
        let (dx, dy) = (e[1].0 - e[0].0, e[1].1 - e[0].1);
        let n = ((dx.hypot(dy) / step / 2.).round() as i32).max(1);
        for i in 0..n { let (a, b) = (i as f32 / n as f32, (i as f32 + 0.5) / n as f32); c.line(&[(e[0].0 + dx * a, e[0].1 + dy * a), (e[0].0 + dx * b, e[0].1 + dy * b)], wide, col, false); }
    }
}
/// Moved, but not off the page.
fn moved(m: &Mark, dx: f32, dy: f32, (pw, ph): (f32, f32)) -> Mark {
    let b = around(m);
    let (dx, dy) = (dx.min(pw - b[0] - b[2]).max(-b[0]), dy.min(ph - b[1] - b[3]).max(-b[1]));
    let r = |v: f32| (v * 100.).round() / 100.;
    let mut m = m.clone();
    match &mut m.what { What::Ink { p, .. } => for (i, v) in p.iter_mut().enumerate() { *v = r(*v + if i % 2 == 0 { dx } else { dy }); }, What::Text { x, y, .. } | What::Note { x, y } | What::Seal { x, y, .. } => { *x = r(*x + dx); *y = r(*y + dy); } What::Black { q } => for q in q { q[0] = r(q[0] + dx); q[1] = r(q[1] + dy); }, _ => {} }
    m
}
/// Now, as a PDF writes it (UTC).
fn when() -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let (day, s) = (t.div_euclid(86400) + 719_468, t.rem_euclid(86400));
    let era = day.div_euclid(146_097);
    let doe = day.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("D:{:04}{m:02}{d:02}{:02}{:02}{:02}Z", yoe + era * 400 + i64::from(m <= 2), s / 3600, s / 60 % 60, s % 60)
}
fn lay(font: &Words, s: &str, size: f32, width: f32) -> (Vec<String>, f32, f32) {
    let t: Vec<char> = s.chars().collect();
    let l: Vec<String> = broken(&t, width / size, |c| font.step(c)).into_iter().map(|(a, b)| t[a..b].iter().collect::<String>().trim_end().to_string()).collect();
    let w = l.iter().map(|l| l.chars().map(|c| font.step(c)).sum::<f32>()).fold(1., f32::max) * size + 1.;
    let h = l.len() as f32 * size * LINE;
    (l, (w * 10.).ceil() / 10., (h * 100.).round() / 100.)
}
/// Writes beside the file, then puts it in the file's place: a failure half way leaves the old one whole.
/// A text whose words, size or width changed.
fn relay(font: &Words, m: &mut Mark, page: f32) {
    let s = m.s.clone();
    if let What::Text { x, w, h, size, lines, wide, .. } = &mut m.what {
        let room = if *wide > 0. { wide.min(page - *x) } else { page - *x - 4. }.max(*size * 2.);
        (*lines, *w, *h) = lay(font, &s, *size, room);
        if *wide > 0. { *w = room; }
    }
}
pub fn replace(p: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let done = put(p, bytes);
    // it goes back to where it came from, or the person is asked where to
    #[cfg(target_os = "android")]
    if done.is_ok() { droid::saved(p); }
    done
}
/// The same, and nobody is told.
pub fn put(p: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let real = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let tmp = real.with_file_name(format!(".{}.{}.tmp", real.file_name().unwrap_or_default().to_string_lossy(), std::process::id()));
    let run = || {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        if let Ok(m) = std::fs::metadata(&real) { let _ = std::fs::set_permissions(&tmp, m.permissions()); }
        std::fs::rename(&tmp, &real)
    };
    let done = run().inspect_err(|_| { let _ = std::fs::remove_file(&tmp); });
    done
}

impl App {
    pub fn points(&self, page: usize) -> (f32, f32) { if page == PAD { return self.pad_size(); } if page == SKETCH { return self.sketch_size(); } self.doc.as_ref().and_then(|d| d.sizes.get(page)).copied().unwrap_or((1., 1.)) }
    /// A place on the screen, in points of a page (kept on it).
    pub fn at(&self, page: usize, x: f64, y: f64) -> (f32, f32) {
        let (r, (w, h)) = (self.sheet(page), self.points(page));
        let f = |v: f64, o: i32, z: i32, p: f32| (((v - f64::from(o)) / f64::from(z)) as f32 * p).clamp(0., p);
        (f(x, r.x, r.w, w), f(y, r.y, r.h, h))
    }
    /// The same, also beside the page.
    fn beyond(&self, page: usize, x: f64, y: f64) -> (f32, f32) { let (r, (w, h)) = (self.sheet(page), self.points(page)); (((x - f64::from(r.x)) / f64::from(r.w)) as f32 * w, ((y - f64::from(r.y)) / f64::from(r.h)) as f32 * h) }
    pub fn page_at(&self, x: f64, y: f64) -> Option<usize> { self.doc.as_ref().filter(|d| !d.sheets.is_empty())?; self.on_screen().find(|&i| self.sheet(i).has(x, y)) }
    /// A few pixels, in points.
    fn near(&self, page: usize, px: f64) -> f32 { (px * self.s * f64::from(self.points(page).0) / f64::from(self.sheet(page).w)) as f32 }

    // ---- state
    fn put_state(&mut self, mut to: State) {
        self.m.count += 1;
        to.n = self.m.count;
        let was = std::mem::take(&mut self.m.now);
        self.m.past.push(was.clone());
        if self.m.past.len() > STEPS { self.m.past.remove(0); }
        self.m.future.clear();
        self.become_state(&was, to);
    }
    fn become_state(&mut self, was: &State, to: State) {
        let touched: BTreeSet<usize> = was.gone.symmetric_difference(&to.gone).map(|g| g.0).collect();
        let clean = !self.m.dirty();
        self.m.now = to;
        if !touched.is_empty() { self.hide_now(&[], &touched); }
        if self.m.dirty() && self.m.held.is_none() {
            // the file as it is now: another program may write it before these marks are saved
            if let Some(p) = self.source() { self.m.held = Some(std::thread::spawn(move || std::fs::read(p).ok())); }
        }
        if self.m.chosen.is_some_and(|i| self.mark(i).is_none()) { self.m.chosen = None; }
        let gone: Vec<Id> = self.m.group.iter().filter(|i| self.mark(**i).is_none()).copied().collect();
        for i in gone { self.m.group.remove(&i); }
        if clean || !self.m.dirty() || self.m.filed.is_some() { self.name_window(); }
        self.wake();
    }
    fn hide_now(&mut self, also: &[(usize, usize)], touched: &BTreeSet<usize>) {
        self.m.turn += 1;
        for p in touched { self.m.need.insert(*p, self.m.turn); }
        self.engine.hide(self.m.turn, self.m.now.gone.iter().chain(also).copied().collect());
    }
    pub fn name_window(&self) {
        if let (Some(w), Some(d)) = (&self.window, &self.doc) { w.set_title(&format!("{}{}", if self.told_unsaved() { "● " } else { "" }, self.paper().filter(|p| !p.title.is_empty()).map_or_else(|| title(&d.path), |p| format!("{} - Datspin PDF", p.line())))); } else if let Some(w) = &self.window { w.set_title("Datspin PDF"); }
    }
    pub fn undo(&mut self, back: bool) {
        self.commit();
        let Some(to) = (if back { self.m.past.pop() } else { self.m.future.pop() }) else { return };
        let was = std::mem::take(&mut self.m.now);
        if back { self.m.future.push(was.clone()); } else { self.m.past.push(was.clone()); }
        self.become_state(&was, to);
        // the words of the open comment, too, are those of before
        if self.m.pad.open { match self.m.chosen.and_then(|i| self.mark(i)) { Some((_, _, s)) => self.m.note = Area::of(&s), None => self.pad_left() } }
    }
    /// A mark made here, or one of the file: its page, itself (None: another program's), its words.
    fn mark(&self, id: Id) -> Option<(usize, Option<Mark>, String)> {
        match id {
            Id::New(n) => self.m.now.items.iter().find(|i| i.id == n).map(|i| (i.page, Some((*i.mark).clone()), i.mark.s.clone())),
            Id::Old(p, i) if !self.m.now.gone.contains(&(p, i)) => self.m.old.get(&p)?.iter().find(|o| o.i == i).map(|o| (p, o.mark.clone(), self.m.now.said.get(&(p, i)).unwrap_or(&o.words).clone())),
            Id::Old(..) => None,
        }
    }
    fn add(&mut self, page: usize, mark: Mark) -> Id {
        self.m.count += 1;
        let id = self.m.count;
        let mut s = self.m.now.clone();
        s.items.push(Item { id, page, mark: mark.into() });
        self.put_state(s);
        Id::New(id)
    }
    fn change(&mut self, id: Id, mark: Mark) -> Id {
        let mut s = self.m.now.clone();
        let mut out = id;
        match id {
            Id::New(n) => { for i in &mut s.items { if i.id == n { if *i.mark == mark { return id; } i.mark = mark.into(); break; } } }
            Id::Old(p, i) => {
                if self.mark(id).is_some_and(|m| m.1.as_ref() == Some(&mark)) { return id; }
                self.m.count += 1;
                out = Id::New(self.m.count);
                s.gone.insert((p, i));
                s.items.push(Item { id: self.m.count, page: p, mark: mark.into() });
            }
        }
        self.put_state(s);
        if self.m.chosen == Some(id) { self.m.chosen = Some(out); }
        out
    }
    fn remove(&mut self, these: &HashSet<Id>) {
        if these.is_empty() { return; }
        let mut s = self.m.now.clone();
        s.items.retain(|i| !these.contains(&Id::New(i.id)));
        for i in these { if let Id::Old(p, k) = i { s.gone.insert((*p, *k)); } }
        self.put_state(s);
    }
    /// Every mark of the group made anew (None: away), as one step to undo. more: the old ones stay too.
    fn regroup(&mut self, more: bool, mut f: impl FnMut(&Mark) -> Option<Mark>) {
        let mut s = self.m.now.clone();
        let mut group = HashSet::new();
        let mut l: Vec<Id> = self.m.group.iter().copied().collect();
        l.sort_by_key(|i| match i { Id::Old(p, i) => (0, *p as u64, *i as u64), Id::New(i) => (1, 0, *i) });
        for id in l {
            let Some((page, Some(m), _)) = self.mark(id) else { continue };
            let new = f(&m);
            self.m.count += 1;
            let n = self.m.count;
            if !more {
                if let Id::Old(p, i) = id { s.gone.insert((p, i)); }
                if let Id::New(old) = id {
                    match new { Some(mark) => { if let Some(i) = s.items.iter_mut().find(|i| i.id == old) { (i.mark, i.id) = (mark.into(), n); group.insert(Id::New(n)); } } None => s.items.retain(|i| i.id != old) }
                    continue;
                }
            }
            if let Some(mark) = new { s.items.push(Item { id: n, page, mark: mark.into() }); group.insert(Id::New(n)); }
        }
        self.put_state(s);
        self.m.group = group;
    }
    /// The box around the group on a page.
    fn group_box(&self, page: usize) -> Option<[f32; 4]> {
        let l: Vec<[f32; 4]> = self.m.group.iter().filter_map(|i| self.mark(*i)).filter(|m| m.0 == page).filter_map(|m| m.1).map(|m| around(&m)).collect();
        let b = corners(l.iter().copied());
        (!l.is_empty()).then_some([b[0], b[1], b[2] - b[0], b[3] - b[1]])
    }
    /// What the file has on a page.
    pub fn read_marks(&mut self, page: usize) {
        let (pw, ph) = self.points(page);
        let Some(t) = self.doc.as_ref().and_then(|d| d.texts.get(&page)) else { return };
        let seals = &mut self.seals;
        let l = t.notes.iter().map(|a| {
            let area = [a.area[0] * pw, a.area[1] * ph, (a.area[2] - a.area[0]) * pw, (a.area[3] - a.area[1]) * ph];
            // still as it was made here: not changed by another program, the page not turned or cut since
            let mark = serde_json::from_str::<serde_json::Value>(&a.own).ok().filter(|o| o["v"] == 1 && o["m"] == *a.when && (o["w"].as_f64().unwrap_or(0.) as f32 - pw).abs() < 0.1 && (o["h"].as_f64().unwrap_or(0.) as f32 - ph).abs() < 0.1)
                .and_then(|o| serde_json::from_value::<Mark>(o["mark"].clone()).ok())
                .filter(|m| { let b = around(m); (b[0] + b[2] / 2. - area[0] - area[2] / 2.).abs() < 2.5 && (b[1] + b[3] / 2. - area[1] - area[3] / 2.).abs() < 2.5 })
                // a seal whose picture is not kept here stays as it is drawn in the file
                .filter(|m| if let What::Seal { key, .. } = &m.what { seals.get(key).is_some() } else { true })
                .map(|m| Mark { s: if !m.hand.is_empty() && marks::BY_HAND.contains(&a.words.as_str()) { String::new() } else { a.words.clone() }, m: String::new(), own: String::new(), ..m });
            // what stands there for other programs is no word of the person
            let words = if mark.as_ref().is_some_and(|m| !m.hand.is_empty() && m.s.is_empty()) { String::new() } else { a.words.clone() };
            Old { i: a.i, mark, kind: a.kind, area, words }
        }).collect();
        self.m.old.insert(page, l);
    }
    fn hit(&self, page: usize, x: f32, y: f32) -> Option<Id> {
        let by = self.near(page, 3.);
        self.m.now.items.iter().rev().find(|i| i.page == page && touches(&i.mark, x, y, by)).map(|i| Id::New(i.id)).or_else(|| {
            self.m.old.get(&page)?.iter().rev().filter(|o| !self.m.now.gone.contains(&(page, o.i))).find(|o| match &o.mark { Some(m) => touches(m, x, y, by), None => inside(o.area, x, y, by) }).map(|o| Id::Old(page, o.i))
        })
    }

    // ---- tools
    fn colour(&self, t: Tool) -> String { (if self.is_note() { &self.kept.marks.now_note } else { &self.kept.marks.now }).get(&t).cloned().unwrap_or_else(|| if matches!(t, Highlight | Note) { SOFT[0] } else if self.is_note() { HARD[0] } else { HARD[1] }.into()) }
    /// A note keeps colours of its own: black there, red on somebody's text.
    fn set_colour(&mut self, t: Tool, c: String) { if self.is_note() { self.kept.marks.now_note.insert(t, c); } else { self.kept.marks.now.insert(t, c); } }
    fn inks(&self, t: Tool) -> &Vec<String> { if matches!(t, Highlight | Note) { &self.kept.marks.rows.1 } else { &self.kept.marks.rows.0 } }
    fn row_mut(&mut self, t: Tool) -> &mut Vec<String> { if matches!(t, Highlight | Note) { &mut self.kept.marks.rows.1 } else { &mut self.kept.marks.rows.0 } }
    fn thick(&self, t: Tool) -> f32 { let l = sizes(t); l[self.kept.marks.size.get(&t).copied().unwrap_or(1).min(l.len() - 1)].0 }
    pub fn marking_off(&mut self) { if self.m.on { self.marking(false); } }
    /// After the engine opened the file anew: what it is not to draw.
    pub fn engine_hides(&self) { self.engine.hide(self.m.turn, self.m.now.gone.iter().copied().collect()); }
    pub fn marking(&mut self, on: bool) {
        if on && self.lay.spin != 0 { self.message = tr("表示を回転しているあいだは書き込めません。「表示」で元の向きに戻してください。").into(); self.wake(); return; }
        if on && self.e.is_some() && !self.edit_mode(false) { return; }
        if on && self.m.locked { self.message = tr("この PDF は保護されています。「パスワードを外す」で保存し直すと書き込めます。").into(); self.wake(); return; }
        if on == self.m.on || self.doc.is_none() { return; }
        self.commit();
        self.choose(None, false);
        self.m.on = on;
        self.m.tool = Select;
        self.arrange();
        self.hold();
        self.wake();
    }
    /// Nothing chosen for a moment, so that no frames are drawn.
    pub fn unchosen(&mut self) -> (Option<Id>, HashSet<Id>) { (self.m.chosen.take(), std::mem::take(&mut self.m.group)) }
    pub fn choose_again(&mut self, one: Option<Id>, group: HashSet<Id>) { (self.m.chosen, self.m.group) = (one, group); }
    /// In a narrow window what has a comment shows it at once: there is no card beside it.
    pub fn pick(&mut self, id: Id) { if self.pad_low() && self.mark(id).is_some_and(|m| m.1.is_some_and(|m| m.comment())) { self.open_pad(id); } else { self.choose(Some(id), false); } }
    /// The tools are always at hand: there is no mode to be switched on, only a file that takes no marks.
    pub fn settle_on(&mut self) {
        if self.m.on || self.p.is_some() || self.e.is_some() || self.m.locked || self.lay.spin != 0 || self.doc.as_ref().is_none_or(|d| d.sheets.is_empty()) { return; }
        (self.m.on, self.m.tool) = (true, Select);
    }
    /// The pen touches the page while nothing but reading was chosen: it writes, as on paper.
    pub fn pen_takes(&mut self) {
        if !self.m.on || self.m.tool != Select || self.m.chose || self.m.pad.open || self.p.is_some() || self.e.is_some() { return; }
        self.take(self.kept.marks.last);
        self.m.by_pen = true;
        self.settle_row();
    }
    /// The mouse goes on reading.
    pub fn mouse_takes(&mut self) { if self.m.by_pen && self.p.is_none() && self.m.tool != Select { self.take(Select); } }
    pub fn take(&mut self, t: Tool) {
        if !matches!(t, Select | Loop) && self.m.tool != t && self.doc.as_ref().is_some_and(|d| d.zot.as_ref().is_some_and(|z| z.first) && !self.agreed.contains(&d.path)) { self.message = tr("Zotero にある、元のままの PDF です。書き込みは、Zotero の右クリックの「Datspin PDF で書き込む」で作る写しにどうぞ。").into(); }
        self.m.by_pen = false;
        if self.m.adding.take().is_some() { self.message.clear(); }
        self.m.kit = false;
        self.commit(); self.choose(None, false); self.m.tool = t; self.m.palette = None; self.m.group.clear(); self.wake(); }
    pub fn act_mark(&mut self, what: Do) {
        match what {
            Do::Marking => self.marking(true),
            Do::Kit => { self.m.kit = !self.m.kit; self.m.palette = None; }
            // there is one way to a comment
            Do::Tool(Note) => self.comment_add(),
            Do::Tool(t) => {
                if !self.m.on && self.p.is_none() { self.marking(true); }
                if !self.m.on && self.p.is_none() { return; }
                self.take(t);
                self.m.chose = t == Select;
                if matches!(t, Pen | Highlight) { self.kept.marks.last = t; }
            }
            // the one that is taken already: it can be changed
            Do::Colour(i) => {
                let t = self.m.tool;
                let Some(c) = self.inks(t).get(i).cloned() else { return };
                if c == self.colour(t) && !self.m.pad.open && self.p.is_none() { (self.m.slot, self.m.palette) = if self.m.palette.is_some() { (None, None) } else { (Some(i), Some(false)) }; }
                else { self.set_colour(t, c); (self.m.slot, self.m.palette) = (None, None); }
            }
            Do::Slot(by) => {
                let (t, Some(i)) = (self.m.tool, self.m.slot) else { return };
                let l = self.row_mut(t);
                match by {
                    0 => { if l.len() > 1 { l.remove(i); } (self.m.slot, self.m.palette) = (None, None); }
                    2 => { let new = Rows::default(); if matches!(t, Highlight | Note) { self.kept.marks.rows.1 = new.1; } else { self.kept.marks.rows.0 = new.0; } (self.m.slot, self.m.palette) = (None, None); }
                    _ => { let j = i as i32 + i32::from(by); if j >= 0 && (j as usize) < l.len() { l.swap(i, j as usize); self.m.slot = Some(j as usize); } }
                }
            }
            Do::Size(i) => { self.kept.marks.size.insert(self.m.tool, i); }
            Do::Form(f) => self.kept.marks.form = f,
            Do::Along(a) => self.kept.marks.along = a,
            Do::Palette(chosen) => { self.m.slot = None; self.m.palette = if self.m.palette == Some(chosen) { None } else { Some(chosen) }; }
            Do::Paint(c) => {
                let c = format!("#{c:06x}");
                if self.m.palette.take() == Some(true) { if self.m.group.is_empty() { self.dress(|m| m.c = c); } else { self.regroup(false, |m| Some(if kind(m) == Black { m.clone() } else { Mark { c: c.clone(), ..m.clone() } })); } }
                else {
                    let (t, slot) = (self.m.tool, self.m.slot.take());
                    let l = self.row_mut(t);
                    // in the place of another; or one more
                    if !l.contains(&c) { match slot { Some(i) if i < l.len() => l[i] = c.clone(), _ if l.len() < MANY => l.push(c.clone()), _ => *l.last_mut().unwrap() = c.clone() } }
                    self.set_colour(t, c);
                }
            }
            Do::Copy => { let near = self.m.group.iter().find_map(|i| self.mark(*i)).map_or((600., 800.), |m| self.points(m.0)); self.regroup(true, |m| Some(moved(m, 12., 12., near))); }
            Do::Nib(i) => self.kept.marks.nib = SHOWN.get(i).map(|n| n.0.into()),
            Do::Whole => self.kept.marks.whole = !self.kept.marks.whole,
            Do::Undo => self.undo(true),
            Do::Redo => self.undo(false),
            Do::Save => { self.save(false); }
            Do::SaveAs => { self.save(true); }
            Do::Delete if !self.m.group.is_empty() => { let g = std::mem::take(&mut self.m.group); self.remove(&g); }
            Do::Dye(i) if !self.m.group.is_empty() => { let rows = self.kept.marks.rows.clone(); let row = |t: Tool| { let l = if matches!(t, Highlight | Note) { &rows.1 } else { &rows.0 }; l[i.min(l.len() - 1)].clone() }; self.regroup(false, |m| Some(if kind(m) == Black { m.clone() } else { Mark { c: row(kind(m)), ..m.clone() } })) }
            Do::Delete => { if let Some(i) = self.m.chosen.take() { self.m.noting = false; self.remove(&[i].into()); } }
            Do::Rewrite => { if let Some(i) = self.m.chosen { self.edit_text(i); } }
            Do::Note => match self.m.chosen { Some(i) if self.mark(i).is_some_and(|m| m.1.is_some()) => { self.say(); let i = self.m.chosen.unwrap_or(i); self.open_pad(i); } _ => { self.m.noting = true; self.field(); } },
            Do::Lane | Do::Comment | Do::Card(_) | Do::PadPen(_) | Do::PadShut | Do::PadType | Do::PadGone | Do::Beside => self.act_pad(what),
            Do::Dye(i) => { let rows = self.kept.marks.rows.clone(); self.dress(|m| { let l = if matches!(kind(m), Highlight | Note) { &rows.1 } else { &rows.0 }; m.c = l[i.min(l.len() - 1)].clone(); }); }
            Do::Grow(i) => self.reword(|m| if let What::Text { size, .. } = &mut m.what { *size = sizes(Text)[i].0; }),
            Do::Ground(i) => self.dress(|m| if let What::Text { bg, .. } = &mut m.what { *bg = GROUNDS[i as usize].into(); }),
            Do::BlackAll => self.black_all(),
            Do::Seal(_) | Do::SealAdd | Do::SealGone => self.act_seal(what),
            Do::SealOf => self.seal_of_group(),
            Do::Unwide => self.reword(|m| if let What::Text { wide, .. } = &mut m.what { *wide = 0.; }),
            _ => {}
        }
        self.wake();
    }
    fn reword(&mut self, f: impl FnOnce(&mut Mark)) {
        let pw = self.m.chosen.and_then(|c| self.mark(c)).map_or(600., |m| self.points(m.0).0);
        let font = std::mem::replace(&mut self.m.font, Words::of(NOTO));
        self.dress(|m| { f(m); relay(&font, m, pw); });
        self.m.font = font;
    }
    /// Everything not saved: marks with their pages, those of the file that are gone or have other words; what is being
    /// typed counts as written.
    #[allow(clippy::type_complexity)]
    pub fn unsaved_marks(&self) -> (Vec<(usize, Mark)>, Vec<(usize, usize)>, Vec<(usize, usize, String)>) {
        let mut s = self.m.now.clone();
        // what the file has by itself already is not brought back a second time
        if let Some((_, l)) = &self.m.filed { s.items.retain(|i| !l.get(&i.id).is_some_and(|m| Arc::ptr_eq(m, &i.mark))); s.gone.clear(); s.said.clear(); }
        let mut put = |id: Option<Id>, page: usize, mark: Option<Mark>| {
            match id { Some(Id::New(n)) => s.items.retain(|i| i.id != n), Some(Id::Old(p, i)) => { s.gone.insert((p, i)); } None => {} }
            if let Some(mark) = mark { s.items.push(Item { id: 0, page, mark: mark.into() }); }
        };
        if let Some(e) = &self.m.edit {
            let t = e.area.string().trim_end().to_string();
            if t != e.was {
                let m = e.mark(&t, &self.m.font, self.points(e.page).0);
                put(e.id, e.page, (!t.is_empty()).then_some(m));
            }
        } else if let (true, Some(id)) = (self.m.noting, self.m.chosen) {
            let t = self.m.note.string().trim().to_string();
            match (self.mark(id), id) {
                (Some((p, Some(m), was)), _) if was != t => put(Some(id), p, Some(Mark { s: t, ..m })),
                (Some((_, None, was)), Id::Old(p, i)) if was != t => { s.said.insert((p, i), t); }
                _ => {}
            }
        }
        (s.items.into_iter().map(|i| (i.page, Arc::unwrap_or_clone(i.mark))).collect(), s.gone.into_iter().collect(), s.said.into_iter().map(|((p, i), t)| (p, i, t)).collect())
    }
    pub fn bring_back(&mut self, items: Vec<(usize, Mark)>, gone: Vec<(usize, usize)>, said: Vec<(usize, usize, String)>) {
        let n = self.doc.as_ref().map_or(0, |d| d.sizes.len());
        let mut s = self.m.now.clone();
        for (page, mark) in items.into_iter().filter(|i| i.0 < n) {
            if let What::Seal { key, .. } = &mark.what { if self.seals.get(key).is_none() { continue; } }
            self.m.count += 1; s.items.push(Item { id: self.m.count, page, mark: mark.into() }); }
        s.gone.extend(gone.into_iter().filter(|g| g.0 < n));
        for (p, i, t) in said.into_iter().filter(|x| x.0 < n) { s.said.insert((p, i), t); }
        if s.items.is_empty() && s.gone.is_empty() && s.said.is_empty() { return; }
        self.put_state(s);
    }
    /// What the list counts as a change.
    pub fn marks_now(&self) -> u64 { self.m.now.n }
    /// Every mark: itself, page, place, colour, kind, its boxes and words.
    #[allow(clippy::type_complexity)]
    pub fn all_marks(&self) -> Vec<(Id, usize, [f32; 4], u32, Tool, Vec<[f32; 4]>, String)> {
        let boxes = |m: &Mark| match &m.what { What::Highlight { q } | What::Underline { q } | What::Strike { q } | What::Black { q } => q.iter().map(|q| [q[0], q[1], q[2], q[3]]).collect(), _ => vec![] };
        let told = |m: &Mark, s: String| if s.trim().is_empty() && !m.hand.is_empty() { tr("（手書きのコメント）").into() } else { s };
        let new = self.m.now.items.iter().map(|i| (Id::New(i.id), i.page, around(&i.mark), rgb(&i.mark.c), kind(&i.mark), boxes(&i.mark), told(&i.mark, i.mark.s.clone())));
        let old = self.m.old.iter().flat_map(|(p, l)| l.iter().map(move |o| (*p, o))).filter(|(p, o)| !self.m.now.gone.contains(&(*p, o.i))).map(|(p, o)| {
            let words = self.m.now.said.get(&(p, o.i)).unwrap_or(&o.words).clone();
            match &o.mark {
                Some(m) => (Id::Old(p, o.i), p, around(m), rgb(&m.c), kind(m), boxes(m), told(m, words)),
                // another program's
                None => (Id::Old(p, o.i), p, o.area, 0x909090, match o.kind { 9 => Highlight, 10 | 11 => Underline, 12 => Strike, 3 => Text, 4..=8 => Shape, 15 => Pen, 13 => Shape, _ => Note }, vec![o.area], words),
            }
        });
        new.chain(old).collect()
    }
    /// The grip of the chosen text, at the middle of its right side.
    fn grip(&self) -> Option<(Id, usize, Mark, Rect)> {
        let id = self.m.chosen.filter(|_| self.m.on)?;
        let (page, Some(m), _) = self.mark(id)? else { return None };
        if !matches!(kind(&m), Text | Seal) { return None; }
        let r = self.sheet(page);
        let b = place(around(&m), r, r.w as f32 / self.points(page).0, (3.5 * self.s) as i32);
        // a picture keeps its shape: by its lower right corner
        if kind(&m) == Seal { let z = (12. * self.s) as i32; return Some((id, page, m, Rect::new(b.x + b.w - z / 2, b.y + b.h - z / 2, z, z))); }
        let z = (10. * self.s) as i32;
        Some((id, page, m, Rect::new(b.x + b.w - z / 2, b.y + b.h / 2 - z, z, 2 * z)))
    }
    pub fn on_grip(&self, x: f64, y: f64) -> bool { matches!(self.m.doing, Doing::Widen { .. }) || self.grip().is_some_and(|g| near(g.3, 4.).has(x, y)) }
    fn dress(&mut self, f: impl FnOnce(&mut Mark)) {
        self.say();
        let Some(id) = self.m.chosen else { return };
        if let Some((_, Some(mut m), _)) = self.mark(id) { f(&mut m); self.change(id, m); }
    }
    /// The one whose panel is open; write: its note is to be written at once.
    /// Before a text is closed: what the input method was still making belongs to it.
    pub fn settle_words(&mut self) { if let Some(t) = self.area().and_then(Area::settle) { self.m.had = Some((t, Instant::now())); } }
    fn choose(&mut self, id: Option<Id>, write: bool) {
        self.settle_words();
        self.say();
        self.m.noting = false;
        self.m.chosen = id;
        self.pad_left();
        if let Some((_, _, s)) = id.and_then(|i| self.mark(i)) { self.m.note = Area::of(&s); self.m.noting = write; }
        self.field();
        self.wake();
    }
    /// The words in the panel go into the mark.
    fn say(&mut self) {
        let Some(id) = self.m.chosen.filter(|_| self.m.on) else { return };
        let Some((_, m, was)) = self.mark(id) else { return };
        let s = self.m.note.string().trim().to_string();
        if s == was || m.as_ref().is_some_and(|m| matches!(kind(m), Text | Black | Seal)) { return; }
        match (m, id) {
            (Some(m), _) => { self.change(id, Mark { s, ..m }); }
            // 3: another program's text, drawn by that program: its words are not changed here
            (None, Id::Old(p, i)) if self.m.old.get(&p).is_some_and(|l| l.iter().any(|o| o.i == i && o.kind != 3)) => { let mut t = self.m.now.clone(); t.said.insert((p, i), s); self.put_state(t); }
            _ => {}
        }
    }
    fn edit_text(&mut self, id: Id) {
        let Some((page, Some(m), _)) = self.mark(id) else { return };
        let What::Text { x, y, size, wide, bg, .. } = m.what else { return };
        self.choose(None, false);
        self.m.edit = Some(Edit { id: Some(id), page, x, y, size, c: m.c, was: m.s.clone(), area: Area::of(&m.s), wide, bg });
        if let Id::Old(p, i) = id { self.hide_now(&[(p, i)], &[p].into()); }
        self.field();
        self.wake();
    }
    /// Ends the writing of a text.
    pub fn commit(&mut self) {
        self.settle_words();
        self.form_end();
        self.say();
        let Some(e) = self.m.edit.take() else { return };
        self.m.caret = None;
        self.field();
        self.wake();
        let s = e.area.string().trim_end().to_string();
        if s == e.was || s.is_empty() && e.id.is_none() {
            if let Some(Id::Old(p, _)) = e.id { self.hide_now(&[], &[p].into()); }
            return;
        }
        if s.is_empty() { self.remove(&[e.id.unwrap()].into()); return; }
        let m = e.mark(&s, &self.m.font, self.points(e.page).0);
        match e.id { Some(id) => { self.change(id, m); } None => { self.add(e.page, m); } }
    }
    pub fn area(&mut self) -> Option<&mut Area> { if self.p.as_ref().is_some_and(|p| p.writing.is_some()) { return self.p.as_mut().and_then(|p| p.writing.as_mut()); } if self.m.forms.typing() { return self.m.forms.area(); } if self.m.edit.is_some() { self.m.edit.as_mut().map(|e| &mut e.area) } else { self.m.noting.then_some(&mut self.m.note) } }
    /// true: the key was for the marks
    pub fn key_mark(&mut self, key: &Key, text: Option<&str>) -> bool {
        if self.m.edit.is_some() || self.m.noting {
            if *key == Key::Named(NamedKey::Escape) { if self.m.edit.is_some() { self.commit(); } else { self.choose(None, false); } return true; }
            let rows = if let Some(e) = &self.m.edit { broken(&e.area.text, e.room(self.points(e.page).0) / e.size, |c| self.m.font.step(c)) } else { broken(&self.m.note.text, if self.m.pad.open { self.m.pad.wide } else { NOTES }, |c| self.words.step(c)) };
            if let Some(a) = self.area() { a.key(key, text, &rows); }
            self.wake();
            return true;
        }
        // a letter on the keyboard while the paper is open: it is written there
        if self.m.pad.open && !matches!(key, Key::Named(NamedKey::Escape)) {
            if text.is_some_and(|t| t.chars().any(|c| !c.is_control())) { self.m.noting = true; self.field(); return self.key_mark(key, text); }
            return true;
        }
        match key {
            Key::Named(NamedKey::Delete | NamedKey::Backspace) if self.m.on && (self.m.chosen.is_some() || !self.m.group.is_empty()) => self.act_mark(Do::Delete),
            Key::Named(NamedKey::Escape) if self.m.palette.is_some() || !self.m.group.is_empty() => { self.m.palette = None; self.m.group.clear(); self.wake(); }
            Key::Named(NamedKey::Escape) if self.m.adding.is_some() => self.comment_add(),
            Key::Named(NamedKey::Escape) if self.m.chosen.is_some() => self.choose(None, false),
            Key::Named(NamedKey::Escape) if self.m.on && self.m.tool != Select => self.take(Select),
            // a tool by its letter; from reading, too
            Key::Character(ch) if !self.find.on && ch.chars().count() == 1 => {
                let Some((t, ..)) = TOOLS.iter().find(|t| offered(t.0) && t.2.eq_ignore_ascii_case(ch)) else { return false };
                if !self.m.on { self.marking(true); }
                if self.m.on { self.act_mark(Do::Tool(*t)); }
            }
            _ => return false,
        }
        true
    }
    /// Does a stroke of the hand draw, so that a finger is a pen?
    /// No tool that draws is taken.
    pub fn reads(&self) -> bool { !self.m.on || self.m.tool == Select }
    /// One of our marks, or another program's, is there.
    pub fn on_mark(&self, x: f64, y: f64) -> bool { self.page_at(x, y).is_some_and(|p| { let q = self.at(p, x, y); self.hit(p, q.0, q.1).is_some() }) }
    pub fn draws(&self) -> bool { self.m.on && self.m.tool != Select }
    /// A line of the pen or the marker begins.
    fn press_line(&mut self, page: usize, x: f64, y: f64) -> bool {
        let ((px, py), tool) = (self.at(page, x, y), self.m.tool);
        let (w, c, soft) = (self.thick(tool), self.colour(tool), tool == Highlight);
        let nib = if soft { None } else { self.nib() };
        // v: with a nib, how hard it is pressed at each point
        let v = if nib.is_some() { vec![if self.press.is_some() { ink::weigh(0.2, self.felt(), 0.) } else { 0.55 }] } else { vec![] };
        self.m.doing = Doing::Ink { page, p: vec![px, py], v, w, c, soft, nib, steady: Steady::new(x / self.s, y / self.s), press: self.press.is_some(), rest: (Instant::now(), x, y), ruled: soft && self.kept.marks.along != Along::Free };
        self.wake();
        true
    }
    /// true: the press was for the marks
    pub fn press_mark(&mut self, x: f64, y: f64, on_word: bool) -> bool {
        self.m.palette = None;
        self.m.kit = false;
        if self.m.edit.is_some() { self.commit(); if self.m.tool == Text { return true; } }
        self.m.at = (x, y);
        self.m.out = None;
        let Some(page) = self.page_at(x, y) else {
            self.choose(None, false);
            // beside the paper: the line begins where the pen comes onto it
            if self.m.on && matches!(self.m.tool, Pen | Highlight) && self.stage.is_none() { self.m.out = Some(false); return true; }
            return false;
        };
        let (px, py) = self.at(page, x, y);
        let tool = if self.m.on { self.m.tool } else { Select };
        let blank = |what, c| Mark { what, c, s: String::new(), m: String::new(), own: String::new(), hand: vec![] };
        match tool {
            Select if self.grip().is_some_and(|g| near(g.3, 4.).has(x, y)) => { let (id, page, mark, _) = self.grip().unwrap(); if let Id::Old(p, i) = id { self.hide_now(&[(p, i)], &[p].into()); } self.m.doing = Doing::Widen { id, page, mark, now: None }; }
            Select => {
                let (hit, was) = (self.hit(page, px, py), self.m.chosen);
                self.choose(None, false);
                let Some(id) = hit else { return false };
                let Some((_, m, words)) = self.mark(id) else { return false };
                match m.filter(|m| self.m.on && matches!(kind(m), Pen | Text | Note | Seal) || self.m.on && matches!(m.what, What::Ink { .. })) {
                    Some(mark) => self.m.doing = Doing::Move { id, page, mark, from: (px, py), now: None, again: was == Some(id) },
                    // a highlight lies over words, which can be chosen: its panel opens when the button is let go on the spot
                    None => { if self.m.on || !words.is_empty() { self.after = Some((id, x, y)); } return false; }
                }
            }
            Black if on_word && !self.mods.shift_key() => { self.m.doing = Doing::Words; return false; }
            Highlight if on_word && self.kept.marks.along != Along::Words => return self.press_line(page, x, y),
            Highlight | Underline | Strike if on_word => { self.m.doing = Doing::Words; return false; }
            Highlight | Pen => return self.press_line(page, x, y),
            Underline | Strike => { self.m.doing = Doing::Words; return false; }
            Loop => {
                // inside what is chosen: it is carried; else a new loop
                if self.group_box(page).is_some_and(|b| inside(b, px, py, self.near(page, 6.))) {
                    let l: Vec<(usize, usize)> = self.m.group.iter().filter_map(|i| if let Id::Old(p, i) = i { Some((*p, *i)) } else { None }).collect();
                    if !l.is_empty() { self.hide_now(&l, &[page].into()); }
                    self.m.doing = Doing::Carry { page, from: (px, py), by: (0., 0.) };
                } else { self.m.group.clear(); self.m.doing = Doing::Loop { page, p: vec![px, py] }; }
            }
            Seal => self.seal_put(page, px, py),
            Shape | Black => self.m.doing = Doing::Shape { page, a: (px, py), b: (px, py) },
            Eraser => { self.m.doing = Doing::Rub { page, cut: HashMap::new(), last: (px, py) }; self.move_mark(x, y); }
            Text => {
                let size = self.thick(Text);
                self.m.edit = Some(Edit { id: None, page, x: px, y: (py - size * LINE / 2.).max(0.), size, c: self.colour(Text), was: String::new(), area: Area::default(), wide: 0., bg: String::new() });
                self.field();
            }
            Note => {
                let ((pw, ph), c) = (self.points(page), self.colour(Note));
                let id = self.add(page, blank(What::Note { x: px.min(pw - NOTE), y: py.min(ph - NOTE) }, c));
                self.m.tool = Select;
                self.open_pad(id);
            }
        }
        self.wake();
        true
    }
    pub fn felt(&self) -> Option<f32> { self.press.map(|p| ink::felt(p, self.kept.marks.hand)) }
    /// Paper ends at its edge: a line stops there, and another begins where the hand comes back, on this page or the next.
    fn over_edge(&mut self, was: (f64, f64), x: f64, y: f64) -> bool {
        // where the way from a (inside) to b (outside) leaves the place
        let leave = |r: Rect, a: (f64, f64), b: (f64, f64)| {
            let (mut lo, mut hi) = (0., 1.);
            for _ in 0..20 { let t = (lo + hi) / 2.; if r.has(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t) { lo = t; } else { hi = t; } }
            (a.0 + (b.0 - a.0) * lo, a.1 + (b.1 - a.1) * lo)
        };
        if let Doing::Ink { ruled, .. } = self.m.doing {
            // a straight line may be pulled from outside
            if ruled || self.mods.shift_key() { return false; }
            let Some((r, view)) = self.ink_place() else { return false };
            let r = r.within(view);
            if r.has(x, y) { return false; }
            let pad = self.inking() == Some(PAD);
            if r.has(was.0, was.1) { self.mouse = leave(r, was, (x, y)); }
            let (n, at) = (self.m.now.items.len(), self.mouse);
            let from = if let Doing::Ink { page, p, .. } = &self.m.doing { (*page, p[0], p[1]) } else { (0, 0., 0.) };
            self.end_mark();
            // to the right, where the comments are: it may be the line that ties one to what it began on
            if !pad && self.lane() > 0. && at.0 >= f64::from(r.x + r.w) - 3. && self.m.now.items.len() == n + 1 { self.m.lead = Some((from, at)); }
            self.mouse = (x, y);
            self.m.out = Some(pad);
            self.wake();
            return true;
        }
        let Some(pad) = self.m.out else { return false };
        if !matches!(self.m.doing, Doing::Nothing) { return false; }
        let r = if pad { Some(self.pad_view()).filter(|r| r.has(x, y)) } else if self.doc.is_none() { Some(self.sketch_view()).filter(|r| r.has(x, y)) } else {
            let (left, top, w, h) = self.view();
            let all = if self.p.is_some() { None } else { Some(Rect::new(left as i32, top as i32, w as i32, h as i32 + 1)) };
            self.page_at(x, y).map(|i| self.sheet(i)).map(|r| all.map_or(r, |a| r.within(a))).filter(|r| r.has(x, y))
        };
        let Some(r) = r else { if self.m.lead.is_some() { self.wake(); } return true };
        self.m.out = None;
        self.m.lead = None;
        let (a, b) = if r.has(was.0, was.1) { (x, y) } else { leave(r, (x, y), was) };
        if pad { self.press_pad(a, b); } else if self.doc.is_none() { self.sketch_press(a, b, false); } else { self.press_mark(a, b, false); }
        self.m.at = (x, y);
        self.move_mark(x, y);
        true
    }
    pub fn move_mark(&mut self, x: f64, y: f64) -> bool {
        let was = std::mem::replace(&mut self.m.at, (x, y));
        if self.stage.is_none() && self.over_edge(was, x, y) { return true; }
        let shift = self.mods.shift_key();
        let felt = self.felt();
        if let Some(p) = self.press.filter(|p| *p > 0.02 && matches!(self.m.doing, Doing::Ink { .. })) { self.m.felt.0 += p; self.m.felt.1 += 1.; }
        let mut doing = std::mem::replace(&mut self.m.doing, Doing::Nothing);
        let mine = match &mut doing {
            Doing::Nothing | Doing::Words => false,
            Doing::Loop { page, p } => { let q = self.at(*page, x, y); if (q.0 - p[p.len() - 2]).hypot(q.1 - p[p.len() - 1]) > self.near(*page, 2.) { p.extend([q.0, q.1]); } true }
            Doing::Carry { page, from, by } => {
                let (q, z) = (self.at(*page, x, y), self.points(*page));
                *by = (q.0 - from.0, q.1 - from.1);
                // all of it stops at the page's edge, not each mark for itself
                if let Some(b) = self.group_box(*page) { *by = (by.0.min(z.0 - b[0] - b[2]).max(-b[0]), by.1.min(z.1 - b[1] - b[3]).max(-b[1])); }
                true
            }
            Doing::Widen { page, mark, now, .. } => {
                let (q, pw) = (self.at(*page, x, y), self.points(*page).0);
                let mut m = mark.clone();
                if let What::Seal { x, y, w, h, .. } = &mut m.what { let (k, ph) = (*h / *w, self.points(*page).1); *w = ((q.0 - *x).max((q.1 - *y) / k).clamp(5., (pw - *x).min((ph - *y) / k)) * 10.).round() / 10.; *h = *w * k; }
                if let What::Text { x, size, wide, .. } = &mut m.what { *wide = ((q.0 - *x).clamp(*size * 2., pw - *x) * 10.).round() / 10.; }
                relay(&self.m.font, &mut m, pw);
                *now = Some(m);
                true
            }
            Doing::Shape { page, a, b } => { *b = self.at(*page, x, y); if shift && self.m.tool == Shape { *b = square(self.kept.marks.form, *a, *b); } true }
            Doing::Ink { page, p, v, steady, rest, ruled, soft, .. } => {
                let (sx, sy) = match self.gap.take() { Some(t) => steady.after(x / self.s, y / self.s, t), None => steady.step(x / self.s, y / self.s) };
                let (px, py) = self.at(*page, sx * self.s, sy * self.s);
                if (x - rest.1).hypot(y - rest.2) > 3. * self.s { *rest = (Instant::now(), x, y); }
                if shift || *ruled {
                    // a straight line, from the first point to the hand
                    let (mut px, mut py) = self.at(*page, x, y);
                    // a marker that is nearly level or upright is meant to be
                    if *soft { let (dx, dy) = ((px - p[0]).abs(), (py - p[1]).abs()); if dy < 0.14 * dx { py = p[1]; } else if dx < 0.14 * dy { px = p[0]; } }
                    p.truncate(2);
                    p.extend([px, py]);
                    if !v.is_empty() { *v = vec![0.5; 2]; }
                } else if (px - p[p.len() - 2]).hypot(py - p[p.len() - 1]) >= self.near(*page, 0.7) {
                    p.extend([px, py]);
                    if let Some(last) = v.last().copied() { v.push(ink::weigh(last, felt, steady.speed())); }
                }
                true
            }
            Doing::Rub { page: PAD, last, .. } => { let now = self.at(PAD, x, y); self.pad_rub(*last, now); *last = now; true }
            Doing::Rub { page: SKETCH, last, .. } => { let now = self.at(SKETCH, x, y); self.sketch_rub(*last, now); *last = now; true }
            Doing::Rub { page, cut, last } => {
                let now = self.beyond(*page, x, y);
                let r = self.near(*page, self.thick(Eraser).into());
                let whole = self.kept.marks.whole;
                // of each piece that is left: what the way from the last place to this one leaves
                let left = |m: &Mark| -> Option<Vec<Mark>> {
                    match &m.what {
                        What::Ink { p, w, soft, v } => ink::rub(p, v, *w, *last, now, r).map(|l| if whole { vec![] } else { l.into_iter().map(|(p, v)| { let (p, v) = ink::thin(&p, &v, 0.04); Mark { what: What::Ink { p, v, w: *w, soft: *soft }, ..m.clone() } }).collect() }),
                        What::Highlight { q } | What::Underline { q } | What::Strike { q } => {
                            let l: Vec<Option<Vec<[f32; 5]>>> = q.iter().map(|q| ink::rub_box(*q, *last, now, r)).collect();
                            if l.iter().all(Option::is_none) { return None; }
                            let rest: Vec<[f32; 5]> = l.into_iter().zip(q).flat_map(|(l, q)| l.unwrap_or(vec![*q])).collect();
                            if whole || rest.is_empty() { return Some(vec![]); }
                            Some(vec![Mark { what: if matches!(m.what, What::Highlight { .. }) { What::Highlight { q: rest } } else if matches!(m.what, What::Strike { .. }) { What::Strike { q: rest } } else { What::Underline { q: rest } }, ..m.clone() }])
                        }
                        // a place to be blacked out goes as a whole
                        What::Black { q } => q.iter().any(|q| ink::rub_box(*q, *last, now, r).is_some()).then(Vec::new),
                        _ => None,
                    }
                };
                let mut fresh = false;
                let all = self.m.now.items.iter().filter(|i| i.page == *page).map(|i| (Id::New(i.id), &*i.mark))
                    .chain(self.m.old.get(page).into_iter().flatten().filter(|o| !self.m.now.gone.contains(&(*page, o.i))).filter_map(|o| Some((Id::Old(*page, o.i), o.mark.as_ref()?))));
                let way = marks::around([*last, now].into_iter(), r + 1.);
                for (id, m) in all {
                    let b = around(m);
                    if b[0] > way[2] || b[0] + b[2] < way[0] || b[1] > way[3] || b[1] + b[3] < way[1] { continue; }
                    let was = cut.get(&id).cloned().unwrap_or_else(|| vec![Arc::new(m.clone())]);
                    let mut hit = false;
                    let now: Vec<Arc<Mark>> = was.into_iter().flat_map(|m| match left(&m) { Some(l) => { hit = true; l.into_iter().map(Arc::new).collect() } None => vec![m] }).collect();
                    if hit { fresh |= cut.insert(id, now).is_none() && matches!(id, Id::Old(..)); }
                }
                *last = now;
                // lines of the file are in the page's picture: it is drawn again without them
                if fresh { let l: Vec<(usize, usize)> = cut.keys().filter_map(|i| if let Id::Old(p, i) = i { Some((*p, *i)) } else { None }).collect(); self.hide_now(&l, &[*page].into()); }
                true
            }
            Doing::Move { page, mark, from, now, .. } => {
                let (px, py) = self.at(*page, x, y);
                if now.is_some() || (px - from.0).hypot(py - from.1) > self.near(*page, 3.) { *now = Some(moved(mark, px - from.0, py - from.1, self.points(*page))); }
                true
            }
        };
        self.m.doing = doing;
        if mine { self.wake(); }
        mine
    }
    /// The words that are chosen get the marker's colour; the row of tools comes, with what saves it.
    pub fn mark_chosen(&mut self) {
        let words = self.marked;
        self.marking(true);
        if !self.m.on { return; }
        self.marked = words;
        let was = std::mem::replace(&mut self.m.tool, Highlight);
        self.m.doing = Doing::Words;
        self.end_mark();
        self.m.tool = was;
        self.wake();
    }
    pub fn end_mark(&mut self) {
        if let (Some((from, _)), true) = (self.m.lead.take(), self.m.out.take() == Some(false) && self.in_lane()) { self.comment_led(from); return; }
        // slowly toward how this hand presses: a stroke counts for a twentieth, a dot for nothing
        let (sum, n) = std::mem::take(&mut self.m.felt);
        if n >= 8. { let h = &mut self.kept.marks.hand; *h += (sum / n - *h) * 0.05; }
        match std::mem::replace(&mut self.m.doing, Doing::Nothing) {
            Doing::Nothing => {}
            Doing::Loop { page, p } => {
                let near = self.near(page, 6.);
                let b = p.chunks_exact(2).fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |r, q| [r[0].min(q[0]), r[1].min(q[1]), r[2].max(q[0]), r[3].max(q[1])]);
                if b[2] - b[0] < near && b[3] - b[1] < near { self.m.group = self.hit(page, p[0], p[1]).filter(|i| self.mark(*i).is_some_and(|m| m.1.is_some())).into_iter().collect(); }
                else {
                    let on = |m: &Mark| match &m.what {
                        What::Ink { p: l, .. } => { let n = l.len() / 2; l.chunks_exact(2).filter(|q| within(&p, q[0], q[1])).count() * 2 >= n }
                        _ => { let b = around(m); within(&p, b[0] + b[2] / 2., b[1] + b[3] / 2.) }
                    };
                    self.m.group = self.m.now.items.iter().filter(|i| i.page == page && on(&i.mark)).map(|i| Id::New(i.id))
                        .chain(self.m.old.get(&page).into_iter().flatten().filter(|o| !self.m.now.gone.contains(&(page, o.i)) && o.mark.as_ref().is_some_and(on)).map(|o| Id::Old(page, o.i))).collect();
                }
            }
            Doing::Carry { page, by, .. } => {
                if by.0.hypot(by.1) > self.near(page, 1.5) { let z = self.points(page); self.regroup(false, |m| Some(moved(m, by.0, by.1, z))); }
                else { self.hide_now(&[], &[page].into()); }
            }
            Doing::Shape { page, a, b } => {
                if (b.0 - a.0).hypot(b.1 - a.1) < self.near(page, 4.) { self.wake(); return; }
                let m = self.drawn(page, a, b);
                self.add(page, m);
            }
            Doing::Ink { page, mut p, mut v, mut w, c, soft, nib, press, ruled, .. } => {
                if !ruled && p.len() > 2 {
                    // the steadied line is a little behind: to where the hand was
                    let (px, py) = self.at(page, self.mouse.0, self.mouse.1);
                    if (px - p[p.len() - 2]).hypot(py - p[p.len() - 1]) > 0.2 { p.extend([px, py]); if let Some(l) = v.last().copied() { v.push(l); } }
                    ink::even(&mut p, EVEN);
                    if let (Some(n), false) = (nib, press) { n.ends(&p, &mut v); }
                }
                if let Some(n) = nib { v = self.nibbed(n, &p, &v); if page == PAD { let g = self.pad_fat(); v.iter_mut().for_each(|v| *v *= g); } w = v.iter().sum::<f32>() / v.len() as f32; }
                let (p, v) = ink::thin(&p, &v, 0.04);
                let m = Mark { what: What::Ink { p, w, soft, v }, c, s: String::new(), m: String::new(), own: String::new(), hand: vec![] };
                if page == PAD { self.pad_line(m); } else if page == SKETCH { self.sketch_line(m); } else { self.add(page, m); }
            }
            Doing::Rub { page: PAD, .. } => self.pad_rubbed(),
            Doing::Rub { page: SKETCH, .. } => self.sketch_rubbed(),
            Doing::Rub { cut, .. } => {
                if cut.is_empty() { return; }
                let mut s = self.m.now.clone();
                let mut items = vec![];
                for i in s.items { match cut.get(&Id::New(i.id)) { None => items.push(i), Some(l) => for m in l { self.m.count += 1; items.push(Item { id: self.m.count, page: i.page, mark: m.clone() }); } } }
                let mut old: Vec<_> = cut.iter().filter_map(|(i, l)| if let Id::Old(p, i) = i { Some((*p, *i, l)) } else { None }).collect();
                old.sort_by_key(|o| (o.0, o.1));
                for (p, i, l) in old { s.gone.insert((p, i)); for m in l { self.m.count += 1; items.push(Item { id: self.m.count, page: p, mark: m.clone() }); } }
                s.items = items;
                self.put_state(s);
            }
            Doing::Widen { id, page, now, .. } => match now { Some(m) => { if let What::Seal { key, w, .. } = &m.what { self.kept.marks.seal_wide.insert(key.clone(), *w); } let id = self.change(id, m); self.choose(Some(id), false); } None => self.hide_now(&[], &[page].into()) },
            Doing::Move { id, now, again, mark, .. } => match now {
                Some(m) => { let id = self.change(id, m); self.choose(Some(id), false); }
                None if again && kind(&mark) == Text => self.edit_text(id),
                None => self.pick(id),
            },
            Doing::Words => {
                let Some((a, b)) = self.range() else { return };
                self.marked = None;
                let (tool, mut s) = (self.m.tool, self.m.now.clone());
                for page in a.0..=b.0 {
                    let (pw, ph) = self.points(page);
                    let Some(t) = self.doc.as_ref().and_then(|d| d.texts.get(&page)) else { continue };
                    let (i, j) = (if page == a.0 { a.1 } else { 0 }, if page == b.0 { b.1 } else { t.chars.len() });
                    let r = |v: f32| (v * 100.).round() / 100.;
                    let q: Vec<[f32; 5]> = lines(t, i, j).into_iter().map(|b| { let (w, h) = ((b[2] - b[0]) * pw, (b[3] - b[1]) * ph); [r(b[0] * pw), r(b[1] * ph), r(w), r(h), f32::from(u8::from(j - i > 1 && h > 1.6 * w))] }).collect();
                    if q.is_empty() { continue; }
                    self.m.count += 1;
                    let what = match tool { Underline => What::Underline { q }, Strike => What::Strike { q }, Black => What::Black { q }, _ => What::Highlight { q } };
                    s.items.push(Item { id: self.m.count, page, mark: Arc::new(Mark { what, c: if tool == Black { GREY.into() } else { self.colour(tool) }, s: String::new(), m: String::new(), own: String::new(), hand: vec![] }) });
                }
                self.put_state(s);
            }
        }
        self.wake();
    }

    /// The figure from a to b, or the place to be blacked out.
    fn drawn(&self, page: usize, a: (f32, f32), b: (f32, f32)) -> Mark {
        if self.m.tool != Black { return figure(self.kept.marks.form, a, b, self.thick(Shape), self.colour(Shape)); }
        let f = |v: f32| (v * 100.).round() / 100.;
        // letters are taken whole: half a letter can still be guessed
        let (a, b) = if let (Some(t), (w, h)) = (self.doc.as_ref().and_then(|d| d.texts.get(&page)), self.points(page)) {
            let own = [a.0.min(b.0) / w, a.1.min(b.1) / h, a.0.max(b.0) / w, a.1.max(b.1) / h];
            let r = t.chars.iter().zip(&t.boxes).filter(|(c, q)| !c.is_whitespace() && !c.is_control() && q[2] > q[0] && crate::blackout::covers(&own, q)).fold(own, |r, (_, q)| [r[0].min(q[0]), r[1].min(q[1]), r[2].max(q[2]), r[3].max(q[3])]);
            ((r[0] * w, r[1] * h), (r[2] * w, r[3] * h))
        } else { (a, b) };
        Mark { what: What::Black { q: vec![[f(a.0.min(b.0)), f(a.1.min(b.1)), f((a.0 - b.0).abs()), f((a.1 - b.1).abs()), 0.]] }, c: GREY.into(), s: String::new(), m: String::new(), own: String::new(), hand: vec![] }
    }
    /// Every place where the searched words stand, to be blacked out.
    fn black_all(&mut self) {
        let Some(d) = &self.doc else { return };
        if self.find.looked.len() < d.sizes.len() { self.message = tr("まだ検索しています。終わってからもう一度押してください。").into(); return; }
        let mut s = self.m.now.clone();
        for (page, a, b) in &self.find.hits {
            let (Some(t), (pw, ph)) = (d.texts.get(page), d.sizes[*page]) else { continue };
            let what = What::Black { q: lines(t, *a, *b).into_iter().map(|b| [b[0] * pw, b[1] * ph, (b[2] - b[0]) * pw, (b[3] - b[1]) * ph, 0.].map(|v| (v * 100.).round() / 100.)).collect() };
            if s.items.iter().any(|i| i.page == *page && i.mark.what == what) { continue; }
            self.m.count += 1;
            s.items.push(Item { id: self.m.count, page: *page, mark: Arc::new(Mark { what, c: GREY.into(), s: String::new(), m: String::new(), own: String::new(), hand: vec![] }) });
        }
        if s.items.len() > self.m.now.items.len() { self.put_state(s); }
    }
    /// The mark of a seal is put on the page, ready to be moved.
    pub fn put_seal(&mut self, page: usize, m: Mark) { self.message.clear(); let id = self.add(page, m); self.m.tool = Select; self.choose(Some(id), false); }
    /// What was written by hand and chosen with the loop becomes a signature to be used again.
    fn seal_of_group(&mut self) {
        let l: Vec<Mark> = self.m.group.iter().filter_map(|i| self.mark(*i)?.1).filter(|m| kind(m) == Pen).collect();
        let b = corners(l.iter().map(around));
        let (w, h) = (b[2] - b[0] + 4., b[3] - b[1] + 4.);
        if l.is_empty() || w <= 0. || h <= 0. { return; }
        let k = (900. / w.max(h)).min(8.);
        let (pw, ph) = (((w * k) as i32).max(1), ((h * k) as i32).max(1));
        let mut px = vec![0xff_ffffu32; (pw * ph) as usize];
        let mut c = Canvas { px: &mut px, w: pw, h: ph, clip: Rect::new(0, 0, pw, ph), night: false, glow: false };
        let r = Rect::new(-((b[0] - 2.) * k) as i32, -((b[1] - 2.) * k) as i32, 0, 0);
        for m in &l { self.draw_mark(&mut c, m, r, k); }
        let s = crate::seals::Seal { w: pw as usize, h: ph as usize, px: px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]).collect() };
        self.seal_new(Ok(s));
        let key = self.kept.marks.seal.clone();
        self.kept.marks.seal_wide.insert(key, w - 4.);
        self.take(Seal);
    }
    pub fn blacks(&self) -> bool { self.m.now.items.iter().any(|i| matches!(i.mark.what, What::Black { .. })) }
    /// The answer was yes: into another file, with the black places empty for good.
    pub fn save_black(&mut self) {
        let Some(path) = self.doc.as_ref().map(|d| d.path.clone()) else { return };
        let Some(to) = self.where_to(&path, tr("-墨消し")) else { return };
        if to == path || to.exists() && path.canonicalize().ok() == to.canonicalize().ok() { self.message = tr("元のファイルは残します。別の名前にしてください。").into(); self.wake(); return; }
        self.wake();
        if self.blacking.is_some() { return; }
        self.auto_take(true);
        let made = std::fs::read(self.source().unwrap_or(path.clone())).map_err(|e| e.to_string()).and_then(|b| self.with_marks(b));
        let bytes = match made { Ok(b) => b, Err(e) => { self.message = say!("保存できませんでした: {e}", "Could not save: {e}"); return; } };
        // the window goes on meanwhile
        let (from, file) = (self.engine.black_begin(bytes, self.spots()), to.clone());
        self.message = tr("墨消ししています…").into();
        self.blacking = Some((path, to, self.m.now.n, std::thread::spawn(move || { let (b, told) = from.recv().map_err(|_| "PDFium".to_string())??; replace(&file, &b).map_err(|e| e.to_string())?; Ok(told) })));
    }
    pub fn black_done(&mut self) {
        if !self.blacking.as_ref().is_some_and(|b| b.3.is_finished()) { return; }
        let (path, to, n, h) = self.blacking.take().unwrap();
        self.wake();
        let told = match h.join().unwrap_or(Err("PDFium".into())) { Ok(t) => t, Err(e) => { self.message = say!("保存できませんでした: {e}", "Could not save: {e}"); return; } };
        self.recent(&to);
        // on with the new file, unless something else was done meanwhile
        if self.doc.as_ref().is_some_and(|d| d.path == path) && self.m.now.n == n && !self.m.typing() && !self.m.forms.dirty() && self.e.is_none() && self.p.is_none() && self.ask.is_none() {
            let place = self.here();
            self.m.anew(true);
            self.again(to, place);
        }
        let mut t = String::from(tr("墨消しして保存しました。消えたことも確かめました。"));
        if !told.same.is_empty() {
            let l: Vec<String> = told.same.iter().take(6).map(|p| (p + 1).to_string()).collect();
            let l = l.join(", ") + if told.same.len() > 6 { "…" } else { "" };
            t += &say!("ただし、同じ言葉が {l} ページに残っています。", " But the same words can still be read on page {l}.");
        }
        if told.other > 0 { t += tr("しおりやメモなど、本文の外にも同じ言葉が残っています。"); }
        self.message = t;
    }
    /// The places to be blacked out, in shares of their pages.
    fn spots(&self) -> Vec<crate::blackout::Spot> {
        self.m.now.items.iter().filter_map(|i| if let What::Black { q } = &i.mark.what { Some((i.page, q)) } else { None })
            .flat_map(|(p, q)| { let (w, h) = self.points(p); q.iter().map(move |q| (p, [q[0] / w, q[1] / h, (q[0] + q[2]) / w, (q[1] + q[3]) / h])) }).collect()
    }

    // ---- saving
    /// Asks where a new file goes.
    pub fn where_to(&mut self, path: &Path, more: &str) -> Option<PathBuf> {
        let name = format!("{}{more}.pdf", path.file_stem().unwrap_or_default().to_string_lossy());
        let mut f = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name(name);
        if let Some(p) = path.parent() { f = f.set_directory(p); }
        if let Some(w) = &self.window { f = f.set_parent(&**w); }
        let mut p = test::save_name().or_else(|| f.save_file())?;
        // the dialog asked about the name without .pdf only
        if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) { p.as_mut_os_string().push(".pdf"); if p.exists() { self.message = say!("{} はもうあります。別の名前にしてください。", "{} exists already. Choose another name.", p.file_name().unwrap_or_default().to_string_lossy()); self.wake(); return None; } }
        Some(p)
    }
    /// The file's bytes with what was marked since.
    /// What is to be blacked out is always gone from them for good: a black box over the words is never written.
    pub fn written(&mut self, bytes: Vec<u8>) -> Result<Vec<u8>, String> {
        let (bytes, spots) = (self.with_marks(bytes)?, self.spots());
        if spots.is_empty() { return Ok(bytes); }
        self.engine.black_begin(bytes, spots).recv().map_err(|_| "PDFium".to_string())?.map(|x| x.0)
    }
    /// With the marks and fields; what is to be blacked out is not in it yet.
    /// What was done to each page, without the work of putting it into words: that can be done elsewhere.
    pub fn drafts(&mut self) -> Vec<Draft> {
        let now = when();
        let pages: BTreeSet<usize> = self.m.now.items.iter().filter(|i| !matches!(i.mark.what, What::Black { .. })).map(|i| i.page).chain(self.m.now.gone.iter().map(|g| g.0)).chain(self.m.now.said.keys().map(|k| k.0)).collect();
        pages.into_iter().map(|page| {
            let (w, h) = self.points(page);
            let add = self.m.now.items.iter().filter(|i| i.page == page && !matches!(i.mark.what, What::Black { .. })).map(|i| i.mark.clone()).collect();
            let pics = self.m.now.items.iter().filter(|i| i.page == page).filter_map(|i| if let What::Seal { key, .. } = &i.mark.what { Some((key.clone(), self.seals.get(key)?)) } else { None }).collect();
            Draft { now: now.clone(), add, change: Change { page, w, h, add: vec![], pics, remove: self.m.now.gone.iter().filter(|g| g.0 == page).map(|g| g.1).collect(),
                say: self.m.now.said.iter().filter(|(k, _)| k.0 == page && !self.m.now.gone.contains(k)).map(|(k, v)| (k.1, v.clone())).collect() } }
        }).collect()
    }
    fn with_marks(&mut self, bytes: Vec<u8>) -> Result<Vec<u8>, String> {
        let changes: Vec<Change> = self.drafts().into_iter().map(Draft::change).collect();
        let blanks = self.m.forms.changed();
        let bytes = if blanks.is_empty() { bytes } else { crate::forms::fill(bytes, &blanks, NOTO)? };
        if changes.is_empty() { return if blanks.is_empty() && self.blacks() && !marks::whole_file(&bytes) { self.engine.copy().ok_or("PDFium".into()) } else { Ok(bytes) }; }
        marks::write(bytes, &changes, NOTO).or_else(|e| {
            if e != "damaged" && !e.starts_with("read: ") { return Err(e); }
            // a file with a wrong table is written anew by PDFium first
            marks::write(self.engine.copy().ok_or(e)?, &changes, NOTO)
        })
    }
    /// true: it is in the file.
    pub fn save(&mut self, other: bool) -> bool {
        self.commit();
        self.choose(None, false);
        self.auto_take(true);
        if !self.m.dirty() && !self.m.pending() && !other { return false; }
        if self.blacks() { self.ask = Some((Ask::Black, Field::default())); self.wake(); return false; }
        let Some(d) = &self.doc else { return false };
        let (path, seen) = (d.path.clone(), d.stamp);
        let mut to = path.clone();
        if other {
            let Some(p) = self.where_to(&path, tr("-書き込み")) else { return false };
            to = p;
        }
        if to == path && self.spares(false) { return false; }
        if to == path && stamp(&path) != seen { self.message = tr("このファイルは、ほかのアプリで変わりました。「別名で保存」してください。").into(); self.wake(); return false; }
        let held = self.m.held.take().and_then(|h| h.join().ok().flatten()).or_else(|| std::fs::read(self.source()?).ok());
        let Some(bytes) = held else { self.message = tr("ファイルを読めませんでした。").into(); self.wake(); return false };
        let keep = bytes.clone();
        let out = self.written(bytes);
        let done = out.and_then(|b| { if to == path { self.engine.close(); } replace(&to, &b).map_err(|e| e.to_string()) });
        if let Err(e) = done {
            self.m.held = Some(std::thread::spawn(move || Some(keep)));
            self.message = if let Some(c) = e.strip_prefix("glyph:") { say!("「{c}」は書けない文字です。この文字を除いてから保存してください。", "\"{c}\" cannot be written. Take it out, then save.") } else if e == "protected" { tr("この PDF は保護されているので、書き込めません。").into() } else { say!("保存できませんでした: {e}", "Could not save: {e}") };
            // the engine let go of the file: it has to read it again to go on, the marks stay
            if to == path { self.engine.open(self.gen, self.source().unwrap_or(path), self.word.clone(), None, self.lay.spin); }
            self.wake();
            return false;
        }
        let place = self.here();
        if to != path { self.recent(&to); }
        self.m.anew(true);
        self.again(to, place);
        true
    }

    // ---- drawing
    fn draw_mark(&mut self, c: &mut Canvas, m: &Mark, r: Rect, k: f32) {
        let (col, x0, y0) = (rgb(&m.c), r.x as f32, r.y as f32);
        let b = |x: f32, y: f32, w: f32, h: f32| { let (a, b) = ((x0 + x * k).round() as i32, (y0 + y * k).round() as i32); Rect::new(a, b, (x0 + (x + w) * k).round() as i32 - a, ((y0 + (y + h) * k).round() as i32 - b).max(1)) };
        match &m.what {
            What::Highlight { q } => for q in q { c.marker(b(q[0], q[1], q[2], q[3]), col); },
            What::Seal { x, y, w, h, key } => { let r = b(*x, *y, *w, *h); self.draw_seal(c, key, r); }
            // not yet done: what lies under it can still be read; before an audience it is black at once
            What::Black { q } => for q in q { let r = b(q[0], q[1], q[2], q[3]); if col == 0 || self.p.is_some() || self.stage.is_some() || self.solid { c.fill(r, 0); } else { c.marker(r, col); c.frame(r, 0x17181a, (1.2 * self.s).round().max(1.) as i32); } },
            What::Strike { q } => for q in q { if q[4] != 0. { let t = (q[2] * 0.07).max(0.6); c.fill(b(q[0] + (q[2] - t) / 2., q[1], t, q[3]), col); } else { let t = (q[3] * 0.07).max(0.6); c.fill(b(q[0], q[1] + q[3] * 0.52 - t / 2., q[2], t), col); } },
            What::Underline { q } => for q in q { if q[4] != 0. { let t = (q[2] * 0.07).max(0.6); c.fill(b(q[0] + q[2] - t, q[1], t, q[3]), col); } else { let t = (q[3] * 0.07).max(0.6); c.fill(b(q[0], q[1] + q[3] - t, q[2], t), col); } },
            What::Ink { p, v, soft, .. } if !v.is_empty() && v.len() * 2 == p.len() => {
                let l: Vec<(f32, f32)> = p.chunks_exact(2).map(|p| (x0 + p[0] * k, y0 + p[1] * k)).collect();
                let v: Vec<f32> = v.iter().map(|v| (v * k).max(0.9)).collect();
                c.outlines(&marks::shape(&l, &v), col, *soft);
            }
            What::Ink { p, w, soft, .. } => { let l: Vec<(f32, f32)> = p.chunks_exact(2).map(|p| (x0 + p[0] * k, y0 + p[1] * k)).collect(); c.line(&l, w * k, col, *soft); }
            What::Text { x, y, w, h, size, lines, bg, .. } => { if !bg.is_empty() { c.fill(b(x - marks::PAD, y - marks::PAD, w + 2. * marks::PAD, h + 2. * marks::PAD), rgb(bg)); } for (i, l) in lines.iter().enumerate() { self.m.font.base(c, l, x0 + x * k, (y0 + (y + size * (LINE * i as f32 + BASE)) * k).round() as i32, size * k, col); } }
            What::Note { x, y } => {
                let q = b(*x + 1., *y + 1., NOTE - 2., NOTE - 2.);
                c.fill(q, 0x404040);
                let t = (0.8 * k).round().max(1.) as i32;
                c.fill(Rect::new(q.x + t, q.y + t, q.w - 2 * t, q.h - 2 * t), col);
                for i in 1..4 { c.fill(b(x + NOTE * 0.22, y + NOTE * 0.25 * i as f32 - 0.4, NOTE * if i == 3 { 0.33 } else { 0.56 }, 0.8), 0x404040); }
            }
        }
    }
    /// The page's own picture, when there is one of just this size.
    fn page_pic(&self, page: usize, r: Rect) -> Option<&Pic> {
        let p = match &self.p { Some(p) => &p.pics.get(&(page, r.w as usize, r.h as usize))?.1, None => self.doc.as_ref()?.pics.get(&page)? };
        ((p.w as i32, p.h as i32) == (r.w, r.h)).then_some(p)
    }
    /// The marks that lie on a page, the lowest first; what the eraser has left of them, in the order they have when it is lifted.
    fn lying(&self, page: usize, not: impl Fn(Id) -> bool) -> Vec<Arc<Mark>> {
        let none = HashMap::new();
        let cut = if let Doing::Rub { cut, page: p, .. } = &self.m.doing { if *p == page { cut } else { &none } } else { &none };
        let mut l: Vec<Arc<Mark>> = self.m.seen.get(&page).into_iter().flatten().cloned().chain(self.m.leaving.get(&page).cloned().unwrap_or_default()).collect();
        for i in self.m.now.items.iter().filter(|i| i.page == page && !not(Id::New(i.id))) { match cut.get(&Id::New(i.id)) { Some(q) => l.extend(q.iter().cloned()), None => l.push(i.mark.clone()) } }
        let mut old: Vec<(usize, &Vec<Arc<Mark>>)> = cut.iter().filter_map(|(i, q)| if let Id::Old(_, i) = i { Some((*i, q)) } else { None }).collect();
        old.sort_by_key(|o| o.0);
        l.extend(old.into_iter().flat_map(|o| o.1.iter().cloned()));
        l.sort_by_key(|m| kind(m) != Highlight);                       // the markers' colour lies below the rest
        l
    }
    /// While the eraser is down: where the window is different from the last frame. None: all of it has to be drawn.
    /// r: where the page is; was: that, and the eraser's circle then; here: the pointer is in this window.
    pub fn rub_place(&mut self, was: Option<(Rect, Rect)>, r: Rect, here: bool) -> (Option<Rect>, Option<(Rect, Rect)>) {
        let Some(page) = self.rubbing() else { return (None, None) };
        if self.page_pic(page, r).is_none() { return (None, None); }
        let far = f64::from(self.thick(Eraser)) * self.s + 5.;
        let ring = Rect::new((self.mouse.0 - far) as i32, (self.mouse.1 - far) as i32, (2. * far) as i32 + 2, (2. * far) as i32 + 2);
        let ring = if here { ring } else { Rect::new(r.x, r.y, 0, 0) };
        let place = was.filter(|w| w.0 == r).map(|w| {
            let l = self.lying(page, |_| false);
            let new = self.draw_layer(None, page, r, l);
            [Some(w.1), Some(ring), new.map(|n| Rect::new(n.x + r.x, n.y + r.y, n.w, n.h))].into_iter().flatten().filter(|q| q.w > 0).reduce(Rect::with).unwrap_or(ring)
        });
        (place, Some((r, ring)))
    }
    /// The page with these marks, out of what was drawn before (layers.rs). c: None: it is only brought up to date. Where on the
    /// page it has changed.
    fn draw_layer(&mut self, c: Option<&mut Canvas>, page: usize, r: Rect, l: Vec<Arc<Mark>>) -> Option<Rect> {
        let k = r.w as f32 / self.points(page).0;
        let solid = self.p.is_some() || self.stage.is_some() || self.solid;
        let mut all = std::mem::take(&mut self.m.layers);
        // out of its place for a moment: drawing a mark needs all of this
        let empty = Pic { w: 0, h: 0, px: vec![] };
        let at = (page, r.w as usize, r.h as usize);
        let slot = |a: &mut App, new: Pic| -> Pic { match &mut a.p { Some(p) => std::mem::replace(&mut p.pics.get_mut(&at).unwrap().1, new), None => std::mem::replace(a.doc.as_mut().unwrap().pics.get_mut(&page).unwrap(), new) } };
        let base = slot(self, empty);
        let mut layer = all.take(page, &base, solid);
        let place = |m: &Mark| { let b = around(m); let by = 4. + if let What::Text { size, .. } = m.what { size * k * 0.5 } else { 0. }; let (x, y) = ((b[0] * k - by).floor() as i32, (b[1] * k - by).floor() as i32); Rect::new(x, y, (b[2] * k + 2. * by).ceil() as i32 + 1, (b[3] * k + 2. * by).ceil() as i32 + 1) };
        let new = layer.show(&base, l, place, |c, m| self.draw_mark(c, m, Rect::new(0, 0, r.w, r.h), k));
        slot(self, base);
        if let Some(c) = c { c.picture(r, &layer.pic); }
        all.put(layer);
        self.m.layers = all;
        new
    }
    pub fn draw_marks(&mut self, c: &mut Canvas, page: usize, r: Rect) {
        let k = r.w as f32 / self.points(page).0;
        let editing = self.m.edit.as_ref().and_then(|e| e.id);
        let (mut hold, mut extra) = (None, None);
        match &self.m.doing {
            Doing::Ink { page: p, p: l, v, w, c, soft, nib, .. } if *p == page => extra = Some(Mark { what: What::Ink { p: l.clone(), w: *w, soft: *soft, v: nib.map_or(vec![], |n| self.nibbed(n, l, v)) }, c: c.clone(), s: String::new(), m: String::new(), own: String::new(), hand: vec![] }),
            Doing::Move { id, page: p, now: Some(m), .. } | Doing::Widen { id, page: p, now: Some(m), .. } if *p == page => { hold = Some(*id); extra = Some(m.clone()); }
            _ => {}
        }
        let carried = if let Doing::Carry { page: p, by, .. } = &self.m.doing { (*p == page).then_some(*by) } else { None };
        if let Doing::Shape { page: p, a, b } = &self.m.doing { if *p == page { extra = Some(self.drawn(page, *a, *b)); } }
        let rest: Vec<Mark> = if let Some(by) = carried { let z = self.points(page); self.m.group.iter().filter_map(|i| self.mark(*i)).filter_map(|m| m.1).map(|m| moved(&m, by.0, by.1, z)).collect() } else { vec![] };
        let mut l = self.lying(page, |i| Some(i) == editing || Some(i) == hold || carried.is_some() && self.m.group.contains(&i));
        // with the eraser always: it asks what of the picture has changed, and does not wait for it when it is set down
        if (l.len() >= layers::MANY || self.rubs()) && self.page_pic(page, r).is_some() {
            self.draw_layer(Some(c), page, r, l);
            l = vec![];
        }
        l.extend(rest.into_iter().chain(extra.clone()).map(Arc::new));
        l.sort_by_key(|m| kind(m) != Highlight);
        for m in &l { self.draw_mark(c, m, r, k); }
        let main = if self.dark { DARK.main } else { LIGHT.main };
        let b = extra.as_ref().filter(|_| hold.is_some()).map(around).or_else(|| self.m.chosen.and_then(|i| match (i, self.mark(i)?) { (_, (p, Some(m), _)) if p == page => Some(around(&m)), (Id::Old(p, n), _) if p == page => self.m.old[&p].iter().find(|o| o.i == n).map(|o| o.area), _ => None }));
        if let Some(b) = b { let t = (1.5 * self.s).round() as i32; c.frame(place(b, r, k, t + 2), main, t); }
        if hold.is_none() { if let Some(g) = self.grip().filter(|g| g.1 == page) { c.button(g.3, 0xffffff, main, (3. * self.s) as i32); } }
        if let Some(b) = self.group_box(page).filter(|_| self.m.tool == Loop) {
            let by = carried.unwrap_or((0., 0.));
            dashes(c, place([b[0] + by.0, b[1] + by.1, b[2], b[3]], r, k, (6. * self.s) as i32), main, (1.4 * self.s) as f32, (6. * self.s) as f32);
        }
        if let Doing::Loop { page: p, p: l } = &self.m.doing {
            if *p == page { let q: Vec<(f32, f32)> = l.chunks_exact(2).map(|q| (r.x as f32 + q[0] * k, r.y as f32 + q[1] * k)).collect(); c.line(&q, (1.4 * self.s) as f32, main, false); if let (Some(a), Some(b)) = (q.first(), q.last()) { c.line(&[*b, *a], (0.8 * self.s) as f32, k_soft(self.dark), false); } }
        }
        // the text being written
        if self.m.edit.as_ref().is_some_and(|e| e.page == page) {
            let e = self.m.edit.take().unwrap();
            let ((t, caret), z) = (e.area.shown(), e.size * k);
            let wide = e.room(self.points(page).0);
            let rows = broken(&t, wide / e.size, |c| self.m.font.step(c));
            let (x, y) = (r.x as f32 + e.x * k, r.y as f32 + e.y * k);
            let long = rows.iter().map(|r| t[r.0..r.1].iter().map(|c| self.m.font.step(*c)).sum::<f32>()).fold(0., f32::max);
            let at = Rect::new(x as i32 - 3, y as i32 - 1, ((long + 0.35).clamp(1.2, wide / e.size + 0.35) * z) as i32 + 6, (rows.len() as f32 * z * LINE) as i32 + 2);
            c.fill(at, if e.bg.is_empty() { 0xfffdf4 } else { rgb(&e.bg) });
            c.frame(at, main, 1);
            let caret = write_rows(c, &mut self.m.font, &t, &rows, caret, (x, y), z, z * LINE, BASE, rgb(&e.c), e.area.all);
            self.m.caret = Some(caret);
            self.m.edit = Some(e);
        }
    }
    /// The ground of the row under the bar; the middle of its first band, and whether there are two.
    pub fn row_ground(&self, c: &mut Canvas, k: &Colours) -> (i32, bool) {
        let px = |v: f64| (v * self.s).round() as i32;
        let (y, wide, n) = (self.strip() as i32 + px(BAR), self.size.0 as i32, self.bands());
        let tall = px(ROW * f64::from(n));
        c.fill(Rect::new(0, y, wide, tall), k.panel);
        c.fill(Rect::new(0, y + tall - 1, wide, 1), k.line);
        (y + px(ROW) / 2, n == 2)
    }
    /// A box of this size under what is `at`, or above it where there is no room, within the pages' part of the window.
    pub fn next_to(&self, at: Rect, w: i32, h: i32) -> Rect {
        let (px, (left, top, vw, vh)) = (|v: f64| (v * self.s).round() as i32, self.view());
        let x = (at.x + at.w / 2 - w / 2).min((left + vw - ROLL * self.s) as i32 - w - px(4.)).max(left as i32 + px(4.));
        let y = if at.y + at.h + h < (top + vh) as i32 { at.y + at.h } else { (at.y - h).max(top as i32 + px(4.)) };
        Rect::new(x, y, w, h)
    }
    /// The tools and what they can be set to stand in the bar itself, in one line, and nothing comes and goes under it: where the window
    /// is wide enough for that (the user, 2026-12-31).
    pub fn one_bar(&self) -> bool { self.size.0 >= ONE * self.s && self.doc.is_some() && self.p.is_none() && self.e.is_none() }
    /// How much room the tools take in the bar; with room kept for their settings, so that they stay where they are whatever is chosen.
    pub fn tools_wide(&self) -> i32 { let px = |v: f64| (v * self.s).round() as i32; if self.one_bar() { px(36.) * 9 + px(12.) + px(SETS) } else { px(36.) * (8 + i32::from(!self.few())) + px(12.) } }
    /// Is the tool one of those that always stand in the bar?
    fn few(&self) -> bool { matches!(self.m.tool, Select | Pen | Highlight | Eraser) }
    /// The tools, from x on: what one writes with, the comments, all the others behind three dots, and back.
    pub fn draw_tools(&mut self, c: &mut Canvas, k: &Colours, mut x: i32, mid: i32) -> i32 {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let now = if self.m.on { self.set_for() } else { Select };
        let mut l = vec![Select, Pen, Highlight, Eraser];
        if !l.contains(&now) { l.push(now); }
        for t in l {
            let r = Rect::new(x, mid - px(17.), px(34.), px(34.));
            c.flat(r, now == t, r.has(self.mouse.0, self.mouse.1), k, px(8.));
            self.icon(c, t, (r.x as f32 + r.w as f32 / 2., mid as f32), if now == t { k.ink } else { k.soft });
            self.buttons.push((r, Do::Tool(t)));
            x += px(36.);
        }
        // while a comment waits for its place, the button is as strong as one that is being pressed
        if self.m.adding.is_some() {
            let r = Rect::new(x, mid - px(17.), px(34.), px(34.));
            c.button(r, k.main, k.main, px(8.));
            icons::draw(c, s as f32, Do::Lane, ((r.x + r.w / 2) as f32, mid as f32), 0xffffff);
            self.buttons.push((r, Do::Lane));
            x += px(36.);
        } else { x += self.press_place(c, k, x, mid, tr("コメント"), Do::Lane, self.lay.lane, false, false) + px(2.); }
        x += self.press_place(c, k, x, mid, tr("その他の道具"), Do::Kit, self.m.kit, false, false) + px(5.);
        c.fill(Rect::new(x, mid - px(10.), px(1.).max(1), px(20.)), k.line);
        x += px(5.);
        for (n, d, none) in [(tr("元に戻す"), Do::Undo, self.m.past.is_empty()), (tr("やり直す"), Do::Redo, self.m.future.is_empty())] {
            if none { icons::draw(c, s as f32, d, ((x + px(17.)) as f32, mid as f32), k.line); } else { self.press_place(c, k, x, mid, n, d, false, false, false); }
            x += px(36.);
        }
        x
    }
    /// The other tools with their names.
    pub fn draw_kit(&mut self, c: &mut Canvas, k: &Colours) {
        let Some(from) = self.buttons.iter().find(|b| b.1 == Do::Kit).map(|b| b.0).filter(|_| self.m.kit) else { return };
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let l: Vec<(Tool, String)> = TOOLS.iter().filter(|t| offered(t.0) && !matches!(t.0, Select | Pen | Highlight | Eraser | Note)).map(|t| (t.0, tr(t.1).to_string())).collect();
        let z = 14. * s as f32;
        let w = l.iter().map(|t| self.words.wide(&t.1, z) as i32).max().unwrap_or(0) + px(66.);
        let b = Rect::new((from.x + from.w / 2 - w / 2).min(self.size.0 as i32 - w - px(6.)).max(px(6.)), from.y + from.h + px(8.), w, px(38.) * l.len() as i32 + px(10.));
        c.button(b, k.panel, k.line, px(10.));
        self.buttons.push((b, Do::List));
        for (i, (t, n)) in l.into_iter().enumerate() {
            let q = Rect::new(b.x + px(5.), b.y + px(5.) + px(38.) * i as i32, b.w - px(10.), px(38.));
            let on = self.m.tool == t;
            c.flat(q, on, q.has(self.mouse.0, self.mouse.1), k, px(7.));
            self.icon(c, t, ((q.x + px(20.)) as f32, (q.y + q.h / 2) as f32), if on { k.ink } else { k.soft });
            self.words.put(c, &n, (q.x + px(40.)) as f32, q.y + q.h / 2, z, if on { k.ink } else { k.text });
            self.buttons.push((q, Do::Tool(t)));
        }
    }
    /// The tool the row is for: not the eraser or the pen that is there for a moment only.
    fn set_for(&self) -> Tool { self.m.pad.held().or(self.m.spare).unwrap_or(self.m.tool) }
    /// Is there something to set? Then there is a row for it under the bar, so that nothing lies on the page (the user, 2026-12-30).
    fn has_row(&self) -> bool { self.doc.is_some() && !self.one_bar() && self.p.is_none() && self.e.is_none() && self.m.on && !matches!(self.set_for(), Select | Loop) }
    /// The row comes or goes, and the page stays where it is on the screen. Only at the very top of a file it makes room,
    /// unless a pen has just been set down there.
    pub fn settle_row(&mut self) {
        let has = self.has_row();
        if has == self.row { return; }
        let (was, top) = (self.view().1, self.y <= 0.);
        self.row = has;
        if self.doc.as_ref().is_none_or(|d| d.sheets.is_empty()) { return; }
        let by = self.view().1 - was;
        self.to = self.to.map(|t| t + by);
        if by < 0. || !top || self.m.by_pen { self.y += by; }
        if by < 0. { self.hold(); }
    }
    /// The same, for a file that is about to be put in its place.
    pub fn take_row(&mut self) { self.row = self.has_row(); }
    /// What the tool can be set to.
    pub fn draw_set(&mut self, c: &mut Canvas, k: &Colours) {
        if !self.row { return; }
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let (left, top, vw, _) = self.view();
        let h = px(ROW);
        let mid = top as i32 - h / 2;
        // the eraser for as long as the pen's button is held: the row stays as it is
        let now = self.set_for();
        let tool = std::mem::replace(&mut self.m.tool, now);
        // once for its width, out of sight
        let (all, n) = (std::mem::replace(&mut c.clip, Rect::default()), self.buttons.len());
        let mut w = self.draw_setting(c, k, 0, mid) + px(16.);
        self.buttons.truncate(n);
        // more than the window is wide: all of it, smaller
        let less = (self.size.0 / f64::from(w)).clamp(0.6, 1.);
        if less < 1. { self.s = s * less; w = (f64::from(w) * less) as i32; }
        c.clip = all;
        let x = ((left + vw / 2.) as i32 - w / 2).min(self.size.0 as i32 - w - px(6.)).max(0);
        self.draw_setting(c, k, x + (f64::from(px(8.)) * less) as i32, mid);
        (self.m.tool, self.s) = (tool, s);
    }
    /// The same in the bar, between the tools and what is at its right: of the mark that is chosen, else of the tool.
    pub fn draw_set_in(&mut self, c: &mut Canvas, k: &Colours, x: i32, end: i32, mid: i32) {
        if !self.m.on { return; }
        let s = self.s;
        let now = self.set_for();
        let tool = std::mem::replace(&mut self.m.tool, now);
        let (all, n) = (std::mem::replace(&mut c.clip, Rect::default()), self.buttons.len());
        let set = |a: &mut App, c: &mut Canvas, x: i32| if a.holds() { a.draw_held(c, k, x, mid) } else if a.beside_no() { a.draw_words(c, k, x, mid) } else if !matches!(a.m.tool, Select | Loop) { a.draw_setting(c, k, x, mid) } else { x };
        let w = set(self, c, 0);
        self.buttons.truncate(n);
        c.clip = all;
        let from = x + (10. * s) as i32;
        // more than there is room for: all of it, smaller
        let less = (f64::from(end - from) / f64::from(w.max(1))).clamp(0.55, 1.);
        if w > 0 {
            c.fill(Rect::new(x + (2. * s) as i32, mid - (10. * s) as i32, s.round().max(1.) as i32, (20. * s) as i32), k.line);
            self.s = s * less;
            set(self, c, from);
        }
        (self.m.tool, self.s) = (tool, s);
    }
    /// From x on; back: where it ended.
    fn draw_setting(&mut self, c: &mut Canvas, k: &Colours, mut x: i32, mid: i32) -> i32 {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let t = self.m.tool;
        if t == Pen { x = self.nib_row(c, k, x, mid) + px(6.); }
        if t == Eraser { let w = self.kept.marks.whole; x += self.small(c, k, x, mid, tr("触れた所だけ"), Do::Whole, !w); x += self.small(c, k, x - 1, mid, tr("線ごと"), Do::Whole, w) + px(10.); }
        if t == Highlight {
            for (a, n) in [(Along::Words, tr("文字")), (Along::Straight, tr("まっすぐ")), (Along::Free, tr("自由"))] { let on = self.kept.marks.along == a; x += self.small(c, k, x, mid, n, Do::Along(a), on) + px(1.); }
            x += px(6.);
        }
        if t == Shape {
            for f in [Form::Line, Form::Arrow, Form::Box, Form::Round] {
                let r = Rect::new(x, mid - px(15.), px(32.), px(30.));
                let on = self.kept.marks.form == f;
                c.flat(r, on, r.has(self.mouse.0, self.mouse.1), k, px(7.));
                let (cx, cy, z, w, col) = ((r.x + r.w / 2) as f32, mid as f32, 7. * s as f32, 1.5 * s as f32, if on { k.ink } else { k.soft });
                let mut l = |p: &[(f32, f32)]| c.line(&p.iter().map(|q| (cx + q.0 * z, cy + q.1 * z)).collect::<Vec<_>>(), w, col, false);
                match f {
                    Form::Line => l(&[(-1., 0.8), (1., -0.8)]),
                    Form::Arrow => { l(&[(-1., 0.8), (1., -0.8)]); l(&[(0.1, -0.85), (1., -0.8)]); l(&[(1., -0.8), (0.75, 0.05)]); }
                    Form::Box => for e in [(-1., -0.8), (1., -0.8), (1., 0.8), (-1., 0.8), (-1., -0.8)].windows(2) { l(e); },
                    Form::Round => l(&(0..=24).map(|i| { let t = i as f32 / 24. * std::f32::consts::TAU; (t.cos(), 0.9 * t.sin()) }).collect::<Vec<_>>()),
                }
                self.buttons.push((r, Do::Form(f)));
                x += px(33.);
            }
            x += px(6.);
        }
        if t == Black && self.find.on && !self.find.hits.is_empty() { x += self.small(c, k, x, mid, &say!("検索した語をすべて（{}）", "All that was found ({})", self.find.hits.len()), Do::BlackAll, false) + px(10.); }
        if t == Black && self.blacks() { x += self.small(c, k, x, mid, tr("墨消しして保存"), Do::Save, true) + px(10.); }
        if t == Seal { x = self.draw_seals(c, k, x, mid); }
        if !matches!(t, Select | Eraser | Loop | Black | Seal) {
            let (on, l) = (self.colour(t), self.inks(t).clone());
            x += px(4.);
            for (i, o) in l.iter().enumerate() { self.dot(c, k, x, mid, o, *o == on, Do::Colour(i)); x += px(28.); }
            if !l.contains(&on) { self.dot(c, k, x, mid, &on, true, Do::List); x += px(28.); }
            x += self.small(c, k, x, mid, "＋", Do::Palette(false), self.m.palette == Some(false) && self.m.slot.is_none()) + px(10.);
        }
        let on = self.kept.marks.size.get(&t).copied().unwrap_or(1);
        for (i, (v, n)) in sizes(t).iter().enumerate() {
            if t == Text { x += self.small(c, k, x, mid, tr(n), Do::Size(i), i == on) + px(3.); continue; }
            if t == Pen { break; }                                  // a nib has its own width
            // as wide as it is, or nearly: seen, not read
            let r = Rect::new(x, mid - px(15.), px(32.), px(30.));
            c.flat(r, i == on, r.has(self.mouse.0, self.mouse.1), k, px(7.));
            let (cx, cy, z, col) = ((r.x + r.w / 2) as f32, mid as f32, s as f32, if i == on { k.ink } else { k.soft });
            if t == Eraser { c.ring(cx, cy, [3.5, 6., 9.][i.min(2)] * z); } else { let w = if t == Highlight { v * 0.45 } else { v * 1.5 }; let far = 9. * z - w * z / 2.; c.line(&[(cx - far, cy), (cx + far, cy)], w * z, col, false); }
            self.buttons.push((r, Do::Size(i)));
            x += px(34.);
        }
        x
    }
    /// A button of the row or the panel; how wide it is.
    pub fn small(&mut self, c: &mut Canvas, k: &Colours, x: i32, mid: i32, t: &str, d: Do, on: bool) -> i32 {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let z = 14. * s as f32;
        let r = Rect::new(x, mid - px(15.), self.words.wide(t, z) as i32 + px(20.), px(30.));
        let over = r.has(self.mouse.0, self.mouse.1);
        c.flat(r, on, over, k, px(7.));
        self.words.put(c, t, (x + px(10.)) as f32, mid, z, if on { k.ink } else { k.text });
        self.buttons.push((r, d));
        r.w
    }
    fn dot(&mut self, c: &mut Canvas, k: &Colours, x: i32, mid: i32, col: &str, on: bool, d: Do) {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let r = Rect::new(x, mid - px(11.), px(22.), px(22.));
        if on { c.button(Rect::new(r.x - px(3.), r.y - px(3.), r.w + px(6.), r.h + px(6.)), k.panel, k.main, r.w / 2 + px(3.)); }
        let v = rgb(col);
        // an edge only for what is as light as its ground
        let light = [16, 8, 0].iter().map(|s| v >> s & 255).sum::<u32>() > 620;
        c.button(r, v, if light { 0xa8adb5 } else { v }, r.w / 2);
        self.buttons.push((r, d));
    }
    /// The page a line is being drawn on.
    /// The page the eraser is down on.
    pub fn rubbing(&self) -> Option<usize> { if let Doing::Rub { page, .. } = &self.m.doing { Some(*page) } else { None } }
    pub fn inking(&self) -> Option<usize> { if let Doing::Ink { page, .. } = &self.m.doing { Some(*page) } else { None } }
    /// Takes the line being drawn out of the way (None), or puts it back.
    fn hold_ink(&mut self, back: Option<Held>) -> Option<Held> { let new = back.map_or(Doing::Nothing, |h| h.0); let old = std::mem::replace(&mut self.m.doing, new); matches!(old, Doing::Ink { .. }).then_some(Held(old)) }
    /// A window while a line is being drawn: only its end changes, over what was there when it began, and nothing else has to be
    /// sent. fresh: the window's memory holds the last frame; whole: draws all of it, without the line. The place that
    /// changed; None: all of it.
    /// calm: the film has the window as it is, a line can begin on it.
    pub fn paint_ink(&mut self, c: &mut Canvas, fresh: bool, calm: bool, film: &mut Film, r: Rect, view: Rect, whole: impl FnOnce(&mut App, &mut Canvas)) -> Option<Rect> {
        let at = (c.w, c.h, r);
        let ready = fresh && calm && if film.done { film.settle(c) } else { film.under.len() == c.px.len() };
        film.done = false;
        let was = if ready { Some(Wet { real: 0, line: false, place: Rect::default(), all: Rect::default() }) } else { film.wet.take().filter(|o| o.0 == at && fresh).map(|o| o.1) };
        let part = was.is_some();
        if !part { let ink = self.hold_ink(None); whole(self, c); film.under.resize(c.px.len(), 0); film.under.copy_from_slice(c.px); self.hold_ink(ink); }
        let (place, now) = self.draw_ink(c, was, &film.under, r, view)?;
        film.wet = Some((at, now));
        part.then_some(place)
    }
    /// The line being drawn. was: what the last frame left (None: nothing, all is drawn). Only what is different since then is
    /// drawn, however long the line is: the place is returned, with what the next frame has to know. under: the window
    /// without the line, to be put back there first. r: the page, view: where of the window it may be seen.
    fn draw_ink(&mut self, c: &mut Canvas, was: Option<Wet>, under: &[u32], r: Rect, view: Rect) -> Option<(Rect, Wet)> {
        let Doing::Ink { page, p, v, w, c: col, soft, ruled, nib, .. } = &self.m.doing else { return None };
        let (page, real, line) = (*page, p.len() / 2, *ruled || self.mods.shift_key());
        // to the hand itself, which the steadied line is a little behind
        let (mut p, mut v) = (p.clone(), v.clone());
        if !line { let (x, y) = self.at(page, self.mouse.0, self.mouse.1); p.extend([x, y]); if let Some(l) = v.last().copied() { v.push(l); }
            // evened out while it is drawn, as it will be once the pen is lifted: nothing moves then
            ink::even(&mut p, EVEN); }
        let view = view.within(Rect::new(0, 0, c.w, c.h));                  // the pages' part of the window is given a row more
        let k = r.w as f32 / self.points(page).0;
        let grow = if page == PAD { self.pad_fat() } else { 1. };
        // how far a point is felt along the line, how far from it there is ink
        let (reach, far) = nib.map_or((0., *w / 2.), |n| (n.reach(), n.most() * grow / 2.));
        let place = |l: &[f32]| { let long = l.windows(4).step_by(2).fold(0f32, |a, q| a.max((q[2] - q[0]).hypot(q[3] - q[1]))); let b = marks::around(l.chunks_exact(2).map(|q| (q[0], q[1])), far + long * 0.3); let (x, y) = ((r.x as f32 + b[0] * k) as i32 - 4, (r.y as f32 + b[1] * k) as i32 - 4); Rect::new(x, y, ((b[2] - b[0]) * k) as i32 + 9, ((b[3] - b[1]) * k) as i32 + 9) };
        // what may be different from the last frame: from the last point that nothing new reaches
        let from = was.as_ref().filter(|o| !line && !o.line && o.real <= real).map(|o| ink::settled(&p[..2 * o.real], reach));
        let tail = place(&p[2 * from.unwrap_or(0)..]);
        let dirty = match (&was, from) { (Some(o), _) if o.real == 0 => tail, (Some(o), Some(_)) => o.place.with(tail), (Some(o), None) => o.place.with(o.all).with(tail), (None, _) => view }.within(view);
        let all = std::mem::replace(&mut c.clip, dirty);
        if was.is_some() { for y in dirty.y..dirty.y + dirty.h { let (a, b) = ((y * c.w + dirty.x) as usize, (y * c.w + dirty.x + dirty.w) as usize); c.px[a..b].copy_from_slice(&under[a..b]); } }
        let ink = rgb(col);
        c.glow = if page == PAD { self.dark } else { page != SKETCH && c.night };
        let px = |l: &[f32]| -> Vec<(f32, f32)> { l.chunks_exact(2).map(|q| (r.x as f32 + q[0] * k, r.y as f32 + q[1] * k)).collect() };
        // the pieces of the line that come there
        let runs = ink::runs(&p, reach, |l| layers::meet(place(l), dirty));
        if v.is_empty() { c.lines(&runs.into_iter().map(|q| px(&p[2 * q.start..2 * q.end])).collect::<Vec<_>>(), w * k, ink, *soft); }
        else {
            let l: Vec<Vec<(f32, f32)>> = runs.into_iter().flat_map(|q| {
                let v = nib.map_or(v[q.clone()].to_vec(), |n| n.widths(&p[2 * q.start..2 * q.end], &v[q.clone()]));
                marks::shape(&px(&p[2 * q.start..2 * q.end]), &v.iter().map(|v| (v * grow * k).max(0.9)).collect::<Vec<_>>())
            }).collect();
            c.outlines(&l, ink, *soft);
        }
        c.glow = false;
        c.clip = all;
        Some((dirty, Wet { real, line, place: tail, all: was.filter(|o| o.real > 0).map_or(tail, |o| o.all.with(tail)) }))
    }
    /// The eraser's circle, where the pointer is.
    pub fn draw_ring(&self, c: &mut Canvas) { c.ring(self.mouse.0 as f32, self.mouse.1 as f32, (f64::from(self.thick(Eraser)) * self.s) as f32); }
    pub fn draw_eraser(&mut self, c: &mut Canvas) { if self.ringed() { self.draw_ring(c); } }
    /// Is the circle there? Then it is the pointer, and the system's own is not shown.
    pub fn ringed(&self) -> bool {
        let (x, y) = self.mouse;
        self.stage.is_none() && self.m.on && self.m.tool == Eraser && self.page_at(x, y).is_some() && y > self.view().1 && self.button_at(x, y).is_none()
    }
    fn nibbed(&self, n: &ink::Nib, p: &[f32], v: &[f32]) -> Vec<f32> { n.widths(p, v) }
    fn nib(&self) -> Option<&'static ink::Nib> { let c = shown(self.kept.marks.nib.as_deref().unwrap_or("f")); ink::NIBS.iter().find(|n| n.code == c) }
    /// A tool's picture, in a box of 20.
    fn icon(&mut self, c: &mut Canvas, t: Tool, (x, y): (f32, f32), col: u32) {
        let s = self.s as f32;
        let w = 1.5 * s;
        let mut l = |p: &[(f32, f32)], w: f32, col: u32| c.line(&p.iter().map(|q| (x + q.0 * s, y + q.1 * s)).collect::<Vec<_>>(), w, col, false);
        // straight pieces, so that corners stay
        macro_rules! path { ($w:expr, $c:expr, $($p:expr),+) => { for e in [$($p),+].windows(2) { l(e, $w, $c); } } }
        let light = if col == 0xffffff { 0xffe14d } else { 0xe0a800 };
        match t {
            Select => path!(w, col, (-5., -8.), (-5., 6.), (-1.5, 3.), (1., 8.), (3., 7.), (0.8, 2.2), (5., 2.), (-5., -8.)),
            Loop => { for i in 0..8 { let a = |j: f32| { let t = (i as f32 + j) / 8. * std::f32::consts::TAU; (8. * t.cos(), -1. + 6. * t.sin()) }; l(&[a(0.), a(0.3), a(0.6)], w, col); } path!(w, col, (-3., 5.), (-4., 9.)); }
            Highlight => { path!(4. * s, light, (-7., 8.), (7., 8.)); path!(w, col, (-3., 3.), (4., -8.), (8., -5.), (1., 5.), (-3., 5.), (-3., 3.)); }
            Underline => { path!(w, col, (-5., -8.), (-5., -1.)); l(&[(-5., -1.), (-4.4, 2.6), (0., 3.8), (4.4, 2.6), (5., -1.)], w, col); path!(w, col, (5., -1.), (5., -8.)); path!(w * 1.2, light, (-7., 7.5), (7., 7.5)); }
            Strike => { l(&[(5., -5.5), (2., -8.), (-4., -7.), (-4., -2.5), (0., -0.5), (4.5, 2.), (3.5, 6.5), (-2.5, 7.), (-5.5, 4.)], w, col); path!(w * 1.2, light, (-8., 0.), (8., 0.)); }
            Pen => { path!(w, col, (-7., 8.), (-5., 2.), (4., -8.), (8., -4.), (-1.5, 6.), (-7., 8.)); path!(w, col, (-5., 2.), (-1.5, 6.)); }
            Shape => { path!(w, col, (-8., -8.), (2., -8.), (2., 1.), (-8., 1.), (-8., -8.)); l(&(0..=20).map(|i| { let t = i as f32 / 20. * std::f32::consts::TAU; (3. + 5. * t.cos(), 3. + 5. * t.sin()) }).collect::<Vec<_>>(), w, col); }
            Eraser => { path!(w, col, (-8., 3.), (1., -7.), (8., -1.), (0., 7.), (-4., 7.), (-8., 3.)); path!(w, col, (-3.5, -2.), (3.5, 4.)); path!(w, col, (-6., 9.), (8., 9.)); }
            Text => { path!(w * 1.1, col, (-7., -5.), (-7., -8.), (7., -8.), (7., -5.)); path!(w * 1.1, col, (0., -8.), (0., 8.)); path!(w * 1.1, col, (-3., 8.), (3., 8.)); }
            Seal => { l(&(0..=24).map(|i| { let t = i as f32 / 24. * std::f32::consts::TAU; (8. * t.cos(), 8. * t.sin()) }).collect::<Vec<_>>(), w, if col == 0xffffff { col } else { 0xd0392b }); let col = if col == 0xffffff { col } else { 0xd0392b }; path!(w, col, (-3.5, -3.5), (3.5, -3.5), (3.5, 3.5), (-3.5, 3.5), (-3.5, -3.5)); path!(w, col, (0., -3.5), (0., 3.5)); path!(w, col, (-3.5, 0.), (3.5, 0.)); }
            Black => { path!(w, col, (-8., -7.), (8., -7.)); path!(6. * s, col, (-7., 0.), (7., 0.)); path!(w, col, (-8., 7.), (3., 7.)); }
            Note => { path!(w, col, (-7., -8.), (7., -8.), (7., 3.), (2., 8.), (-7., 8.), (-7., -8.)); path!(w, col, (7., 3.), (2., 3.), (2., 8.)); path!(w, col, (-4., -4.), (4., -4.)); path!(w, col, (-4., 0.), (2., 0.)); }
        }
    }
    /// What a button does, for the words shown beside the pointer.
    pub fn tip(d: Do) -> Option<String> {
        Some(match d {
            Do::Tool(Black) => tr("墨消し（B）。文字をなぞるか、四角で囲む（Shift で文字の上からも四角）").into(),
            Do::Tool(t) => TOOLS.iter().find(|x| x.0 == t).map(|x| say!("{}（{}）", "{} ({})", tr(x.1), x.2))?,
            Do::Palette(_) => tr("好きな色").into(), Do::Nib(i) => { let n = ink::NIBS.iter().find(|n| n.code == SHOWN[i].0)?; format!("{} {:.2} mm", tr(n.name), n.millimetres()) }
            Do::Undo => tr("元に戻す").to_string() + " (Ctrl+Z)", Do::Redo => tr("やり直す").to_string() + " (Ctrl+Y)",
            Do::Save | Do::EditSave => tr("上書き保存").to_string() + " (Ctrl+S)", Do::SaveAs => tr("別名で保存").to_string() + " (Ctrl+Shift+S)", Do::EditAs => tr("別名で保存").into(),
            Do::Open => tr("開く").to_string() + " (Ctrl+O)", Do::Print => tr("印刷").to_string() + " (Ctrl+P)", Do::Find => tr("検索").to_string() + " (Ctrl+F)",
            Do::Thumbs => tr("ページ一覧").into(), Do::Marks => tr("目次").into(), Do::Notes => tr("書き込み一覧").into(), Do::Look => tr("表示").into(), Do::Extra => tr("その他").into(), Do::Kit => tr("その他の道具").into(), Do::NewTab => tr("新しいタブ").into(), Do::Home => tr("書庫").into(), Do::ShelfRows(r) => if r { tr("名前を並べる") } else { tr("表紙を並べる") }.into(), Do::Auto => tr("このファイルを自動で保存する").into(),
            Do::Less => tr("縮小する").into(), Do::More => tr("拡大する").into(), Do::Back => tr("前に見ていた所へ").into(), Do::Forth => tr("次に見ていた所へ").into(), Do::Lane => tr("コメント（長押しで付ける）").into(), Do::Marking => tr("書き込み").into(),
            Do::Ground(i) => [tr("背景なし"), tr("白"), tr("黄"), tr("緑"), tr("青")][i as usize].into(), Do::Unwide => tr("枠の右のつまみで変えた幅を戻す").into(),
            Do::Along(a) => match a { Along::Words => tr("文字の行に合わせて引く。文字の無い所ではまっすぐ"), Along::Straight => tr("いつもまっすぐ引く"), Along::Free => tr("手の動きのとおりに引く") }.into(),
            Do::Form(f) => { let (n, t) = match f { Form::Line => (tr("直線"), tr("Shift で水平・垂直・斜め 45 度")), Form::Arrow => (tr("矢印"), tr("Shift で水平・垂直・斜め 45 度")), Form::Box => (tr("四角"), tr("Shift で正方形・円")), Form::Round => (tr("丸"), tr("Shift で正方形・円")) }; say!("{n}（{t}）", "{n} ({t})") },
            _ => return None,
        })
    }
    /// Is something chosen on the page that can be changed: marks with the loop, or one?
    fn holds(&self) -> bool {
        if self.m.pad.open || !self.m.on || !matches!(self.m.doing, Doing::Nothing | Doing::Words) { return false; }
        if self.m.tool == Loop && !self.m.group.is_empty() { return true; }
        self.m.chosen.and_then(|i| self.mark(i)).is_some_and(|m| m.1.is_some())
    }
    /// What can be done with that; where it ended.
    fn draw_held(&mut self, c: &mut Canvas, k: &Colours, mut x: i32, mid: i32) -> i32 {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        if self.m.tool == Loop && !self.m.group.is_empty() {
            for (i, o) in self.inks(Pen).clone().iter().take(5).enumerate() { self.dot(c, k, x, mid, o, false, Do::Dye(i)); x += px(28.); }
            x += self.small(c, k, x, mid, "＋", Do::Palette(true), self.m.palette == Some(true)) + px(6.);
            x += self.small(c, k, x, mid, tr("複製"), Do::Copy, false) + px(3.);
            if offered(Seal) && self.m.group.iter().any(|i| self.mark(*i).is_some_and(|m| m.1.is_some_and(|m| kind(&m) == Pen))) { x += self.small(c, k, x, mid, tr("署名として残す"), Do::SealOf, false) + px(3.); }
            return x + self.small(c, k, x, mid, &say!("{} 個を削除", "Delete {}", self.m.group.len()), Do::Delete, false);
        }
        let Some((_, Some(m), _)) = self.m.chosen.and_then(|i| self.mark(i)) else { return x };
        if !matches!(kind(&m), Black | Seal) {
            for (i, col) in self.inks(kind(&m)).clone().iter().take(6).enumerate() { self.dot(c, k, x, mid, col, *col == m.c, Do::Dye(i)); x += px(28.); }
            x += self.small(c, k, x, mid, "＋", Do::Palette(true), self.m.palette == Some(true)) + px(6.);
        }
        if let What::Text { size, bg, wide, .. } = &m.what {
            for (i, (v, n)) in sizes(Text).iter().enumerate() { x += self.small(c, k, x, mid, tr(n), Do::Grow(i), v == size) + px(1.); }
            x = self.words.put(c, tr("背景"), (x + px(8.)) as f32, mid, 13. * s as f32, k.soft) as i32 + px(6.);
            for (i, g) in GROUNDS.iter().enumerate() { if i == 0 { x += self.small(c, k, x, mid, tr("なし"), Do::Ground(0), bg.is_empty()) + px(6.); } else { self.dot(c, k, x, mid, g, bg == g, Do::Ground(i as u8)); x += px(26.); } }
            if *wide > 0. { x += self.small(c, k, x, mid, tr("幅を戻す"), Do::Unwide, false) + px(3.); }
            x += self.small(c, k, x, mid, tr("文字を直す"), Do::Rewrite, false) + px(3.);
        } else if !matches!(kind(&m), Black | Seal) { x += self.small(c, k, x, mid, tr("コメント"), Do::Note, false) + px(3.); }
        x + self.small(c, k, x, mid, tr("削除"), Do::Delete, false)
    }
    /// The same beside what is chosen, one line: where the bar has no room for it.
    fn draw_held_near(&mut self, c: &mut Canvas, k: &Colours, at: Rect) {
        let (s, h) = (self.s, (44. * self.s) as i32);
        let (all, n) = (std::mem::replace(&mut c.clip, Rect::default()), self.buttons.len());
        let w = self.draw_held(c, k, 0, 0);
        self.buttons.truncate(n);
        c.clip = all;
        let less = ((self.view().2 - 30. * s) / f64::from(w)).clamp(0.5, 1.);
        let b = self.next_to(at, (f64::from(w) * less) as i32 + (20. * s) as i32, h);
        c.button(b, k.panel, k.line, (7. * s) as i32);
        self.buttons.push((b, Do::List));
        self.s = s * less;
        self.draw_held(c, k, b.x + (10. * s) as i32, b.y + h / 2);
        self.s = s;
    }
    pub fn draw_group(&mut self, c: &mut Canvas, k: &Colours) {
        if self.one_bar() || self.m.group.is_empty() || self.m.tool != Loop || !self.holds() { return; }
        let Some(page) = self.m.group.iter().find_map(|i| self.mark(*i)).map(|m| m.0) else { return };
        let Some(b) = self.group_box(page) else { return };
        let r = self.sheet(page);
        let at = place(b, r, r.w as f32 / self.points(page).0, (12. * self.s) as i32);
        self.draw_held_near(c, k, at);
    }
    /// A table of colours: grey, then the hues, from light to dark.
    pub fn draw_palette(&mut self, c: &mut Canvas, k: &Colours) {
        let Some(chosen) = self.m.palette else { return };
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let (cell, cols, rows) = (px(30.).min((self.size.0 as i32 - px(32.)) / 13), 13, 6);
        let from = self.buttons.iter().rev().find(|b| b.1 == Do::Palette(chosen)).map_or(Rect::default(), |b| b.0);
        let foot = if self.m.slot.is_some() { px(42.) } else { 0 };
        let (w, h) = (cols * cell + px(16.), rows * cell + px(16.) + foot);
        let x = (from.x - w / 3).min(self.size.0 as i32 - w - px(8.)).max(px(8.));
        let y = if from.y + from.h + h + px(8.) < self.size.1 as i32 { from.y + from.h + px(8.) } else { from.y - h - px(8.) };
        let b = Rect::new(x, y, w, h);
        c.button(b, k.panel, k.line, px(8.));
        self.buttons.push((b, Do::List));
        if foot > 0 {
            let (mut x, mid) = (b.x + px(8.), b.y + h - px(26.));
            for (t, d) in [(tr("← 左へ"), -1), (tr("右へ →"), 1), (tr("外す"), 0), (tr("はじめの並びに戻す"), 2)] { x += self.small(c, k, x, mid, t, Do::Slot(d), false) + px(4.); }
        }
        for i in 0..cols { for j in 0..rows {
            let col = swatch(i as usize, j as usize);
            let r = Rect::new(b.x + px(8.) + i * cell + px(2.), b.y + px(8.) + j * cell + px(2.), cell - px(4.), cell - px(4.));
            if r.has(self.mouse.0, self.mouse.1) { c.button(Rect::new(r.x - px(2.), r.y - px(2.), r.w + px(4.), r.h + px(4.)), k.main, k.main, px(5.)); }
            c.button(r, col, if col == 0xffffff { 0x909090 } else { col }, px(4.));
            self.buttons.push((r, Do::Paint(col)));
        } }
    }
    /// The nibs, by the letters that stand on them.
    pub fn nib_row(&mut self, c: &mut Canvas, k: &Colours, mut x: i32, mid: i32) -> i32 {
        let now = self.nib().map(|n| n.code);
        for (i, (code, t)) in SHOWN.iter().enumerate() { x += self.small(c, k, x, mid, t, Do::Nib(i), now == Some(*code)) + (2. * self.s) as i32; }
        x
    }
    /// Everything drawn on a page since the last save goes.
    pub fn wipe(&mut self, page: usize) { let l: HashSet<Id> = self.m.now.items.iter().filter(|i| i.page == page).map(|i| Id::New(i.id)).collect(); self.remove(&l); }
    pub fn tool(&self) -> Tool { self.m.tool }
    pub fn pen_dots(&mut self, c: &mut Canvas, k: &Colours, mut x: i32, mid: i32) -> i32 {
        let (on, step) = (self.colour(Pen), (28. * self.s) as i32);
        for (i, o) in self.inks(Pen).clone().iter().take(6).enumerate() { self.dot(c, k, x, mid, o, *o == on, Do::Colour(i)); x += step; }
        x
    }
    pub fn rubs(&self) -> bool { self.m.on && self.m.tool == Eraser }
    /// A pen's other end, or its button: the eraser while it is down.
    pub fn swap_eraser(&mut self, on: bool) { if on { self.m.spare = Some(std::mem::replace(&mut self.m.tool, Eraser)); } else if let Some(t) = self.m.spare.take() { self.m.tool = t; } }
    /// Held still at the end of a line that is as good as straight: it becomes straight. When to look again.
    pub fn rule(&mut self) -> Option<Instant> {
        let Doing::Ink { p, v, rest, ruled, .. } = &mut self.m.doing else { return None };
        if *ruled || p.len() < 8 { return None; }
        let until = rest.0 + Duration::from_millis(450);
        if Instant::now() < until { return Some(until); }
        if !ink::straight(p) { rest.0 = Instant::now(); return None; }
        *p = vec![p[0], p[1], p[p.len() - 2], p[p.len() - 1]];
        if !v.is_empty() { *v = vec![0.5; 2]; }
        *ruled = true;
        self.wake();
        None
    }
    /// Of the mark chosen: what can be done with it, beside it where the bar has no room. Of a mark another program made: its words.
    pub fn draw_panel(&mut self, c: &mut Canvas, k: &Colours) {
        if !matches!(self.m.doing, Doing::Nothing | Doing::Words) || self.m.pad.open { return; }
        let Some(id) = self.m.chosen else { return };
        let Some((page, m, _)) = self.mark(id) else { return };
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let (r, on) = (self.sheet(page), self.m.on);
        let f = r.w as f32 / self.points(page).0;
        let b = match (&m, id) { (Some(m), _) => around(m), (None, Id::Old(p, i)) => self.m.old[&p].iter().find(|o| o.i == i).map_or([0.; 4], |o| o.area), _ => return };
        let at = place(b, r, f, px(8.));
        if on && m.is_some() { if !self.one_bar() && self.holds() { self.draw_held_near(c, k, at); } return; }
        let z = 14. * s as f32;
        let (t, caret) = self.m.note.shown();
        let rows = broken(&t, NOTES, |c| self.words.step(c));
        let note = px(16.) + (rows.len().max(2) as f32 * z * 1.5) as i32;
        let (w, h) = (px(290.), note + px(18.) + if on { px(34.) } else { 0 });
        let p = self.next_to(at, w, h);
        c.button(p, k.panel, k.line, px(7.));
        self.buttons.push((p, Do::List));
        let mut y = p.y + px(10.);
        if on {
            let bw = self.words.wide(tr("削除"), z) as i32 + px(18.);
            self.small(c, k, p.x + w - px(10.) - bw, y + px(12.), tr("削除"), Do::Delete, false);
            y += px(34.);
        }
        let q = Rect::new(p.x + px(8.), y, w - px(16.), note);
        c.button(q, k.back, if self.m.noting { k.main } else { k.line }, px(4.));
        let to = (q.x as f32 + 8. * s as f32, q.y as f32 + 8. * s as f32);
        if t.is_empty() && !self.m.noting { self.words.base(c, tr("メモ"), to.0, (to.1 + z * 1.05) as i32, z, k.soft); }
        else {
            let at = write_rows(c, &mut self.words, &t, &rows, if self.m.noting { caret } else { usize::MAX }, to, z, z * 1.5, 1.05, k.text, self.m.noting && self.m.note.all);
            if self.m.noting { self.m.caret = Some(at); }
        }
        if on { self.buttons.push((q, Do::Note)); }
    }
}
/// A colour of the table: column 0 grey, then twelve hues; rows from light to dark.
fn swatch(i: usize, j: usize) -> u32 {
    if i == 0 { let v = [255, 200, 150, 100, 50, 0][j]; return v << 16 | v << 8 | v; }
    let hue = (i - 1) as f32 / 12. * 6.;
    let (sat, light) = [(0.95, 0.85), (0.95, 0.72), (0.9, 0.58), (0.9, 0.46), (0.9, 0.35), (0.85, 0.22)][j];
    let q = (1. - (2f32 * light - 1.).abs()) * sat;
    let x = q * (1. - (hue % 2. - 1.).abs());
    let (r, g, b) = match hue as usize { 0 => (q, x, 0.), 1 => (x, q, 0.), 2 => (0., q, x), 3 => (0., x, q), 4 => (x, 0., q), _ => (q, 0., x) };
    let f = |v: f32| ((v + light - q / 2.) * 255.).round().clamp(0., 255.) as u32;
    f(r) << 16 | f(g) << 8 | f(b)
}
/// The width of a note's lines, in units of the letters' size.
const NOTES: f32 = 18.2;
fn place(b: [f32; 4], r: Rect, k: f32, by: i32) -> Rect { let (x, y) = (r.x + (b[0] * k).round() as i32, r.y + (b[1] * k).round() as i32); Rect::new(x - by, y - by, (b[2] * k).round() as i32 + 2 * by, (b[3] * k).round() as i32 + 2 * by) }
/// Draws rows and the caret; where the caret is.
#[allow(clippy::too_many_arguments)]
pub fn write_rows(c: &mut Canvas, font: &mut Words, t: &[char], rows: &[(usize, usize)], caret: usize, (x, y): (f32, f32), z: f32, tall: f32, base: f32, col: u32, all: bool) -> Rect {
    let mut at = Rect::new(x as i32, y as i32, 1, tall as i32);
    let on = rows.iter().rposition(|r| r.0 <= caret).filter(|_| caret != usize::MAX);
    for (i, (a, b)) in rows.iter().enumerate() {
        let (line, top): (String, f32) = (t[*a..*b].iter().collect(), y + tall * i as f32);
        if all { let w = font.wide(&line, z); c.fill(Rect::new(x as i32, top as i32, w as i32, tall as i32), 0xb8d4f8); }
        font.base(c, &line, x, (top + z * base).round() as i32, z, col);
        if on == Some(i) {
            let w = font.wide(&t[*a..caret.min(*b)].iter().collect::<String>(), z);
            at = Rect::new((x + w) as i32, (top + z * (base - 0.95)) as i32, (z / 14.).round().max(1.) as i32, (z * 1.15) as i32);
            c.fill(at, col);
        }
    }
    at
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loops_and_figures() {
        let l = [0., 0., 10., 0., 10., 10., 0., 10.];
        assert!(within(&l, 5., 5.) && !within(&l, 15., 5.) && !within(&l, 5., -1.));
        assert_eq!(square(Form::Box, (0., 0.), (10., -4.)), (10., -10.));
        let q = square(Form::Line, (0., 0.), (10., 1.));
        assert!(q.1.abs() < 0.001 && (q.0 - 10.05).abs() < 0.01);
        let b = around(&figure(Form::Round, (10., 20.), (50., 40.), 2., "#000000".into()));
        assert!((b[0] - 9.).abs() < 0.1 && (b[2] - 42.).abs() < 0.1 && (b[3] - 22.).abs() < 0.1, "{b:?}");
        // the sides of a box are straight
        let What::Ink { p, v, .. } = figure(Form::Box, (0., 0.), (50., 40.), 2., "#000000".into()).what else { panic!() };
        let l = marks::shape(&p.chunks_exact(2).map(|q| (q[0], q[1])).collect::<Vec<_>>(), &v);
        assert!(l.iter().flatten().all(|q| q.0 > -1.15 && q.0 < 51.15 && q.1 > -1.15 && q.1 < 41.15 && !(q.0 > 1.6 && q.0 < 48.4 && q.1 > 1.6 && q.1 < 38.4)));
        assert_eq!((swatch(0, 0), swatch(0, 5)), (0xffffff, 0));
    }
    #[test]
    fn the_time_is_written_as_in_a_pdf() { let w = when(); assert!(w.starts_with("D:20") && w.len() == 17 && w.ends_with('Z'), "{w}"); }
}
