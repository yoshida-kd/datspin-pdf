//! Datspin PDF. One window, its pixels painted here, PDFium on
//! a thread of its own.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#[macro_use]
mod lang;
#[cfg(test)]
mod corpus;
mod crew;
mod area;
mod auto;
mod blackout;
mod editing;
mod export;
#[cfg(windows)]
mod fonts;
#[cfg(target_os = "macos")]
mod mac;
mod forms;
mod frame;
mod icons;
mod keeping;
mod layers;
mod listing;
mod marking;
mod marks;
mod note;
mod notes;
mod ocr;
mod one;
mod pdf;
mod peek;
mod press;
mod printing;
mod scans;
mod seals;
mod snap;
mod shelf;
mod showing;
mod tabs;
mod test;
mod tidy;
mod zotero;

use datspin_paint::{ink, paint};
use icons::Flat;
use paint::{Canvas, Rect, Words};
use pdf::{Engine, Goes, Mark, News, Pic, Text};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use unicode_normalization::UnicodeNormalization;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use lang::tr;
use winit::window::{CursorIcon, Theme, Window, WindowId};

const BAR: f64 = 48.;                 // CSS pixels, as all sizes here: times `s` on the screen
const GAP: f64 = 10.;
const ROLL: f64 = 14.;                // the scroll bar
const SIDE: f64 = 176.;               // the list at the left: small pages, or the bookmarks
const THUMB: f64 = 120.;
const RECENT: usize = 12;
const REST: Duration = Duration::from_millis(450);
/// So long after a line the rest of the window waits: between the strokes of writing nothing is drawn but the strokes.
const LIFTED: Duration = Duration::from_millis(150);
/// So long after the last frame the window is taken to be at rest.
const CALM: Duration = Duration::from_millis(60);
/// How large our own parts are (not the pages), times what the system scales by. screen: in CSS pixels; choice: 0 by the screen, 1 to 3
/// small, usual, large. A tablet is used with fingers: all is larger there, on a telephone as much as its width allows.
fn parts(screen: (f64, f64), choice: u8) -> f64 {
    let short = screen.0.min(screen.1);
    if cfg!(target_os = "android") { return [if short >= 600. { 1.25 } else { 1.1 }, 1., 1.25, 1.5][usize::from(choice.min(3))]; }
    match choice {
        0 => if short < 800. { 0.9 } else if short < 1300. { 1. } else if short < 1800. { 1.15 } else { 1.3 },
        n => [0.85, 1., 1.25][usize::from(n.min(3)) - 1],
    }
}
const PT: f64 = 96. / 72.;

#[derive(Serialize, Deserialize, Default, Clone, Copy, PartialEq, Debug)]
enum Zoom { #[default] Auto, Width, Page, At(f64) }
#[derive(Serialize, Deserialize, Default, Clone)]
struct Place { page: usize, part: f64, zoom: Zoom, #[serde(default)] side: Option<Side>, #[serde(default)] lay: tabs::Lay }
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
enum Side { Thumbs, Marks, Notes }
/// Kept from one start to the next.
#[derive(Serialize, Deserialize, Default, Clone)]
struct Kept { #[serde(default)] night: bool, at: Option<(i32, i32)>, size: Option<(u32, u32)>, max: bool, scale: f64, files: BTreeMap<String, Place>, #[serde(default)] recent: Vec<String>, #[serde(default)] marks: marking::Taken, #[serde(default)] note: f64, #[serde(default)] minutes: u32, #[serde(default)] theme: u8, #[serde(default)] lang: u8,
    /// how large our parts are (0: by the screen); what the system scaled by
    #[serde(default)] parts: u8, /* the folder of the shelf, what has a star, how it is shown */ #[serde(default)] shelf: Option<String>, #[serde(default)] stars: Vec<String>, #[serde(default)] rows: bool, #[serde(default)] by_name: bool, /* what new sheets of notes have on them */ #[serde(default)] paper: u8,  #[serde(default)] dpi: f64 }
fn kept_file() -> Option<PathBuf> {
    let base = if cfg!(windows) { std::env::var_os("APPDATA").map(PathBuf::from) } else if cfg!(target_os = "macos") { Some(PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support")) } else { std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config"))) };
    Some(base?.join("io.github.yoshida-kd.datspin-pdf").join("native.json"))
}

/// The program had another name until 2026-12-31: what it kept under that one moves here, once.
fn moves_in() {
    let Some(new) = kept_file().and_then(|p| Some(p.parent()?.to_path_buf())) else { return };
    let old = new.with_file_name("io.github.yoshida-kd.saiten-pdf");
    if !new.exists() && old.join("native.json").is_file() { let _ = std::fs::rename(old, new); }
}
/// Shows what was drawn: all of the window, or only a place.
fn send<D: winit::raw_window_handle::HasDisplayHandle, W: winit::raw_window_handle::HasWindowHandle>(b: softbuffer::Buffer<'_, D, W>, only: Option<Rect>) {
    let _ = match only {
        None => b.present(),
        Some(r) => match (NonZeroU32::new(r.w as u32), NonZeroU32::new(r.h as u32)) { (Some(width), Some(height)) => b.present_with_damage(&[softbuffer::Rect { x: r.x as u32, y: r.y as u32, width, height }]), _ => Ok(()) },
    };
}
struct Colours { back: u32, panel: u32, text: u32, soft: u32, line: u32, button: u32, over: u32, main: u32, /* what is on: its ground, its words */ tint: u32, ink: u32 }
const LIGHT: Colours = Colours { back: 0xeef0f3, panel: 0xffffff, text: 0x262b31, soft: 0x59616b, line: 0xdfe2e7, button: 0xf0f2f5, over: 0xe6e9ee, main: 0x2a6fdb, tint: 0xe1ecfc, ink: 0x1b5cbe };
const DARK: Colours = Colours { back: 0x1d1f23, panel: 0x26292e, text: 0xe6e7e9, soft: 0xa4a9b2, line: 0x3b4048, button: 0x33373e, over: 0x3a3f48, main: 0x3b82e0, tint: 0x2b3f5c, ink: 0xa5ccff };

/// Screen pixels to a point for a page, in a view of w x h screen pixels.
/// s: of our parts, d: of the system, by which 100 % is meant.
fn fit((pw, ph): (f32, f32), zoom: Zoom, w: f64, h: f64, (s, d): (f64, f64)) -> f64 {
    let (a, b) = ((w - (ROLL + 28.) * s) / f64::from(pw), (h - 2. * GAP * s) / f64::from(ph));
    match zoom {
        Zoom::At(z) => z * PT * d,
        Zoom::Page => a.min(b),
        Zoom::Width => a,
        Zoom::Auto => (if pw > ph { a.min(b) } else { a }).min(1.25 * PT * d),
    }.max(0.05 * d)
}
const MOST: f64 = 40e6;               // pixels of a page's picture; a bigger page is stretched
fn pixels((w, h): (f64, f64)) -> (usize, usize) {
    let k = (MOST / (w * h)).sqrt().min(1.);
    (((w * k).round() as usize).max(1), ((h * k).round() as usize).max(1))
}

struct Doc { /* paper of ours to write on */ note: bool, zot: Option<zotero::Held>, known: bool, stamp: Option<(std::time::SystemTime, u64)>, names: Vec<String>, marks: Vec<Mark>, thumbs: HashMap<usize, Pic>, path: PathBuf, sizes: Vec<(f32, f32)>, pics: HashMap<usize, Pic>, texts: HashMap<usize, Text>, turns: HashMap<usize, u64>, sheets: Vec<(f64, f64, f64)>,
    /// from the middle of the view to each page's left edge
    lefts: Vec<f64>, tall: f64, wide: f64 }
type Spot = (usize, usize);           // a page, and before which of its characters

/// A line of text being typed. `all`: all of it is chosen, and goes when something is typed.
#[derive(Default, Clone)]
struct Field { text: Vec<char>, caret: usize, all: bool, compose: String }
impl Field {
    fn string(&self) -> String { let (a, b) = self.text.split_at(self.caret); a.iter().copied().chain(self.compose.chars()).chain(b.iter().copied()).collect() }
    fn clear(&mut self) { self.text.clear(); self.caret = 0; self.all = false; }
    fn write(&mut self, s: &str) {
        if self.all { self.clear(); }
        for c in s.chars().filter(|c| !c.is_control()) { self.text.insert(self.caret, c); self.caret += 1; }
    }
    /// true: the key was for the field, and whether its text changed
    fn key(&mut self, key: &Key, text: Option<&str>) -> (bool, bool) {
        let was = self.text.len();
        match key {
            Key::Named(NamedKey::Backspace) => { if self.all { self.clear(); } else if self.caret > 0 { self.caret -= 1; self.text.remove(self.caret); } }
            Key::Named(NamedKey::Delete) => { if self.all { self.clear(); } else if self.caret < self.text.len() { self.text.remove(self.caret); } }
            Key::Named(NamedKey::ArrowLeft) => { self.caret = if self.all { 0 } else { self.caret.saturating_sub(1) }; self.all = false; }
            Key::Named(NamedKey::ArrowRight) => { self.caret = if self.all { was } else { (self.caret + 1).min(was) }; self.all = false; }
            Key::Named(NamedKey::Home) => { self.all = false; self.caret = 0; }
            Key::Named(NamedKey::End) => { self.all = false; self.caret = was; }
            _ => { let Some(t) = text.filter(|t| !t.chars().all(char::is_control)) else { return (false, false) }; self.write(t); return (true, true); }
        }
        (true, self.text.len() != was)
    }
}
/// A question in the middle of the window.
#[derive(Clone, Copy, PartialEq)]
enum Ask { Ocr, Scan, Name, Left, First { edit: bool }, Black, Page, Password { again: bool }, Leave, Unlock, Right { over: bool },
    #[cfg_attr(windows, allow(dead_code))]
    Print }
/// What waits for the answer about unsaved marks.
enum Next { Close, Open(PathBuf), Edit, View, Present(bool), Tab(usize), Shut }

#[derive(Default)]
struct Find { on: bool, field: Field, hits: Vec<(usize, usize, usize)>, at: Option<usize>, looked: std::collections::HashSet<usize>, from: usize }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Do { Open, Less, More, Fit, Find, Info, Before, Next, Shut, Field, Roll, Thumbs, Marks, Page, Back, Forth, Yes, No, Ask, Thumb(usize), Mark(usize), List, Drop,
    #[allow(dead_code)] Marking, Tool(marking::Tool), Colour(usize), Size(usize), Undo, Redo, Save, SaveAs, Delete, Rewrite, Note, Dye(usize), Grow(usize),
    Edit, AddPdf, Left, Right, Take, EditSave, EditAs, Part, Tiles, Unlock,
    Present, Start, EndShow, Laser, Black, White, Overview, Prev, Fwd, Pause, Zero, NoteBig, NoteSmall, Slide(usize), SlideNow, Draw, Wipe, Lens, Longer, Shorter, NoteEdit, Print, Licences, Whole, Nib(usize), Form(marking::Form), Along(marking::Along), Palette(bool), Paint(u32), Copy,
    Look, Size2(u8), Pair(u8), Cover, Spin(u8), Theme(u8), Parts(u8), Auto, Tab(usize), ShutTab(usize),
    EditPanel(editing::Panel), /* the paper on the shelf */ Sketch, SketchBack, SketchWipe, SketchNote, CutWhite, CutNone, Cut(u8, bool), NumPlace(u8), NumForm(u8), NumSkip(bool), NumFrom(bool), NumNone, Lighter(u8), Blank(usize), Option(usize), Ground(u8), Unwide, BlackAll, Seal(usize), SealAdd, SealGone, SealOf, Snap, Night, Notes, Go(usize), Lang(u8), Extra, Zotero, Quote, Memo, Chosen(u8), Lane, Card(usize), Comment, Pad, PadPen(bool), PadShut, PadType, PadGone, Beside, Ocr, Scan, ScanRight, Fresh, Kit, Slot(i8), Home, Rename, ShelfAt(u8), ShelfDir(usize), ShelfItem(usize), ShelfMenu(usize), ShelfStar(usize), ShelfName(usize), ShelfOf(usize), ShelfPick(usize), ShelfRows(bool), ShelfSort, ShelfField, NewNote, NewTab, Sheet, Paper(u8) }
#[derive(PartialEq)]
enum Drag { None, Words(Spot), Roll(f64), /* a comment's card, from where */ Link(usize, f64, f64) }

struct App {
    began: Instant, window: Option<Rc<Window>>, surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    engine: Engine, news: Receiver<News>, gen: u64, asked: Instant, words: Words, kept: Kept,
    doc: Option<Doc>, place: Option<Place>, message: String, /* what is told, since when */ said: (String, Instant), /* the system's pointer is hidden */ bare: bool, /* the button of the comments is held since */ bubble: Option<Instant>, size: (f64, f64), s: f64, dpi: f64, dark: bool,
    zoom: Zoom, y: f64, x: f64, to: Option<f64>, then: Instant, wheel: (Option<Instant>, f64, f64),
    mouse: (f64, f64), mods: ModifiersState, drag: Drag, clicks: (Option<Instant>, (f64, f64), u32), marked: Option<(Spot, Spot)>,
    shelf: shelf::Shelf, find: Find, ask: Option<(Ask, Field)>, side: Option<Side>, side_y: f64, back: Vec<Place>, forth: Vec<Place>, watched: Instant, on: Option<(Goes, f64, f64)>, followed: usize, tried: Option<u64>, word: Option<String>, stirred: Option<(std::time::SystemTime, u64)>, info: bool, buttons: Vec<(Rect, Do)>, times: [Option<f64>; 4],          // window, first picture, page, last opening
    script: Option<test::Script>, shown: bool,
    m: marking::Marking, e: Option<editing::Editing>, p: Option<showing::Show>, printing: Option<(usize, usize)>, press: Option<f32>, pen: bool, pens: bool, frame: Vec<f64>, /* macOS gives an empty buffer each time: the last frame */ #[cfg(target_os = "macos")] last: Vec<u32>, film: marking::Film, rubbed: Option<(Rect, Rect)>, peek: Option<peek::Peek>,
    /// how much of the window a keyboard on the screen covers (Android), and whether what is written has to come out from under it
    covered: f64, uncover: bool, gap: Option<f64>, strokes: Strokes, hover: (Option<Do>, Instant), ticked: Instant, after: Option<(marking::Id, f64, f64)>, next: Option<Next>, quit: bool, fingers: Vec<(u64, f64, f64)>, tap: Option<(f64, f64)>, held: Instant, quick: Option<(f64, f64)>,
    /// where a finger that moves the pages was in the last moments, and how fast they go on after it (pixels a second)
    trail: std::collections::VecDeque<(Instant, f64)>, fling: Option<(f64, Instant)>,
    /// the PDFs in the window; the one looked at has only its place here (tabs.rs)
    /* the tool that is taken has a row for its settings */ row: bool, tabs: Vec<tabs::Tab>, tab: usize, lay: tabs::Lay, looking: bool, busy: Option<std::thread::JoinHandle<Result<String, String>>>,
    seals: seals::Seals, snap: Option<snap::Snap>,
    /// marks are drawn as they will be, for a picture of the page
    solid: bool,
    /// a copy being blacked out: of which file, where to, at which state of the marks
    blacking: Option<(PathBuf, PathBuf, u64, std::thread::JoinHandle<Result<blackout::Told, String>>)>,
    /// for the test of scrolling: how much of the pages shown so far was not drawn yet, and all of it
    blank: (f64, f64),
    /// for how many frames pages in sight have not been drawn
    late: u32,
    /// the buttons a narrow bar has no room for, and whether their list is open
    folded: Vec<(String, Do, bool)>, over: Vec<(String, Do, bool)>, extra: bool, agreed: std::collections::HashSet<PathBuf>,
    /// PDFs handed over by another start of the program (one.rs)
    able: std::sync::Arc<std::sync::atomic::AtomicBool>, gift: (std::sync::mpsc::Sender<one::Given>, Receiver<one::Given>), serving: bool, serves: Option<Instant>, proxy: std::sync::Arc<std::sync::OnceLock<EventLoopProxy<()>>>, papers: HashMap<String, zotero::Answer>, asking: Option<(String, std::thread::JoinHandle<zotero::Answer>)>, memo: bool, beside: bool, /* the button a finger is on */ /* the window is as the film has it (marking.rs); not to be told otherwise now; since when the pen is up and the rest of the window waits to be drawn */ calm: std::cell::Cell<bool>, hush: std::cell::Cell<bool>, lifted: Option<Instant>, /* when all of the window was last drawn; it is to be taken into the film */ drawn: Option<Instant>, prepare: bool, at_rest: bool, auto: Option<auto::Going>, key: Option<Do>, /* a finger rested on a page of the editor; it was chosen before */ long: Option<bool>, reading: Option<ocr::Reading>, making: Option<scans::Making>,
    keeper: keeping::Keeper,
    /// the pointer is on the audience's window: its size
    stage: Option<(i32, i32)>,
    given: bool,                                              // a file came with the start
}

fn stamp(p: &Path) -> Option<(std::time::SystemTime, u64)> { let m = std::fs::metadata(p).ok()?; Some((m.modified().ok()?, m.len())) }
fn class(c: char) -> u8 {
    match c { '\0'..=' ' | '\u{3000}' => 0, 'ぁ'..='ゟ' => 1, 'ァ'..='ヿ' => 2, '一'..='鿿' | '々' | '㐀'..='䶿' => 3, _ if c.is_alphanumeric() || c == '_' => 4, _ => 5 }
}
/// For finding: no spaces, NFKC, small letters; with each character its place in the page.
fn plain(chars: impl Iterator<Item = char>) -> (Vec<char>, Vec<usize>) {
    let (mut t, mut at) = (vec![], vec![]);
    for (i, c) in chars.enumerate() {
        if c.is_whitespace() || c.is_control() { continue; }
        for d in std::iter::once(c).nfkc().flat_map(char::to_lowercase) { if !d.is_whitespace() { t.push(d); at.push(i); } }
    }
    (t, at)
}
/// The boxes of characters a..b, those of a line in one.
fn lines(t: &Text, a: usize, b: usize) -> Vec<[f32; 4]> {
    let mut out: Vec<[f32; 4]> = vec![];
    for r in t.boxes[a.min(t.boxes.len())..b.min(t.boxes.len())].iter().filter(|r| r[2] > r[0] && r[3] > r[1]) {
        if let Some(q) = out.last_mut() {
            let (over_y, over_x) = (q[3].min(r[3]) - q[1].max(r[1]), q[2].min(r[2]) - q[0].max(r[0]));
            let (h, w) = ((q[3] - q[1]).min(r[3] - r[1]), (q[2] - q[0]).min(r[2] - r[0]));
            if (over_y > 0.5 * h && r[0] - q[2] < 0.05 && q[0] - r[0] < 0.01) || (over_x > 0.5 * w && r[1] - q[3] < 0.01 && r[1] >= q[1] && q[3] - q[1] > 1.2 * (r[3] - r[1])) {
                *q = [q[0].min(r[0]), q[1].min(r[1]), q[2].max(r[2]), q[3].max(r[3])];
                continue;
            }
        }
        out.push(*r);
    }
    out
}

impl App {
    fn beside(side: Option<Side>, s: f64) -> f64 { if side.is_some() { (SIDE * s).round() } else { 0. } }
    /// Where the pages are seen: from the left, from the top, width, height.
    fn view(&self) -> (f64, f64, f64, f64) { let l = Self::beside(self.side.filter(|_| self.e.is_none() && self.p.is_none()), self.s); let t = ((BAR + marking::ROW * f64::from(self.bands())) * self.s).round() + self.strip(); (l, t, self.pages_wide(l), { let h = self.size.1 - t - self.covered; (h - self.pad_band(h)).max(1.) }) }
    /// How wide the pages' part of the window is. With comments beside them, pages that are narrower stand next to the lane, and both
    /// in the middle: the eye has no way to go (the user, 2026-12-31).
    fn pages_wide(&self, left: f64) -> f64 {
        let (all, lane) = (self.size.0 - left, self.lane());
        let most = (all - lane).max(1.);
        let Some(d) = self.doc.as_ref().filter(|d| lane > 0. && d.wide > 0. && d.wide + 28. * self.s < most) else { return most };
        let both = d.wide + 14. * self.s + lane;
        (((all - both) / 2.).max(14. * self.s) + d.wide + 14. * self.s).round().min(most)
    }
    /// The scroll bar is at the window's edge: what of the pages' part it takes.
    fn roll_wide(&self) -> f64 { if self.lane() > 0. { 0. } else { ROLL * self.s } }
    /// The tools have a row of their own: a telephone.
    fn below(&self) -> bool { self.doc.is_some() && self.size.0 < 560. * self.s }
    fn slim(&self) -> bool { self.size.0 < 800. * self.s }
    /// The rows of tools under the bar: a narrow window has two.
    pub fn bands(&self) -> u8 {
        let w = self.size.0 / self.s;
        if self.p.is_some() { if self.drawing() && w < 1130. { 2 } else { 1 } } else if self.e.is_some() { if w < 960. { 2 } else { 1 } } else { u8::from(self.below()) + u8::from(self.row) }
    }
    /// All of the window is to be drawn anew. (Not told while a line begins or ends: what is seen is right then.)
    fn wake(&self) { if !self.hush.get() && self.inking().is_none() { self.calm.set(false); } if let Some(w) = &self.window { w.request_redraw(); } }
    /// Pressed to write on: when nothing has changed since the last line ended, nothing is drawn anew, the line goes on what is there.
    fn press_quiet(&mut self) {
        let quiet = self.calm.get() && self.p.is_none() && !(self.extra || self.looking || self.info) && !self.m.popped() && self.ask.is_none();
        self.hush.set(quiet);
        self.press();
        self.hush.set(false);
        if quiet && self.inking().is_none() { self.wake(); }
    }

    // ---- where the pages are
    fn arrange(&mut self) {
        let (s, zoom, lay) = (self.s, self.zoom, self.lay);
        let (left, _, _, h) = self.view();
        // as wide as the pages may get, whatever they are now; `fit` takes the scroll bar off
        let w = (self.size.0 - left - self.lane()).max(1.) + ROLL * s - self.roll_wide();
        // the pages keep their size when the row of a tool comes
        let h = if (self.m.pad.open || self.lay.lane) && self.pad_low() { self.size.1 - self.view().1 - self.covered } else { h };
        let h = h + if self.row { (marking::ROW * s).round() } else { 0. };
        let dpi = self.dpi;
        let Some(d) = &mut self.doc else { return };
        let mut y = GAP * s;
        d.wide = 0.;
        d.sheets.clear();
        d.lefts.clear();
        let n = d.sizes.len();
        let mut i = 0;
        while i < n {
            // a row: one page, or two beside each other
            let two = lay.pair > 0 && !(i == 0 && lay.cover) && i + 1 < n;
            let (a, b) = (d.sizes[i], if two { d.sizes[i + 1] } else { (0., 0.) });
            let k = fit((a.0 + b.0, a.1.max(b.1)), zoom, w, h, (s, dpi));
            let z = |p: (f32, f32)| ((f64::from(p.0) * k).floor().max(1.), (f64::from(p.1) * k).floor().max(1.));
            let (za, zb) = (z(a), z(b));
            let gap = (2. * s).round();
            d.sheets.push((y, za.0, za.1));
            let row = if two {
                d.sheets.push((y, zb.0, zb.1));
                let all = za.0 + gap + zb.0;
                if lay.pair == 1 { d.lefts.extend([-all / 2., -all / 2. + za.0 + gap]); } else { d.lefts.extend([-all / 2. + zb.0 + gap, -all / 2.]); }
                d.wide = d.wide.max(all);
                za.1.max(zb.1)
            } else {
                // alone among pairs: on the side where it lies in the book
                let first = i == 0 && lay.cover;
                d.lefts.push(if lay.pair == 0 { -za.0 / 2. } else if (lay.pair == 1) == first { gap / 2. } else { -za.0 - gap / 2. });
                d.wide = d.wide.max(if lay.pair == 0 { za.0 } else { 2. * za.0 + gap });
                za.1
            };
            y += row + GAP * s;
            i += 1 + usize::from(two);
        }
        d.tall = y + GAP * s + if d.note { 50. * s } else { 0. };
    }
    fn hold(&mut self) {
        self.peek = None;
        let (_, _, w, h) = self.view();
        let roll = self.roll_wide();
        let Some(d) = &self.doc else { return };
        self.y = self.y.clamp(0., (d.tall - h).max(0.));
        self.x = self.x.clamp(0., (d.wide + 28. * self.s - (w - roll)).max(0.));
    }
    /// A page's box on the screen.
    fn sheet(&self, i: usize) -> Rect {
        if i == marking::PAD { return self.pad_sheet(); }
        if i == marking::SKETCH { return self.shelf.sketch.at; }
        if self.p.is_some() { return self.slide_box(i); }
        let (left, top, w, _) = self.view();
        // none while the file is being read
        let Some((d, &(y, pw, ph))) = self.doc.as_ref().and_then(|d| Some((d, d.sheets.get(i)?))) else { return Rect::default() };
        let room = w - self.roll_wide();
        let x = d.lefts[i] + if d.wide + 28. * self.s > room { (d.wide + 28. * self.s) / 2. - self.x } else if self.lane() > 0. { room - 14. * self.s - d.wide / 2. } else { room / 2. };
        Rect::new((left + x).round() as i32, (top + y - self.y).round() as i32, pw as i32, ph as i32)
    }
    fn on_screen(&self) -> std::ops::Range<usize> {
        if let Some(p) = &self.p { return if self.doc.is_some() { p.page..p.page + 1 } else { 0..0 }; }
        let Some(d) = &self.doc else { return 0..0 };
        let h = self.view().3;
        let a = d.sheets.partition_point(|r| r.0 + r.2 <= self.y);
        // of two pages beside each other the shorter one may end earlier
        a.saturating_sub(usize::from(self.lay.pair > 0))..d.sheets.partition_point(|r| r.0 < self.y + h).max(a)
    }
    /// The page in the middle of the view, and how far down it that is.
    fn here(&self) -> Place {
        let Some(d) = &self.doc else { return Place::default() };
        let m = self.y + self.view().3 / 2.;
        let i = d.sheets.partition_point(|r| r.0 + r.2 + GAP * self.s <= m).min(d.sheets.len().saturating_sub(1));
        Place { page: i, part: d.sheets.get(i).map_or(0., |r| (m - r.0) / r.2), zoom: self.zoom, side: self.side, lay: self.lay }
    }
    fn go(&mut self, p: &Place) {
        let Some(d) = &self.doc else { return };
        let i = p.page.min(d.sheets.len().saturating_sub(1));
        if let Some(r) = d.sheets.get(i) { self.y = r.0 + p.part * r.2 - self.view().3 / 2.; }
        self.to = None;
        self.hold();
    }
    fn set_zoom(&mut self, z: Zoom, around: Option<(f64, f64)>) {
        let z = if let Zoom::At(v) = z { Zoom::At(v.clamp(0.1, 10.)) } else { z };
        let (left, top, w, h) = self.view();
        let (mx, my) = around.unwrap_or((left + w / 2., top + h / 2.));
        // what is under the point stays under it
        let was = self.doc.as_ref().filter(|d| !d.sheets.is_empty()).map(|d| {
            let i = d.sheets.partition_point(|r| r.0 + r.2 + GAP * self.s <= self.y + my - top).min(d.sheets.len() - 1);
            let r = self.sheet(i);
            (i, (mx - f64::from(r.x)) / f64::from(r.w), (my - f64::from(r.y)) / f64::from(r.h))
        });
        self.zoom = z;
        self.arrange();
        if let Some((i, u, v)) = was {
            let r = self.doc.as_ref().unwrap().sheets[i];
            self.y = r.0 + v * r.2 - (my - top);
            self.x = 0.;
            let now = f64::from(self.sheet(i).x) + u * r.1;
            self.x = now - mx;
        }
        self.to = None;
        self.hold();
        self.wake();
    }
    /// The system's scale and ours, for the screen the window is on.
    fn measure(&mut self, w: &Window) {
        self.dpi = w.scale_factor();
        let z = w.current_monitor().map(|m| m.size()).filter(|z| z.width > 0 && z.height > 0).map_or(self.size, |z| (z.width.into(), z.height.into()));
        self.s = self.dpi * parts((z.0 / self.dpi, z.1 / self.dpi), self.kept.parts);
    }
    /// The same page stays where it is while our parts change.
    fn fit_screen(&mut self) {
        let (Some(w), was) = (self.window.clone(), (self.s, self.dpi)) else { return };
        let p = self.here();
        self.measure(&w);
        if (self.s, self.dpi) == was { return; }
        self.arrange();
        if self.y > 0. { self.go(&p); }
        self.wake();
    }
    fn zoomed(&self) -> f64 { self.doc.as_ref().filter(|d| !d.sheets.is_empty()).map_or(1., |d| { let i = self.here().page; d.sheets[i].1 / f64::from(d.sizes[i].0) / PT / self.dpi }) }
    fn slide(&mut self, by: f64) {
        let h = self.view().3;
        let Some(d) = &self.doc else { return };
        if self.to.is_none() { self.then = Instant::now(); }
        self.to = Some((self.to.unwrap_or(self.y) + by).clamp(0., (d.tall - h).max(0.)));
        self.wake();
    }

    // ---- files
    fn open(&mut self, path: PathBuf) {
        self.looking = false;
        if let Some(i) = self.tab_of(&path) { self.to_tab(i); return; }
        self.commit();
        if self.e.as_ref().is_some_and(editing::Editing::dirty) { self.next = Some(Next::Open(path)); self.ask = Some((Ask::Leave, Field::default())); self.wake(); return; }
        if self.e.is_some() { self.edit_mode(false); }
        if self.p.is_some() { self.show_mode(false); }
        self.marking_off();
        self.keep();
        self.new_tab();
        self.recent(&path);
        self.back.clear();
        self.forth.clear();
        self.load(path, None, None);
    }
    /// page: from 1; None: where it was left.
    fn open_at(&mut self, path: PathBuf, page: Option<usize>) {
        let there = self.tab_of(&path).is_some();
        if let (Some(n), false) = (page, there) { let at = self.kept.files.entry(path.to_string_lossy().into_owned()).or_default(); (at.page, at.part) = (n - 1, 0.); }
        self.open(path);
        if let (Some(n), true) = (page, there) { self.jump(&Goes::Page(n - 1, None)); }
    }
    /// PDFs that another start of the program hands over come here, when no other window does it.
    fn take_given(&mut self) {
        // not into a slideshow, a question, or work on pages that has to be saved first
        self.able.store(self.p.is_none() && self.e.is_none() && self.ask.is_none() && self.blacking.is_none() && self.busy.is_none() && self.printing.is_none() && !self.quit, std::sync::atomic::Ordering::Relaxed);
        if self.serves.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) && self.shown && !self.serving {
            self.serves = Some(Instant::now());
            let p = self.proxy.clone();
            self.serving = one::serve(self.able.clone(), self.gift.0.clone(), move || if let Some(p) = p.get() { let _ = p.send_event(()); });
        }
        while let Ok((p, page)) = self.gift.1.try_recv() {
            self.open_at(p, page);
            if let Some(w) = &self.window { if w.is_minimized() == Some(true) { w.set_minimized(false); } w.focus_window(); }
        }
    }
    fn recent(&mut self, path: &Path) {
        let name = path.to_string_lossy().into_owned();
        self.kept.recent.retain(|n| *n != name);
        self.kept.recent.insert(0, name);
        self.kept.recent.truncate(RECENT);
    }
    /// The file read again, the pages staying on the screen until each is drawn anew.
    fn again(&mut self, path: PathBuf, place: Place) {
        let was = self.doc.take();
        let leaving = std::mem::replace(&mut self.m, marking::Marking::new());
        self.load(path, if self.m.locked || leaving.locked { self.word.clone() } else { None }, Some(place));
        self.m = leaving;
        if let (Some(d), Some(w)) = (&mut self.doc, was) { (d.sizes, d.pics, d.sheets, d.lefts, d.thumbs, d.names, d.marks, d.tall, d.wide) = (w.sizes, w.pics, w.sheets, w.lefts, w.thumbs, w.names, w.marks, w.tall, w.wide); }
        self.name_window();
    }
    /// place: where to look, when it is not where the file was left.
    fn load(&mut self, path: PathBuf, password: Option<String>, place: Option<Place>) {
        self.ask = None;
        self.m.anew(false);
        self.word = password.clone();
        self.gen += 1;
        self.asked = Instant::now();
        self.message.clear();
        self.doc = None;
        self.marked = None;
        self.find = Find { on: self.find.on, field: std::mem::take(&mut self.find.field), ..Default::default() };
        let place = place.or_else(|| self.kept.files.get(&*path.to_string_lossy()).cloned()).unwrap_or_default();
        self.zoom = place.zoom;
        // the page that will be on the screen is drawn as soon as the file is open
        self.side = place.side;
        self.lay = place.lay;
        self.side_y = 0.;
        let ((left, _, _, h), s, p) = (self.view(), (self.s, self.dpi), place.clone());
        let w = (self.size.0 - left - self.lane()).max(1.) + ROLL * self.s - self.roll_wide();
        let pair = self.lay.pair > 0;
        let guess = move |sizes: &[(f32, f32)]| {
            if pair { return None; }
            let i = p.page.min(sizes.len().checked_sub(1)?);
            let k = fit(sizes[i], p.zoom, w, h, s);
            let (w, h) = pixels(((f64::from(sizes[i].0) * k).floor(), (f64::from(sizes[i].1) * k).floor()));
            Some((i, w, h))
        };
        self.place = Some(place);
        self.engine.open(self.gen, path.clone(), password, Some(Box::new(guess)), self.lay.spin);
        if let Some(w) = &self.window { w.set_title(&title(&path)); }
        self.doc = Some(Doc { note: false, zot: zotero::held(&path), known: false, stamp: stamp(&path), names: vec![], marks: vec![], thumbs: HashMap::new(), path, sizes: vec![], pics: HashMap::new(), texts: HashMap::new(), turns: HashMap::new(), sheets: vec![], lefts: vec![], tall: 0., wide: 0. });
        self.wake();
    }
    fn keep(&mut self) {
        let p = self.here();
        if let Some(d) = self.doc.as_ref().filter(|d| !d.sheets.is_empty()) { self.kept.files.insert(d.path.to_string_lossy().into_owned(), p); }
        while self.kept.files.len() > 200 { self.kept.files.pop_first(); }
    }
    fn write_down(&mut self) {
        self.sketch_keep(true);
        self.keep();
        if let Some(w) = &self.window {
            self.kept.max = w.is_maximized();
            (self.kept.scale, self.kept.dpi) = (self.s, self.dpi);
            if !self.kept.max && self.size.0 > 100. {
                self.kept.size = Some((self.size.0 as u32, self.size.1 as u32));
                self.kept.at = w.outer_position().ok().map(|p| (p.x, p.y));
            }
        }
        if let (Some(f), Ok(b)) = (kept_file(), serde_json::to_vec(&self.kept)) {
            let _ = std::fs::create_dir_all(f.parent().unwrap());
            let _ = std::fs::write(f, b);
        }
    }
    fn hear(&mut self, n: News) {
        match n {
            News::Opened { gen, sizes, locked, form, note } if gen == self.gen => {
                if let Some(d) = &mut self.doc { d.note = note; d.sizes = sizes; if self.place.is_some() { d.thumbs.clear(); } }
                if self.m.apart == Some(false) { self.m.apart = Some(true); }
                self.m.locked = locked;
                if form && !locked && self.lay.spin == 0 && self.m.forms.list.is_empty() { self.form_begin(); }
                // the same document, after a save that failed; but one that was being read again when its tab was left may have other pages
                let same = self.doc.as_ref().is_some_and(|d| d.sheets.len() == d.sizes.len());
                if self.place.is_none() && same { return; }
                if self.place.is_none() { let mut p = self.here(); p.page = p.page.min(self.doc.as_ref().map_or(1, |d| d.sizes.len()).saturating_sub(1)); self.place = Some(p); }
                self.arrange();
                self.edit_anew();
                self.show_anew();
                match self.place.take() { Some(p) if p.page > 0 || p.part > 0. => self.go(&p), _ => { self.y = 0.; self.x = 0.; } }
                self.look_for_left();
                // paper is there to be written on
                if note && !locked && self.p.is_none() && self.e.is_none() { let out = self.m.out; self.settle_on(); if self.m.on && self.m.tool == marking::Tool::Select && !self.m.chose { self.take(marking::Tool::Pen); } self.m.out = out; }
            }
            News::Cover { path, when, wide, pic } => self.cover_came(path, when, wide, pic),
            News::Words { path } => self.words_came(&path),
            News::Failed { gen, password } if gen == self.gen => {
                if password {
                    // the first question, or the word given was wrong
                    let again = self.tried == Some(gen - 1);
                    self.ask = Some((Ask::Password { again }, Field::default()));
                    self.field();
                } else if self.m.apart == Some(false) && !self.m.no_auto {
                    // the copy cannot be read: back to the file, and no more of this
                    (self.m.no_auto, self.m.base) = (true, None);
                    self.auto_part();
                } else {
                    self.doc = None;
                    if let Some(w) = &self.window { w.set_title("Datspin PDF"); }
                    self.message = tr("この PDF は開けませんでした。").into();
                }
            }
            News::Page { gen, page, pic, turn } if gen == self.gen => { if let Some(d) = &mut self.doc { d.pics.insert(page, pic); d.turns.insert(page, turn); } self.rubbed = None; self.m.arrived(page); }
            News::Thumb { gen, page, pic } if gen == self.gen => { if let Some(d) = &mut self.doc { d.thumbs.insert(page, pic); } }
            News::Printed { done, all, end } => self.printed(done, all, end),
            News::Tile { src: 0, page, pic } if self.p.is_some() => { self.take_slide(page, pic); return; }
            News::Tile { src, page, pic } => { if let Some(e) = &mut self.e { e.tiles.insert((src, page), pic); } }
            News::More { gen, names, marks } if gen == self.gen => {
                if marks.is_empty() && self.side == Some(Side::Marks) { self.set_side(None); }
                if let Some(d) = &mut self.doc { d.names = names; d.marks = marks; d.known = true; }
                self.show_anew();
            }
            News::Text { gen, page, text } if gen == self.gen => {
                if let Some(d) = &mut self.doc { d.texts.insert(page, text); }
                self.read_marks(page);
                self.see(page);
                self.look(page);
            }
            _ => return,
        }
        self.wake();
    }

    // ---- finding
    fn seek(&mut self) {
        self.find.hits.clear();
        self.find.looked.clear();
        self.find.at = None;
        self.find.from = self.on_screen().start;
        let l: Vec<usize> = self.doc.as_ref().map(|d| d.texts.keys().copied().collect()).unwrap_or_default();
        for p in l { self.look(p); }
        self.wake();
    }
    fn look(&mut self, page: usize) {
        let what = plain(self.find.field.text.iter().copied()).0;
        let Some(t) = self.doc.as_ref().and_then(|d| d.texts.get(&page)) else { return };
        if !self.find.on || what.is_empty() || !self.find.looked.insert(page) { return; }
        let (chars, at) = plain(t.chars.iter().copied());
        let mut i = 0;
        let mut new = vec![];
        while i + what.len() <= chars.len() {
            if chars[i..i + what.len()] == what[..] { new.push((page, at[i], at[i + what.len() - 1] + 1)); i += what.len(); } else { i += 1; }
        }
        if new.is_empty() { return; }
        let now = self.find.at.map(|k| self.find.hits[k]);
        let k = self.find.hits.partition_point(|h| h.0 < page);
        self.find.hits.splice(k..k, new);
        // the first one from the page looked at on: shown once it is certain, or at once when it is on that page
        self.find.at = now.and_then(|h| self.find.hits.iter().position(|x| *x == h));
        if self.find.at.is_none() { self.first_hit(); }
    }
    fn first_hit(&mut self) {
        let (n, from) = (self.doc.as_ref().map_or(0, |d| d.sizes.len()), self.find.from);
        for p in (from..n).chain(0..from) {
            if !self.find.looked.contains(&p) { return; }
            if let Some(k) = self.find.hits.iter().position(|h| h.0 == p) { self.find.at = Some(k); self.show_hit(); return; }
        }
    }
    fn step(&mut self, by: isize) {
        let n = self.find.hits.len() as isize;
        if n == 0 { return; }
        self.find.at = Some(self.find.at.map_or(0, |k| (k as isize + by).rem_euclid(n) as usize));
        self.show_hit();
    }
    fn show_hit(&mut self) {
        let Some((p, a, b)) = self.find.at.map(|k| self.find.hits[k]) else { return };
        let h = self.view().3;
        let Some(d) = &self.doc else { return };
        if let Some(r) = d.texts.get(&p).and_then(|t| lines(t, a, b).first().copied()) {
            let s = d.sheets[p];
            let y = s.0 + f64::from(r[1]) * s.2;
            if y < self.y + 20. * self.s || y + f64::from(r[3] - r[1]) * s.2 > self.y + h - 20. * self.s { self.y = y - h / 3.; self.to = None; self.hold(); }
        }
        self.wake();
    }

    // ---- choosing words
    fn spot(&self, x: f64, y: f64) -> Option<(Spot, bool)> {
        let d = self.doc.as_ref()?;
        let i = self.on_screen().min_by_key(|&i| { let r = self.sheet(i); (f64::from(r.y) - y).max(y - f64::from(r.y + r.h)).max(0.) as i64 })?;
        let (r, t) = (self.sheet(i), d.texts.get(&i)?);
        let (u, v) = { let p = r.part(x, y); (p.0 as f32, p.1 as f32) };
        let shape = r.h as f32 / r.w as f32;
        let far = |b: &[f32; 4]| ((b[0] - u).max(u - b[2]).max(0.), (b[1] - v).max(v - b[3]).max(0.) * shape);
        // a line's own height counts more than how far along it is
        let (k, b, on) = t.boxes.iter().enumerate().filter(|(_, b)| b[2] > b[0] && b[3] > b[1]).map(|(k, b)| { let (dx, dy) = far(b); (k, b, dx + 8. * dy) }).min_by(|p, q| p.2.total_cmp(&q.2))?;
        let down = [k.wrapping_sub(1), k + 1].iter().any(|&j| t.boxes.get(j).is_some_and(|q| q[3] > q[1] && (q[0] + q[2] - b[0] - b[2]).abs() < 0.3 * (b[2] - b[0]) && (q[1] - b[1]).abs() > 0.5 * (b[3] - b[1])));
        let after = if down { v > (b[1] + b[3]) / 2. } else { u > (b[0] + b[2]) / 2. };
        Some(((i, k + usize::from(after)), on <= 0.))
    }
    /// Is this place near that letter: within most of a line's height above or below, a few letters beside?
    fn beside_word(&self, (i, k): Spot, x: f64, y: f64) -> bool {
        let (r, Some(t)) = (self.sheet(i), self.doc.as_ref().and_then(|d| d.texts.get(&i))) else { return false };
        [k.wrapping_sub(1), k].iter().filter_map(|k| t.boxes.get(*k)).filter(|b| b[2] > b[0]).any(|b| {
            let f = |v: f32, o: i32, z: i32| f64::from(o) + f64::from(v) * f64::from(z);
            let (a, c, e, g) = (f(b[0], r.x, r.w), f(b[1], r.y, r.h), f(b[2], r.x, r.w), f(b[3], r.y, r.h));
            let z = (g - c).max(e - a);
            (a - x).max(x - e) < 2. * z && (c - y).max(y - g) < 0.7 * z
        })
    }
    fn range(&self) -> Option<(Spot, Spot)> { self.marked.map(|(a, b)| (a.min(b), a.max(b))).filter(|(a, b)| a != b) }
    fn chosen(&self) -> String {
        let (Some((a, b)), Some(d)) = (self.range(), &self.doc) else { return String::new() };
        let mut s = String::new();
        for p in a.0..=b.0 {
            let Some(t) = d.texts.get(&p) else { continue };
            let (i, j) = (if p == a.0 { a.1 } else { 0 }, if p == b.0 { b.1 } else { t.chars.len() });
            // 2: a word divided at the end of a line; its halves are put together
            let mut cut = false;
            for &c in &t.chars[i.min(t.chars.len())..j.min(t.chars.len())] {
                if c == '\u{2}' { cut = true; } else if c != '\0' && c != '\r' { if !(cut && c == '\n') { s.push(c); } cut = false; }
            }
            if p < b.0 { s.push('\n'); }
        }
        s
    }
    /// Pages white on black: for reading only.
    fn night(&self) -> bool { self.kept.night && self.p.is_none() && self.e.is_none() }
    fn copy(&mut self) {
        let s = self.chosen();
        if s.is_empty() { return; }
        self.put_words(s);
    }
    fn put_words(&mut self, s: String) {
        test::note(|| format!("copy {s:?}"));
        if let Err(e) = snap::with_clipboard(|c| c.set_text(s)) { self.message = say!("コピーできませんでした: {e}", "Could not copy: {e}"); self.wake(); }
    }

    // ---- what the person does
    fn act(&mut self, what: Do) {
        if !matches!(what, Do::Extra | Do::List) { self.extra = false; }
        match what {
            Do::Open => {
                if test::on() { return; }
                let mut d = rfd::FileDialog::new().add_filter("PDF", &["pdf", "PDF"]);
                if let Some(w) = &self.window { d = d.set_parent(&**w); }
                if let Some(p) = d.pick_file() { self.open(p); }
            }
            Do::Less => self.set_zoom(Zoom::At(self.zoomed() / 1.25), None),
            Do::More => self.set_zoom(Zoom::At(self.zoomed() * 1.25), None),
            Do::Fit => { let z = match self.zoom { Zoom::Auto => Zoom::Width, Zoom::Width => Zoom::Page, _ => Zoom::Auto }; self.set_zoom(z, None); }
            Do::Find => { self.looking = false; if self.find.on { self.shut(); } else { self.find.on = true; self.find.field.all = true; self.field(); self.seek(); } }
            Do::Info => self.info = !self.info,
            Do::Before => self.step(-1),
            Do::Next => self.step(1),
            Do::Shut => self.shut(),
            Do::Thumbs => self.set_side(if self.side == Some(Side::Thumbs) { None } else { Some(Side::Thumbs) }),
            Do::Marks => self.set_side(if self.side == Some(Side::Marks) { None } else { Some(Side::Marks) }),
            Do::Extra => { self.extra = !self.extra; self.wake(); }
            Do::Notes => self.set_side(if self.side == Some(Side::Notes) { None } else { Some(Side::Notes) }),
            Do::Go(i) => self.go_mark(i),
            Do::Page => if self.doc.as_ref().is_some_and(|d| !d.sheets.is_empty()) { self.ask = Some((Ask::Page, Field::default())); self.field(); },
            Do::Back => self.travel(true),
            Do::Forth => self.travel(false),
            Do::Yes => self.answer(true),
            Do::No => self.answer(false),
            Do::Thumb(i) => self.jump(&Goes::Page(i, None)),
            Do::Mark(i) => { if let Some(g) = self.doc.as_ref().and_then(|d| d.marks.get(i)).and_then(|m| m.goes.clone()) { self.jump(&g); } }
            Do::Drop if self.ask.as_ref().is_some_and(|a| a.0 == Ask::Left) => { self.ask = None; self.take_left(None); }
            Do::Drop => { self.ask = None; self.leave(); }
            Do::Field | Do::Roll | Do::Ask | Do::List => {}
            Do::Edit | Do::AddPdf | Do::Left | Do::Right | Do::Take | Do::EditSave | Do::EditAs | Do::Part | Do::Tiles => self.act_edit(what),
            Do::Present | Do::Start | Do::EndShow | Do::Laser | Do::Black | Do::White | Do::Overview | Do::Prev | Do::Fwd | Do::Pause | Do::Zero | Do::NoteBig | Do::NoteSmall | Do::Draw | Do::Wipe | Do::Lens | Do::Longer | Do::Shorter | Do::NoteEdit | Do::Slide(_) | Do::SlideNow => self.act_show(what),
            Do::Blank(i) => self.form_press(i),
            Do::Option(k) => self.form_option(k),
            Do::Print => self.print(),
            Do::Licences => { let f = std::env::current_exe().unwrap_or_default().with_file_name("LICENSES.txt");
                #[cfg(target_os = "macos")]
                let f = of_bundle("Resources", "LICENSES.txt").unwrap_or(f);
                if !test::on() { if let Err(e) = opener::open(&f) { self.message = say!("{} を開けませんでした: {e}", "Could not open {}: {e}", f.display()); } } }
            Do::Fresh => { let u = news_at(); test::note(|| format!("web {u}")); if !test::on() { if let Err(e) = opener::open_browser(&u) { self.message = say!("{u} を開けませんでした: {e}", "Could not open {u}: {e}"); } } }
            Do::EditPanel(_) | Do::CutWhite | Do::CutNone | Do::Cut(..) | Do::NumPlace(_) | Do::NumForm(_) | Do::NumSkip(_) | Do::NumFrom(_) | Do::NumNone | Do::Lighter(_) => self.act_press(what),
            Do::Look | Do::Size2(_) | Do::Pair(_) | Do::Cover | Do::Spin(_) | Do::Theme(_) | Do::Parts(_) | Do::Paper(_) | Do::Lang(_) | Do::Night | Do::Snap => self.act_look(what),
            Do::Tab(i) => self.to_tab(i),
            Do::ShutTab(i) => self.close_tab(i),
            Do::Unlock => { self.ask = Some((Ask::Unlock, Field::default())); }
            Do::Undo | Do::Redo if self.e.is_some() => self.act_edit(what),
            Do::Tool(_) | Do::Colour(_) if self.p.is_some() => { self.act_mark(what); self.wake_show(); }
            Do::Save if self.ask.as_ref().is_some_and(|a| a.0 == Ask::Unlock) => { self.ask = None; self.unlock(false, false); }
            Do::Save if matches!(self.ask, Some((Ask::Ocr, _))) => { self.ask = None; self.ocr_begin(false); }
            Do::Ocr => self.act_ocr(),
            Do::Scan => self.act_scan(),
            Do::ScanRight => if matches!(self.ask, Some((Ask::Scan, _))) { self.ask = None; self.scan_begin(true); },
            Do::NewNote => self.new_note(),
            Do::Sketch => {}
            Do::SketchBack | Do::SketchWipe | Do::SketchNote => self.act_sketch(what),
            Do::Home => self.go_shelf(),
            Do::Rename => if let Some(p) = self.doc.as_ref().map(|d| d.path.clone()) { self.ask_name(p); },
            Do::ShelfAt(_) | Do::ShelfDir(_) | Do::ShelfItem(_) | Do::ShelfMenu(_) | Do::ShelfStar(_) | Do::ShelfName(_) | Do::ShelfOf(_) | Do::ShelfPick(_) | Do::ShelfRows(_) | Do::ShelfSort | Do::ShelfField => self.act_shelf(what),
            Do::Auto => { self.lay.auto = Some(!self.auto_on()); self.m.no_auto = false; if self.auto_on() { self.auto_save(true); } self.wake(); }
            Do::NewTab => self.new_tab(),
            Do::Sheet => self.more_paper(),
            Do::Save if matches!(self.ask, Some((Ask::First { .. }, _))) => { if let Some((Ask::First { edit }, _)) = self.ask.take() { if edit { self.edit_save(true); } else { self.save(true); } } }
            Do::Quote | Do::Memo => self.act_paper(what),
            Do::Chosen(n) => self.act_chosen(n),
            Do::Zotero => if let Some(h) = self.doc.as_ref().and_then(|d| d.zot.as_ref()) { let u = self.paper().map_or_else(|| zotero::link(h), |p| p.to.clone()); test::note(|| format!("web {u}")); if !test::on() { let _ = opener::open(u); } },
            _ => self.act_mark(what),
        }
        self.wake();
    }
    fn shut(&mut self) { self.find.on = false; self.find.hits.clear(); self.find.at = None; self.find.field.compose.clear(); if let Some(w) = &self.window { w.set_ime_allowed(false); } }
    /// The field that is typed into.
    fn typing(&mut self) -> Option<&mut Field> { match &mut self.ask { Some((_, f)) => Some(f), None if self.doc.is_none() => Some(&mut self.shelf.field), None => self.find.on.then_some(&mut self.find.field) } }
    /// Tells the system's input method whether there is one, and where.
    fn field(&self) {
        let Some(w) = &self.window else { return };
        let writing = self.ask.is_none() && (self.m.typing() || self.p.as_ref().is_some_and(|p| p.writing.is_some()));
        // a password is typed as it is; on a tablet it needs the keyboard, too
        w.set_ime_allowed(writing || self.find.on || self.doc.is_none() && self.ask.is_none() && (self.shelf.typing || !cfg!(target_os = "android")) || self.ask.is_some() && (cfg!(target_os = "android") || !matches!(self.ask, Some((Ask::Password { .. }, _)))));
        if writing {
            if let Some(r) = self.m.caret { w.set_ime_cursor_area(PhysicalPosition::new(r.x, r.y), PhysicalSize::new(r.w as u32, r.h as u32)); }
            return;
        }
        let what = if self.ask.is_some() { Do::Ask } else if self.doc.is_none() { Do::ShelfField } else { Do::Field };
        if let Some((r, _)) = self.buttons.iter().find(|b| b.1 == what) { w.set_ime_cursor_area(PhysicalPosition::new(r.x, r.y), PhysicalSize::new(r.w as u32, r.h as u32)); }
    }
    /// What the system's input method wrote, or is about to.
    fn ime(&mut self, i: Ime) {
        match i {
            Ime::Preedit(t, _) if self.ask.is_none() && self.area().is_some() => { if let Some(a) = self.area() { a.compose(t); } self.field(); self.wake(); }
            Ime::Preedit(t, _) => { if let Some(f) = self.typing() { if f.all && !t.is_empty() { f.clear(); } f.compose = t; } self.field(); self.wake(); }
            // it is in the text already: that was closed before the system had settled it
            Ime::Commit(t) if self.m.had.take().is_some_and(|h| h.0 == t && h.1.elapsed() < Duration::from_secs(1)) => {}
            Ime::Commit(t) => { if let Some(a) = self.area() { a.compose.clear(); } if let Some(f) = self.typing() { f.compose.clear(); } self.write(&t); }
            _ => {}
        }
    }
    fn write(&mut self, s: &str) {
        if self.ask.is_none() { if let Some(a) = self.area() { a.write(s); let n = self.form_limit(); self.form_trim(n); self.wake(); return; } }
        if let Some(f) = self.typing() { f.write(s); }
        if self.ask.is_none() { if self.doc.is_none() { self.words_seek(); self.shelf_sift(); } else { self.seek(); } }
        self.wake();
    }
    /// The answer to the question.
    fn answer(&mut self, yes: bool) {
        let Some((what, f)) = self.ask.take() else { return };
        self.field();
        self.wake();
        match what {
            Ask::Print => {
                #[cfg(not(windows))]
                if yes { self.print_pages(&f.string()); }
            }
            Ask::Left => self.take_left(Some(yes)),
            Ask::Ocr => if yes { self.ocr_begin(true); },
            Ask::Scan => if yes { self.scan_begin(false); },
            Ask::First { edit } => if yes { if let Some(d) = &self.doc { self.agreed.insert(d.path.clone()); } if edit { self.edit_save(false); } else { self.save(false); } },
            Ask::Black => if yes { self.save_black(); },
            Ask::Unlock => if yes { self.unlock(true, false); },
            Ask::Right { over } => if yes { self.unlock(over, true); },
            Ask::Leave => { if yes && !(if self.e.is_some() { self.edit_save(false) } else { self.save(false) }) { self.next = None; return; } if yes { self.leave(); } else { self.next = None; } }
            Ask::Page if yes => {
                let t = f.string();
                let t: String = t.trim().nfkc().collect();
                let Some(d) = &self.doc else { return };
                let i = d.names.iter().position(|n| *n == t).or_else(|| t.parse::<usize>().ok().and_then(|n| n.checked_sub(1))).filter(|i| *i < d.sheets.len());
                if let Some(i) = i { self.jump(&Goes::Page(i, None)); }
            }
            Ask::Name => if yes { self.rename(&f.string()); } else { self.shelf.naming = None; },
            Ask::Page => {}
            Ask::Password { .. } => {
                let Some(d) = self.doc.take() else { return };
                if yes { self.tried = Some(self.gen); let p = self.place.take(); self.load(d.path, Some(f.string()), p); } else {
                    if let Some(w) = &self.window { w.set_title("Datspin PDF"); }
                    self.message = tr("パスワードが入力されなかったので、開いていません。").into();
                }
            }
        }
    }

    /// Before the file is written over: a PDF as Zotero got it is asked about, once. true: wait for the answer.
    fn spares(&mut self, edit: bool) -> bool {
        if !self.doc.as_ref().is_some_and(|d| d.zot.as_ref().is_some_and(|z| z.first) && !self.agreed.contains(&d.path)) { return false; }
        self.ask = Some((Ask::First { edit }, Field::default()));
        self.wake();
        true
    }
    fn dirty(&self) -> bool { self.m.dirty() || self.e.as_ref().is_some_and(editing::Editing::dirty) }
    /// On with what waited for the marks to be saved or given up.
    fn leave(&mut self) {
        self.m.anew(false);
        if let Some(e) = &mut self.e { e.forget(); }
        match self.next.take() { Some(Next::Present(start)) => { self.edit_mode(false); self.act_show(if start { Do::Start } else { Do::Present }); } Some(Next::Edit) => { self.edit_mode(true); } Some(Next::View) => { self.edit_mode(false); } Some(Next::Close) => self.close(), Some(Next::Tab(i)) => { if self.e.is_some() { self.edit_mode(false); } self.to_tab(i); } Some(Next::Shut) => { if self.e.is_some() { self.edit_mode(false); } let i = self.tab; self.close_tab(i); } Some(Next::Open(p)) => self.open(p), None => {} }
    }
    fn close(&mut self) {
        self.commit();
        if self.blacking.is_some() { self.message = tr("墨消ししています…").into(); self.wake(); return; }
        if self.printing.is_some() { self.message = tr("印刷が終わるまでお待ちください。やめるには Esc を押してください。").into(); self.wake(); return; }
        self.auto_end();
        // the other tabs, one after the other
        for _ in 0..self.tabs.len() { let Some(i) = self.unsaved().filter(|i| *i != self.tab) else { break }; self.to_tab(i); self.auto_end(); if self.pending() { break; } }
        if let Some(i) = self.unsaved() { self.to_tab(i); self.next = Some(Next::Close); self.ask = Some((Ask::Leave, Field::default())); self.wake(); } else { self.write_down(); self.quit = true; }
    }

    // ---- going about in the document
    fn jump(&mut self, g: &Goes) {
        match g {
            Goes::Page(p, part) => {
                let Some(r) = self.doc.as_ref().and_then(|d| d.sheets.get(*p)).copied() else { return };
                self.back.push(self.here());
                self.forth.clear();
                self.y = match part { Some(v) => r.0 + f64::from(*v) * r.2 - 24. * self.s, None => r.0 - GAP * self.s };
                self.to = None;
                self.hold();
                self.wake();
            }
            Goes::Web(u) => {
                let low = u.to_ascii_lowercase();
                if ["http://", "https://", "mailto:"].iter().any(|s| low.starts_with(s)) { test::note(|| format!("web {u}")); if !test::on() { let _ = opener::open_browser(u); } }
                else { self.message = say!("開けないリンクです: {u}", "This link cannot be opened: {u}"); self.wake(); }
            }
        }
    }
    fn travel(&mut self, back: bool) {
        let Some(p) = (if back { self.back.pop() } else { self.forth.pop() }) else { return };
        let here = self.here();
        if back { self.forth.push(here); } else { self.back.push(here); }
        self.go(&p);
        self.wake();
    }
    fn link(&self, x: f64, y: f64) -> Option<&Goes> {
        if y < self.view().1 || x < self.view().0 { return None; }
        let d = self.doc.as_ref().filter(|d| !d.sheets.is_empty())?;
        let i = self.on_screen().find(|&i| self.sheet(i).has(x, y))?;
        let r = self.sheet(i);
        let (u, v) = { let p = r.part(x, y); (p.0 as f32, p.1 as f32) };
        d.texts.get(&i)?.links.iter().find(|(b, _)| u >= b[0] && u <= b[2] && v >= b[1] && v <= b[3]).map(|l| &l.1)
    }
    fn set_side(&mut self, side: Option<Side>) {
        let p = self.here();
        self.side = side;
        if side.is_some() && self.slim() { self.lay.lane = false; }
        self.side_y = 0.;
        self.arrange();
        self.go(&p);
        if side == Some(Side::Thumbs) { self.follow(true); }
        self.wake();
    }
    /// The rows of the list at the left: how high each is.
    fn row(&self, i: usize) -> f64 {
        let (Some(d), Some(side)) = (&self.doc, self.side) else { return 0. };
        self.s * match side { Side::Marks => 26., Side::Notes => listing::TALL, Side::Thumbs => { let (w, h) = d.sizes[i]; (THUMB * f64::from(h) / f64::from(w)).min(400.) + 34. } }
    }
    fn rows(&self) -> usize { self.doc.as_ref().map_or(0, |d| match self.side { Some(Side::Marks) => d.marks.len(), Some(Side::Notes) => self.m.list.len(), Some(Side::Thumbs) => d.sizes.len(), None => 0 }) }
    fn list_hold(&mut self) { let all: f64 = (0..self.rows()).map(|i| self.row(i)).sum::<f64>() + 12. * self.s; self.side_y = self.side_y.clamp(0., (all - self.view().3).max(0.)); }
    /// Keeps the small page of the one looked at in sight.
    fn follow(&mut self, middle: bool) {
        if self.side != Some(Side::Thumbs) || self.rows() == 0 { return; }
        let (i, h) = (self.here().page, self.view().3);
        let y: f64 = (0..i).map(|k| self.row(k)).sum::<f64>() + 6. * self.s;
        let r = self.row(i);
        if middle { self.side_y = y - (h - r) / 2.; } else if y < self.side_y { self.side_y = y; } else if y + r > self.side_y + h { self.side_y = y + r - h; }
        self.list_hold();
    }
    /// The file was written by another program (LaTeX, Octavo): read again, at the same place, once it is whole.
    fn watch(&mut self) {
        self.watched = Instant::now();
        self.busy_done();
        self.black_done();
        self.read_notes();
        // our own writing is no stranger's
        if self.auto.is_some() { return; }
        let Some(d) = self.doc.as_ref().filter(|d| !d.sheets.is_empty()) else { return };
        let now = stamp(&d.path);
        if now.is_none() || now == d.stamp { self.stirred = None; return; }
        if self.stirred != now { self.stirred = now; return; }                    // still being written? the same twice in a row
        if !whole(&d.path) { return; }
        self.stirred = None;
        let path = d.path.clone();
        if self.dirty() && self.auto_merge() { return; }
        if self.dirty() {
            if !self.m.warned { self.m.warned = true; self.message = tr("このファイルは、ほかのアプリで変わりました。保存していない分は「別名で保存」してください。").into(); self.wake(); }
            return;
        }
        let place = self.here();
        self.commit();
        self.m.anew(false);
        self.again(path, place);
    }
    fn key(&mut self, key: &Key, text: Option<&str>) {
        // Android's back: what is open closes, one after the other; then the program goes to the back
        #[cfg(target_os = "android")]
        if matches!(key, Key::Named(NamedKey::GoBack | NamedKey::BrowserBack)) {
            if self.extra || self.looking || self.info { (self.extra, self.looking, self.info) = (false, false, false); }
            else if self.ask.is_some() { self.answer(false); }
            else if self.m.pad.open { self.close_pad(); }
            else if self.find.on { self.shut(); }
            else if self.draws() { self.take(marking::Tool::Select); }
            else if self.side.is_some() { self.set_side(None); }
            else { droid::away(); }
            self.wake();
            return;
        }
        let (ctrl, shift) = (self.mods.control_key() || self.mods.super_key(), self.mods.shift_key());
        let h = self.view().3;
        if let (true, Key::Named(NamedKey::Tab)) = (ctrl, key) { let n = self.tabs.len(); self.to_tab((self.tab + if shift { n - 1 } else { 1 }) % n); return; }
        if let (true, Key::Character(c)) = (ctrl, key) {
            match c.to_lowercase().as_str() {
                "f" | "g" | "t" | "+" | "-" | "0" | "s" if self.p.is_some() => {}
                "o" => self.act(Do::Open),
                "p" if self.ask.is_none() => self.print(),
                "f" if self.doc.is_none() => self.act(Do::ShelfField),
                "f" => { if self.find.on { self.find.field.all = true; self.wake(); } else { self.act(Do::Find); } }
                "g" => self.act(Do::Page),
                "c" if self.mods.alt_key() => self.act_paper(Do::Quote),
                "c" if shift => self.snap_begin(),
                "c" => self.copy(),
                "s" if self.e.is_some() => { self.edit_save(shift); }
                "z" | "y" | "a" if self.e.is_some() && self.ask.is_none() => self.key_edit(c, shift),
                "s" => { self.save(shift); }
                "z" if self.doc.is_none() && self.ask.is_none() => self.act(Do::SketchBack),
                "z" if self.m.on && self.area().is_none() => self.undo(!shift),
                "y" if self.m.on && self.area().is_none() => self.undo(false),
                "a" if self.ask.is_none() && self.area().is_some() => { if let Some(a) = self.area() { a.all = true; } self.wake(); }
                "v" if self.ask.is_none() && self.area().is_some() => { if let Ok(s) = arboard::Clipboard::new().and_then(|mut c| c.get_text()) { self.write(&s); } }
                "a" if self.typing().is_some() => { if let Some(f) = self.typing() { f.all = true; } self.wake(); }
                "v" if self.typing().is_some() => { if let Ok(s) = arboard::Clipboard::new().and_then(|mut c| c.get_text()) { self.write(&s); } }
                "n" => self.act(Do::NewNote),
                "t" => self.act(Do::Thumbs),
                "+" | ";" | "=" => self.act(Do::More),
                "-" => self.act(Do::Less),
                "0" => self.act(Do::Fit),
                "q" => self.close(),
                "w" => { if self.tabs.len() > 1 { let i = self.tab; self.close_tab(i); } else { self.close(); } }
                _ => {}
            }
            return;
        }
        if *key == Key::Named(NamedKey::Escape) && self.snap_end() { return; }
        if self.printing.is_some() && *key == Key::Named(NamedKey::Escape) { self.engine.stop(); return; }
        if self.mods.alt_key() {
            match key { Key::Named(NamedKey::ArrowLeft) => self.travel(true), Key::Named(NamedKey::ArrowRight) => self.travel(false), _ => {} }
            return;
        }
        if self.ask.is_some() {
            match key { Key::Named(NamedKey::Enter) => self.answer(true), Key::Named(NamedKey::Escape) => self.answer(false), _ => { if let Some(f) = self.typing() { f.key(key, text); } self.wake(); } }
            return;
        }
        if self.doc.is_none() && self.p.is_none() {
            match key {
                Key::Named(NamedKey::Escape) => { self.shelf.field.clear(); self.shelf.typing = false; self.field(); self.shelf_sift(); }
                Key::Named(NamedKey::Enter) => { if !self.shelf.field.text.is_empty() { self.act(Do::ShelfItem(0)); } }
                Key::Named(NamedKey::PageDown) => self.shelf_roll(h * 0.9), Key::Named(NamedKey::PageUp) => self.shelf_roll(-h * 0.9),
                Key::Named(NamedKey::ArrowDown) => self.shelf_roll(80. * self.s), Key::Named(NamedKey::ArrowUp) => self.shelf_roll(-80. * self.s),
                _ => { if self.shelf.field.key(key, text).1 { self.words_seek(); self.shelf_sift(); } }
            }
            self.wake();
            return;
        }
        if self.key_show(key, text) { return; }
        if self.form_key(key, text, shift) { return; }
        if self.e.is_some() { self.key_tiles(key, shift); return; }
        if self.key_mark(key, text) { return; }
        if self.find.on {
            match key {
                Key::Named(NamedKey::Enter) => { self.step(if shift { -1 } else { 1 }); return; }
                Key::Named(NamedKey::Escape) => { self.act(Do::Shut); return; }
                Key::Named(NamedKey::PageDown) => { self.slide(h * 0.9); return; }
                Key::Named(NamedKey::PageUp) => { self.slide(-h * 0.9); return; }
                Key::Named(NamedKey::ArrowDown | NamedKey::ArrowUp) => {}
                _ => { let (its, new) = self.find.field.key(key, text); if new { self.seek(); } self.wake(); if its { return; } }
            }
        }
        match key {
            Key::Named(NamedKey::ArrowDown) => self.slide(60. * self.s),
            Key::Named(NamedKey::ArrowUp) => self.slide(-60. * self.s),
            Key::Named(NamedKey::PageDown | NamedKey::ArrowRight) => self.turn(1),
            Key::Named(NamedKey::PageUp | NamedKey::ArrowLeft) => self.turn(-1),
            Key::Named(NamedKey::Space) => self.slide(if shift { -0.9 } else { 0.9 } * h),
            Key::Named(NamedKey::Home) => { self.to = None; self.y = 0.; self.wake(); }
            Key::Named(NamedKey::End) => { self.to = None; self.y = f64::MAX; self.hold(); self.wake(); }
            Key::Named(NamedKey::Escape) => { self.marked = None; self.info = false; self.message.clear(); self.wake(); }
            Key::Named(NamedKey::F1) => self.act(Do::Info),
            _ => {}
        }
    }
    /// To the top of the page after this one, or before.
    fn turn(&mut self, by: isize) {
        let Some(d) = &self.doc else { return };
        let (at, g) = (self.to.unwrap_or(self.y), GAP * self.s);
        let i = d.sheets.partition_point(|r| r.0 - g <= at + 1.) as isize - 1;
        let n = d.sheets.len() as isize;
        let top = |i: isize| d.sheets[i.clamp(0, n - 1) as usize].0;
        if n == 0 { return; }
        let i = i.clamp(0, n - 1);
        // to the next row, or the one before; first to the top of this one
        let to = if by > 0 { (i..n).map(top).find(|y| *y > top(i) + 1.).unwrap_or(top(i)) } else if at - (top(i) - g) > 2. { top(i) } else { (0..i).rev().map(top).find(|y| *y < top(i) - 1.).unwrap_or(top(i)) };
        self.slide(to - g - at);
    }
    /// What is shown beside the pointer: what a button does, all of a tab's name.
    fn told(&self, d: Do) -> Option<String> { match d { Do::Tab(i) => self.doc.is_some().then(|| self.tab_name(i)), Do::ShelfItem(i) => self.shelf_name(i), _ => App::tip(d).map(|t| if cfg!(target_os = "macos") { t.replace("Ctrl+", "Cmd+") } else { t }) } }
    /// For a finger: the button beside it will do, too, in the bars and in a question.
    fn button_near(&self, x: f64, y: f64) -> Option<(Do, f64, f64)> {
        if let Some(b) = self.button_at(x, y) { return Some((b, x, y)); }
        if y >= self.view().1 && self.ask.is_none() { return None; }
        let off = |r: &Rect| { let q = (x.clamp(f64::from(r.x) + 1., f64::from(r.x + r.w) - 2.), y.clamp(f64::from(r.y) + 1., f64::from(r.y + r.h) - 2.)); ((q.0 - x).hypot(q.1 - y), q) };
        self.buttons.iter().map(|b| (off(&b.0), b.1)).filter(|b| b.0.0 < 8. * self.s).min_by(|a, b| a.0.0.total_cmp(&b.0.0)).map(|((_, (x, y)), d)| (d, x, y))
    }
    fn button_at(&self, x: f64, y: f64) -> Option<Do> { self.buttons.iter().rev().find(|b| b.0.has(x, y)).map(|b| b.1) }
    fn press(&mut self) {
        // the name of the button that was pointed at must not stay in the picture that is written on
        self.hover = (None, Instant::now());
        self.peek = None;
        self.fling = None;
        let (x, y) = self.mouse;
        if !matches!(self.button_at(x, y), Some(Do::Blank(_) | Do::Option(_) | Do::List)) { self.form_end(); }
        // beside the field of the page's number: it is put away
        if matches!(self.ask, Some((Ask::Page, _))) && self.button_at(x, y) != Some(Do::Ask) { self.answer(false); return; }
        if self.ask.is_some() && !matches!(self.button_at(x, y), Some(Do::Yes | Do::No | Do::Ask | Do::Drop | Do::Save | Do::ScanRight)) { return; }
        if self.e.is_some() && matches!(self.button_at(x, y), Some(Do::Tiles)) { self.press_tiles(x, y); return; }
        if self.button_at(x, y) == Some(Do::Pad) { self.press_pad(x, y); return; }
        // beside the paper: it closes, and that is all
        if self.m.pad.open && self.ask.is_none() && self.button_at(x, y).is_none() { self.close_pad(); return; }
        if let Some(b) = self.button_at(x, y) {
            if let Do::Card(n) = b { self.drag = Drag::Link(n, x, y); return; }
            if b == Do::Lane { self.bubble = Some(Instant::now()); return; }
            if b == Do::Roll {
                let r = self.thumb();
                if !r.has(x, y) { let h = self.view().3; self.slide(if y < f64::from(r.y) { -h } else { h } * 0.9); } else { self.drag = Drag::Roll(y - f64::from(r.y)); }
            } else if b == Do::Sketch { self.sketch_press(x, y, false); } else { self.act(b); }
            return;
        }
        if self.info || self.looking || self.extra { self.info = false; self.looking = false; self.extra = false; self.wake(); }
        if self.p.is_some() { if self.drawing() { self.press_mark(x, y, false); self.wake_show(); } return; }
        if y < self.view().1 || x < self.view().0 { return; }
        if self.press_lane(x, y) { return; }
        if self.m.adding.is_some() && self.quick.is_none() { self.add_begin(x, y); return; }
        self.to = None;
        if self.snap_press(x, y) { return; }
        // a link is followed when the button is let go at the same place: words in it can be chosen too
        self.on = self.link(x, y).cloned().map(|g| (g, x, y));
        let near = self.clicks.0.is_some_and(|t| t.elapsed() < Duration::from_millis(450)) && (self.clicks.1 .0 - x).hypot(self.clicks.1 .1 - y) < 5. * self.s;
        self.clicks = (Some(Instant::now()), (x, y), if near { self.clicks.2 + 1 } else { 1 });
        let spot = self.spot(x, y);
        self.after = None;
        // a marker need not be set down on a letter: beside the line will do
        let by = self.tool() == marking::Tool::Highlight && spot.is_some_and(|s| self.beside_word(s.0, x, y));
        if self.press_mark(x, y, by || spot.is_some_and(|s| s.1)) { self.marked = None; self.on = None; return; }
        if self.draws() { self.on = None; }
        let Some((p, on)) = spot else { self.marked = None; self.wake(); return };
        if self.mods.shift_key() { if let Some((a, _)) = self.marked { self.marked = Some((a, p)); self.drag = Drag::Words(a); self.wake(); return; } }
        if self.clicks.2 == 2 && on {
            // the word, the line's part of one kind of characters
            let t = &self.doc.as_ref().unwrap().texts[&p.0].chars;
            let k = p.1.min(t.len() - 1);
            let k = if k > 0 && class(t[k]) == 0 { k - 1 } else { k };
            let (mut a, mut b) = (k, k + 1);
            while a > 0 && class(t[a - 1]) == class(t[k]) { a -= 1; }
            while b < t.len() && class(t[b]) == class(t[k]) { b += 1; }
            self.marked = Some(((p.0, a), (p.0, b)));
        } else { self.marked = Some((p, p)); self.drag = Drag::Words(p); }
        self.wake();
    }
    fn let_go(&mut self) {
        // the button of the comments, not held: the comments come or go
        if self.bubble.take().is_some() { if self.button_at(self.mouse.0, self.mouse.1) == Some(Do::Lane) { self.act(Do::Lane); } return; }
        if self.quick.is_some() && !self.pen { self.quick_done(); return; }
        // a card: pressed, or its line pulled to another place
        if let Drag::Link(n, x, y) = self.drag {
            self.drag = Drag::None;
            if (self.mouse.0 - x).hypot(self.mouse.1 - y) < 8. * self.s { self.act(Do::Card(n)); } else { self.tie(n); }
            self.wake();
            return;
        }
        if self.sketch_tapped() { return; }
        // the line stays as it is on the screen: nothing is drawn until the hand rests, so that the next one can begin at once
        if self.inking().is_some_and(|i| i != marking::PAD) && self.p.is_none() && self.film.wet.is_some() {
            self.hush.set(true);
            self.let_go_all();
            self.hush.set(false);
            self.calm.set(true);
            self.film.done = true;
            self.lifted = Some(Instant::now());
            return;
        }
        // words marked, and on into the lane: a comment on them
        let (n, led) = (self.m.now_len(), matches!(self.drag, Drag::Words(_)) && self.draws() && self.in_lane());
        self.let_go_all();
        if led && self.m.now_len() > n { self.comment_last(); }
    }
    fn let_go_all(&mut self) {
        // what can be done with the words comes when the button is let go
        if matches!(self.drag, Drag::Words(_)) && self.marked.is_some() { self.wake(); }
        self.drag = Drag::None;
        if self.snap_take() { return; }
        if self.p.is_some() { if self.drawing() { self.end_mark(); self.wake_show(); } return; }
        if self.e.is_some() { self.drop_tiles(); return; }
        self.end_mark();
        if let Some((id, x, y)) = self.after.take() { if (self.mouse.0 - x).hypot(self.mouse.1 - y) < 4. * self.s { self.on = None; self.marked = None; self.pick(id); } }
        if let Some((g, x, y)) = self.on.take() { if (self.mouse.0 - x).hypot(self.mouse.1 - y) < 4. * self.s { self.marked = None; self.jump(&g); } }
    }
    fn moved(&mut self, x: f64, y: f64) {
        self.stage = None;
        let was = self.button_at(self.mouse.0, self.mouse.1);
        self.mouse = (x, y);
        if self.p.is_some() { if self.drawing() && self.move_mark(x, y) { self.wake_show(); return; } self.move_show(x, y); self.wake(); return; }
        if self.e.is_some() && self.move_tiles(x, y) { return; }
        if self.snap_move(x, y) || self.move_mark(x, y) { return; }
        if self.rubs() { self.wake(); }
        match self.drag {
            Drag::Words(a) => { if let Some((b, _)) = self.spot(x, y) { self.marked = Some((a, b)); } self.wake(); }
            Drag::Link(..) => self.wake(),
            Drag::Roll(by) => {
                let (_, top, _, h) = self.view();
                let (t, tall) = (f64::from(self.thumb().h), self.doc.as_ref().map_or(0., |d| d.tall));
                self.y = (y - by - top) / (h - t).max(1.) * (tall - h);
                self.to = None;
                self.hold();
                self.wake();
            }
            Drag::None => {
                let now = self.button_at(x, y);
                if now != was { self.wake(); }
                if now != self.hover.0 { self.hover = (now, Instant::now()); }
                self.peek_at(x, y);
                if let Some(w) = &self.window {
                    w.set_cursor(match now { Some(Do::Field | Do::Ask | Do::Blank(_)) => CursorIcon::Text, Some(_) => CursorIcon::Default, None if self.snap.is_some() => CursorIcon::Crosshair, None if self.on_grip(x, y) => CursorIcon::EwResize, None if self.rubs() && y > self.view().1 && x > self.view().0 => CursorIcon::Default, None if self.draws() && y > self.view().1 && x > self.view().0 => CursorIcon::Crosshair, None if self.link(x, y).is_some() => CursorIcon::Pointer, None if y > self.view().1 && self.spot(x, y).is_some_and(|s| s.1) => CursorIcon::Text, _ => CursorIcon::Default });
                }
            }
        }
    }
    /// How many times as far a notch of the wheel goes: faster the faster it is turned .
    fn turning(&mut self, notches: f64) -> f64 {
        let gap = self.wheel.0.map_or(9e9, |t| t.elapsed().as_secs_f64() * 1000.);
        let d = notches.signum();
        if gap > 300. || d != self.wheel.2 { self.wheel.1 = 0.; if d != self.wheel.2 { self.to = None; } } else { self.wheel.1 += ((1000. * notches.abs() / gap.max(8.)).min(60.) - self.wheel.1) * 0.35; }
        self.wheel = (Some(Instant::now()), self.wheel.1, d);
        (1. + (self.wheel.1 - 7.) / 5.).clamp(1., 8.)
    }
    /// The right button: a comment on the words chosen, on the mark that is there, or on the place.
    fn press_right(&mut self) {
        let (x, y) = self.mouse;
        if let Some(Do::ShelfItem(n)) = self.button_at(x, y) { self.act(Do::ShelfMenu(n)); return; }
        if self.p.is_some() || self.e.is_some() || self.ask.is_some() || self.m.pad.open || !self.reads() || y < self.view().1 || self.button_at(x, y).is_some() || self.doc.is_none() { return; }
        if self.range().is_some() { self.comment_chosen(); } else { self.comment_at(x, y); }
        self.wake();
    }
    fn pen_down(&mut self, x: f64, y: f64, rub: bool) {
        self.pen = true;
        self.fingers.clear();
        self.tap = None;
        self.mouse = (x, y);
        let (left, top, w, _) = self.view();
        let free = y > top && x < left + w && self.button_at(x, y).is_none();
        if self.button_at(x, y) == Some(Do::Sketch) && self.ask.is_none() { self.sketch_press(x, y, rub); return; }
        if free && !rub { self.pen_takes(); }
        if rub && (self.m.on || self.m.pad.open) { self.swap_eraser(true); }
        self.press_quiet();
    }
    /// A comment is to be put here, or on the words from here on.
    fn add_begin(&mut self, x: f64, y: f64) { (self.mouse, self.quick, self.marked) = ((x, y), Some((x, y)), None); if !self.on_mark(x, y) { self.press(); } }
    /// The button of the comments held down: a new one. When to look again.
    fn bubble_held(&mut self) -> Option<Instant> {
        const LONG: Duration = Duration::from_millis(450);
        let since = self.bubble.or((self.key == Some(Do::Lane)).then_some(self.held))?;
        if since.elapsed() < LONG { return Some(since + LONG); }
        (self.bubble, self.key, self.tap) = (None, None, None);
        self.act(Do::Comment);
        self.wake();
        None
    }
    fn quick_begin(&mut self, x: f64, y: f64) { self.pens = true; self.pen = true; self.fingers.clear(); self.tap = None; self.mouse = (x, y); self.quick = Some((x, y)); if !self.on_mark(x, y) { self.press(); } }
    /// The pen's button was held: what it went over gets a comment; or the place where it touched.
    fn quick_done(&mut self) {
        let Some((x, y)) = self.quick.take() else { return };
        self.drag = Drag::None;
        (self.on, self.after) = (None, None);
        if self.m.adding.is_some() { self.comment_added(x, y); return; }
        let far = (self.mouse.0 - x).hypot(self.mouse.1 - y) > 6. * self.s;
        if far && self.range().is_some() { self.comment_chosen(); } else { self.marked = None; self.comment_at(x, y); }
        self.wake();
    }
    /// Where the pen is: the finer place the window library works out from the tablet's own measures, unless the system says that
    /// it is elsewhere (a tablet set to only a part of the screen, as Wacom's driver can).
    #[cfg(windows)]
    fn pen_place(&self, x: f64, y: f64) -> (f64, f64) {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let Some((px, py)) = self.strokes.peek() else { return (x, y) };
        let Some(RawWindowHandle::Win32(h)) = self.window.as_ref().and_then(|w| w.window_handle().ok()).map(|h| h.as_raw()) else { return (x, y) };
        let mut p = windows_sys::Win32::Foundation::POINT { x: px, y: py };
        // SAFETY: our window's handle and a plain structure
        if unsafe { windows_sys::Win32::Graphics::Gdi::ScreenToClient(h.hwnd.get() as _, &mut p) } == 0 { return (x, y); }
        let (px, py) = (f64::from(p.x), f64::from(p.y));
        if (px - x).abs() > 3. || (py - y).abs() > 3. { (px, py) } else { (x, y) }
    }
    #[cfg(not(windows))]
    fn pen_place(&self, x: f64, y: f64) -> (f64, f64) { (x, y) }
    fn pen_point(&mut self, id: u64) { self.gap = None; if let Some((gap, press)) = self.strokes.next(id) { self.gap = gap; if self.press.is_some() { self.press = Some(press); } } }
    /// A finger or a pen: draws with a tool taken; else one moves the pages, two make them larger or smaller.
    fn touch(&mut self, t: &winit::event::Touch) {
        use winit::event::TouchPhase::{Cancelled, Ended, Moved, Started};
        let (x, y) = (t.location.x, t.location.y);
        // a pen is a pen from the first time it is seen: fingers then only move the pages, and a resting hand does nothing
        let (pen, rub, button) = pointer(t.id);
        #[cfg(windows)]
        if pen { let _ = self.strokes.load(t.id); }
        let (x, y) = if pen { self.pen_place(x, y) } else { (x, y) };
        self.press = t.force.map(|f| f.normalized() as f32).filter(|_| pen);
        if pen {
            self.pens = true;
            self.pen_point(t.id);
            // the button while one reads: a comment on what the pen goes over; while one writes it rubs
            let quick = (button || self.m.adding.is_some()) && !rub && self.p.is_none() && self.e.is_none() && self.ask.is_none() && !self.m.pad.open && self.reads();
            let rub = rub || button && !quick;
            match t.phase {
                Started if quick && y > self.view().1 && self.button_at(x, y).is_none() => self.quick_begin(x, y),
                Ended if self.quick.is_some() => { self.mouse = (x, y); self.pen = false; self.press = None; self.quick_done(); }
                Started => self.pen_down(x, y, rub),
                Moved => self.moved(x, y),
                Ended | Cancelled => { self.mouse = (x, y); self.let_go(); self.swap_eraser(false); self.pen = false; self.press = None; if !self.calm.get() { self.wake(); } }
            }
            return;
        }
        if self.pen { return; }
        let draws = self.draws() && !self.pens;
        let was = self.fingers.iter().position(|f| f.0 == t.id);
        match t.phase {
            Started => {
                self.fingers.push((t.id, x, y));
                self.tap = (self.fingers.len() == 1).then_some((x, y));
                self.held = Instant::now();
                self.trail.clear();
                // a button does its work when the finger leaves it; a finger that rests on it is told its name, and that is all
                self.key = None;
                self.long = None;
                // a hand that rests on the paper while a pen writes: it only moves the list
                if self.pens && self.button_at(x, y) == Some(Do::Sketch) { self.tap = None; return; }
                if let (1, Some((b, x, y))) = (self.fingers.len(), self.button_near(x, y).filter(|b| !matches!(b.0, Do::Roll | Do::Pad | Do::Sketch | Do::Tiles | Do::List | Do::Blank(_)))) {
                    (self.key, self.tap, self.mouse, self.hover) = (Some(b), None, (x, y), (Some(b), Instant::now()));
                    self.wake();
                    return;
                }
                // a finger stops the pages; that is no tap
                if self.fling.take().is_some() { self.tap = None; }
                if self.fingers.len() == 1 && self.m.adding.is_some() && y > self.view().1 && self.button_at(x, y).is_none() { self.tap = None; self.add_begin(x, y); return; }
                if self.fingers.len() == 1 && (draws || y < self.view().1 || self.button_at(x, y).is_some_and(|b| b != Do::Tiles)) { self.mouse = (x, y); self.tap = None; self.press(); }
            }
            Moved => {
                let Some(k) = was else { return };
                let (_, ox, oy) = std::mem::replace(&mut self.fingers[k], (t.id, x, y));
                if self.key.is_some() {
                    // it went away from the button: nothing is done
                    let list = self.in_list() || self.mouse.1 > self.view().1 && (self.doc.is_none() || self.side.is_some() && self.mouse.0 < self.view().0);
                    if (self.mouse.0 - x).hypot(self.mouse.1 - y) < if list { 8. } else { 30. } * self.s { return; }
                    self.key = None;
                    self.lifted();
                    // a list goes with the finger
                    if !list { return; }
                }
                if let [a, b] = self.fingers[..] {
                    self.quick = None;
                    let (o, far) = (if k == 0 { b } else { a }, |p: (f64, f64), q: (f64, f64)| (p.0 - q.0).hypot(p.1 - q.1).max(1.));
                    let f = far((x, y), (o.1, o.2)) / far((ox, oy), (o.1, o.2));
                    self.set_zoom(Zoom::At(self.zoomed() * f), Some(((x + o.1) / 2., (y + o.2) / 2.)));
                } else if self.tap.is_some_and(|(a, b)| (a - x).hypot(b - y) < 8. * self.s) { }
                else if draws && (x >= self.view().0 || self.p.is_some()) || self.drag != Drag::None || self.long.is_some() { self.moved(x, y); }
                else {
                    self.tap = None;
                    // not on words: the pages go with the finger, the comment still waits
                    if self.quick.is_some_and(|q| (q.0 - x).hypot(q.1 - y) > 8. * self.s) { self.quick = None; }
                    self.mouse = (x, y);
                    self.trail.push_back((Instant::now(), y));
                    while self.trail.front().is_some_and(|t| t.0.elapsed() > Duration::from_millis(100)) { self.trail.pop_front(); }
                    self.roll(0., (x - ox, y - oy));
                }
            }
            Ended | Cancelled => {
                if let Some(k) = was { self.fingers.remove(k); }
                if let Some(b) = self.key.take() {
                    if t.phase == Ended && (self.hover.1.elapsed() < REST || self.told(b).is_none()) { self.press(); self.let_go(); }
                    else if let (true, Do::ShelfItem(n)) = (t.phase == Ended, b) { self.act(Do::ShelfMenu(n)); }
                    self.lifted();
                    return;
                }
                self.mouse = (x, y);
                if let (true, Some(a), Some(b)) = (t.phase == Ended && self.fingers.is_empty() && self.p.is_none() && self.e.is_none(), self.trail.front(), self.trail.back()) {
                    let dt = (b.0 - a.0).as_secs_f64();
                    // still when it was lifted: no
                    let v = if dt > 0.01 && b.0.elapsed() < Duration::from_millis(60) { (a.1 - b.1) / dt } else { 0. };
                    if v.abs() > 250. * self.s { self.fling = Some((v.clamp(-9000. * self.s, 9000. * self.s), Instant::now())); self.wake(); }
                }
                self.trail.clear();
                if t.phase == Ended && self.tap.take().is_some() { self.press(); }
                self.let_go();
                if self.side.is_some() && x < self.view().0 { self.lifted(); }
            }
        }
    }
    /// No finger is on the screen: nothing is pointed at.
    fn lifted(&mut self) { self.mouse = (-1., -1.); self.hover = (None, Instant::now()); self.wake(); }
    /// A finger that rests on a word chooses it, and more when it goes on. When to look again.
    fn hold_word(&mut self) -> Option<Instant> {
        const LONG: Duration = Duration::from_millis(450);
        let (x, y) = self.tap.filter(|_| self.fingers.len() == 1 && self.p.is_none() && (self.e.is_some() || !self.draws()))?;
        if self.held.elapsed() < LONG { return Some(self.held + LONG); }
        self.tap = None;
        self.mouse = (x, y);
        if self.e.is_some() { self.long = self.rest_on_tile(x, y); return None; }
        // as the second press of a mouse does
        self.clicks = (Some(Instant::now()), (x, y), 1);
        self.press();
        self.on = None;
        if let Some((a, _)) = self.marked { self.drag = Drag::Words(a); }
        self.wake();
        None
    }
    /// notches of a wheel (up is more than 0), or a touchpad's pixels
    fn roll(&mut self, notches: f64, px: (f64, f64)) {
        if self.p.is_some() { self.roll_show(notches * 100. * self.s + px.1); return; }
        if self.doc.is_none() { let by = notches * 100. * self.s * if notches != 0. { self.turning(notches) } else { 0. } + px.1; self.shelf_roll(-by); return; }
        if self.e.is_some() { let by = notches * 100. * self.s * if notches != 0. { self.turning(notches) } else { 0. } + px.1; self.roll_tiles(-by); return; }
        if self.in_list() { self.list_roll(-(notches * 100. * self.s + px.1)); return; }
        if self.side.is_some() && self.mouse.0 < self.view().0 && self.mouse.1 > self.view().1 { self.side_y -= notches * 100. * self.s + px.1; self.list_hold(); self.wake(); return; }
        if self.mods.control_key() || self.mods.super_key() {
            let n = if notches != 0. { notches * 100. } else { px.1 / self.s };
            self.set_zoom(Zoom::At(self.zoomed() * (n * 0.002).exp()), Some(self.mouse));
        } else if notches != 0. {
            let gain = self.turning(notches);
            if self.mods.shift_key() { self.x -= notches * 100. * self.s; self.hold(); self.wake(); } else { self.slide(-notches * 100. * self.s * gain); }
        } else { self.to = None; self.y -= px.1; self.x -= px.0; self.hold(); self.wake(); }
    }

    // ---- drawing
    fn thumb(&self) -> Rect {
        let (_, top, _, h) = self.view();
        let tall = self.doc.as_ref().map_or(1., |d| d.tall).max(1.);
        let t = (h * h / tall).max(30. * self.s).min(h);
        let y = if tall > h { self.y / (tall - h) * (h - t) } else { 0. };
        Rect::new((self.size.0 - (ROLL - 3.) * self.s) as i32, (top + y) as i32, ((ROLL - 6.) * self.s) as i32, t as i32)
    }
    /// Where a page is in this window, also while the pointer is in that of the audience. None: it is not shown as it is.
    fn page_here(&mut self, page: usize) -> Option<Rect> {
        if self.p.is_some() && !self.slide_plain(page) { return None; }
        let stage = self.stage.take();
        let r = self.sheet(page);
        self.stage = stage;
        Some(r)
    }
    /// The page a line is being drawn on, in this window, and where it may be seen. None: no line, or all has to be drawn.
    fn ink_place(&mut self) -> Option<(Rect, Rect)> {
        let r = self.inking().and_then(|i| self.page_here(i))?;
        if self.inking() == Some(marking::PAD) { return Some((r, self.pad_view())); }
        if self.inking() == Some(marking::SKETCH) { return Some((r, self.sketch_view())); }
        let (left, top, w, h) = self.view();
        Some((r, if self.p.is_some() { r } else { Rect::new(left as i32, top as i32, w as i32, h as i32 + 1) }))
    }
    fn paint(&mut self) {
        let Some(win) = self.window.clone() else { return };
        // gliding
        if let Some(to) = self.to {
            let dt = self.then.elapsed().as_secs_f64().clamp(0.001, 0.05);
            self.then = Instant::now();
            self.y += (to - self.y) * (1. - (-dt / 0.045).exp());
            if (to - self.y).abs() < 1. { self.y = to; self.to = None; }
        }
        if let Some((v, t)) = self.fling.take() {
            let dt = t.elapsed().as_secs_f64().min(0.05);
            let y = self.y;
            // what is left of it after a third of a second is a third
            let left = v * (-dt / 0.33).exp();
            self.y += (v - left) * 0.33;
            self.hold();
            if (self.y - y).abs() > 0.01 && left.abs() > 25. * self.s || dt == 0. { self.fling = Some((left, Instant::now())); }
        }
        let (w, h) = (self.size.0 as i32, self.size.1 as i32);
        let (Some(nw), Some(nh)) = (NonZeroU32::new(w as u32), NonZeroU32::new(h as u32)) else { return };
        let Some(mut surface) = self.surface.take() else { return };
        let (mut part, mut still) = (false, false);
        if surface.resize(nw, nh).is_ok() {
            'frame: { if let Ok(mut b) = surface.buffer_mut() {
                let t = Instant::now();
                #[cfg(not(target_os = "macos"))]
                let fresh = b.age() == 1;
                #[cfg(target_os = "macos")]
                let fresh = self.last.len() == b.len() && { b.copy_from_slice(&self.last); true };
                let mut only = None;
                let mut c = Canvas { px: &mut b, w, h, clip: Rect::new(0, 0, w, h), night: self.night(), glow: false };
                // the pen went up, nothing else happened: the line is there already, and belongs to the film from now on
                if self.calm.get() && self.film.done && self.inking().is_none() && fresh && self.film.settle(&c) {
                    still = true;
                    break 'frame;
                }
                // asked for once more, and all is as it was: the same again
                if self.calm.get() && fresh && !self.film.done && self.inking().is_none() && !self.prepare { win.pre_present_notify(); send(b, None); still = true; break 'frame; }
                // nothing moves: what is seen is kept for the next line, so that its first dot has nothing to wait for
                if std::mem::take(&mut self.prepare) && fresh && self.inking().is_none() && self.drawn.take().is_some() {
                    self.film.under.resize(c.px.len(), 0);
                    self.film.under.copy_from_slice(c.px);
                    (self.film.wet, self.film.done) = (None, false);
                    self.calm.set(true);
                    still = true;
                    break 'frame;
                }
                let calm = self.calm.replace(false);
                self.lifted = None;
                if let Some((r, view)) = self.ink_place() {
                    let mut film = std::mem::take(&mut self.film);
                    only = self.paint_ink(&mut c, fresh, calm, &mut film, r, view, |a, c| { a.m.layers.next(); a.draw(c); });
                    self.film = film;
                } else {
                    (self.film.wet, self.film.done) = (None, false);
                    // room for the window as it is when the pen comes down: made before, it is not waited for then
                    if (self.m.on || self.drawing() || self.sketching()) && self.film.under.len() != c.px.len() { self.film.under = c.px.to_vec(); }
                    let was = self.rubbed.take().filter(|_| fresh);
                    let r = self.rubbing().and_then(|i| self.page_here(i));
                    let (place, now) = r.map_or((None, None), |r| self.rub_place(was, r, self.stage.is_none()));
                    if let (Some(place), Some(i), Some(r)) = (place, self.rubbing().filter(|_| self.p.is_some()), r) {
                        only = Some(self.draw_slide_part(&mut c, i, r, place));
                        c.clip = only.unwrap_or_default();
                        self.draw_eraser(&mut c);
                    }
                    else if let Some(place) = place { only = Some(self.draw_part(&mut c, place)); } else { self.m.layers.next(); self.draw(&mut c); }
                    self.rubbed = now;
                    if std::mem::take(&mut self.at_rest) && self.rubbed.is_none() && (self.draws() || self.sketching()) && self.p.is_none() { self.film.under.resize(c.px.len(), 0); self.film.under.copy_from_slice(c.px); self.calm.set(true); }
                }
                self.frame.push(t.elapsed().as_secs_f64() * 1000.);
                if self.frame.len() > 5000 { self.frame.clear(); }
                test::shot(&mut self.script, &b, w, h);
                #[cfg(target_os = "macos")]
                { self.last.resize(b.len(), 0); self.last.copy_from_slice(&b); }
                win.pre_present_notify();
                part = only.is_some();
                self.drawn = (!part && self.inking().is_none() && !self.calm.get()).then(Instant::now);
                send(b, only);
            } }
        }
        self.surface = Some(surface);
        if still { return; }
        if self.covered > 0. && std::mem::take(&mut self.uncover) && self.m.typing() && !self.m.pad.open {
            if let Some(r) = self.m.caret {
                let ((_, top, _, h), y) = (self.view(), self.y);
                let low = f64::from(r.y + r.h) + 16. * self.s - top - h;
                if low > 0. { self.y += low; self.hold(); if self.y != y { win.request_redraw(); } }
            }
        }
        // nothing else is wanted of a page being written on; the eraser may have taken lines of the file: the page is drawn without
        if part { if self.inking().is_none() { self.ask(); } return; }
        let ms = |t: Instant| Some(t.elapsed().as_secs_f64() * 1000.);
        if self.shown {
            if self.times[1].is_none() { self.times[1] = ms(self.began); }
            let there = self.doc.as_ref().is_some_and(|d| !d.sheets.is_empty() && self.on_screen().all(|i| d.pics.contains_key(&i)));
            if there && self.times[3].is_none() { self.times[3] = ms(self.asked); if self.times[2].is_none() && self.given && self.gen == 1 { self.times[2] = ms(self.began); } }
        }
        self.ask();
        let p = if self.side.is_some() { self.here().page } else { usize::MAX };
        if p != self.followed { self.followed = p; let y = self.side_y; self.follow(false); if self.side_y != y { win.request_redraw(); } }
        if self.to.is_some() || self.fling.is_some() { win.request_redraw(); }
    }
    /// Tells the engine what is wanted now.
    /// Helpers for the engine, when there is much to draw at once.
    pub fn summon(&self, many: bool) { if let Some(d) = self.doc.as_ref().filter(|_| many && self.auto.is_none() && !self.engine.helped()) { self.engine.help(self.gen, self.m.base.as_ref().map_or(&d.path, |b| &b.0), self.word.clone(), self.lay.spin); } }
    /// Small pages in the list are still to come (for the test).
    fn thumbs_missing(&self) -> bool {
        let (mut y, h) = (6. * self.s - self.side_y, self.view().3);
        (0..self.rows()).any(|i| { let at = y; y += self.row(i); at < h && y > 0. && self.doc.as_ref().is_some_and(|d| !d.thumbs.contains_key(&i)) })
    }
    fn ask(&mut self) {
        if self.p.is_some() { self.ask_slides(); return; }
        if self.e.is_some() { let _ = self.ask_tiles(); return; }
        let seen = self.on_screen();
        let finding = self.find.on && !self.find.field.text.is_empty() || self.lists();
        let from = self.find.from;
        let mut thumbs = vec![];
        if self.side == Some(Side::Thumbs) {
            let (mut y, h) = (6. * self.s - self.side_y, self.view().3);
            for i in 0..self.rows() {
                let r = self.row(i);
                if y + r > 0. && y < h { let (w, t) = ((THUMB * self.s) as usize, (r - 34. * self.s).max(1.) as usize); if self.doc.as_ref().is_some_and(|d| d.thumbs.get(&i).is_none_or(|p| p.w != w)) { thumbs.push((i, w, t)); } }
                y += r;
                if y > h { break; }
            }
        }
        let Some(d) = &mut self.doc else { return };
        let n = d.sheets.len();
        if n == 0 { return; }
        let near = seen.start.saturating_sub(1)..(seen.end + 3).min(n);
        let order = seen.clone().chain(seen.end..near.end).chain(near.start..seen.start);
        let want: Vec<_> = order.filter_map(|i| { let z = pixels((d.sheets[i].1, d.sheets[i].2)); (d.pics.get(&i).is_none_or(|p| (p.w, p.h) != z) || d.turns.get(&i).is_none_or(|t| *t < self.m.needs(i))).then_some((i, z.0, z.1)) }).collect();
        let mut texts: Vec<usize> = near.clone().filter(|i| !d.texts.contains_key(i)).collect();
        if finding { texts.extend((from..n).chain(0..from).filter(|i| !near.contains(i) && !d.texts.contains_key(i))); }
        // pages in sight are missing, frame after frame: one hand is not enough
        let late = want.iter().any(|w| seen.contains(&w.0) && !d.pics.contains_key(&w.0)) || thumbs.len() > 3;
        // not while a file is being opened: the first page comes sooner without
        self.late = if late && self.shown && self.asked.elapsed() > Duration::from_millis(400) { self.late + 1 } else { 0 };
        let many = self.late >= 2 && n > 3;
        self.summon(many);
        self.engine.want(want, texts, thumbs);
        let Some(d) = &mut self.doc else { return };
        // pictures far away go when there are many
        let bytes: usize = d.pics.values().map(|p| p.px.len() * 4).sum();
        if bytes > 160_000_000 { d.pics.retain(|i, _| *i + 3 >= near.start && *i <= near.end + 3); }
    }
    fn draw_roll(&self, c: &mut Canvas, k: &Colours) { if self.doc.as_ref().is_some_and(|d| d.tall > self.view().3) { let r = self.thumb(); c.button(r, k.soft, k.soft, r.w / 2); } }
    /// The same, only a place of it: what the eraser has changed.
    fn draw_part(&mut self, c: &mut Canvas, place: Rect) -> Rect {
        let k = if self.dark { &DARK } else { &LIGHT };
        let (left, top, w, h) = self.view();
        let all = c.clip;
        c.clip = place.within(Rect::new(left as i32, top.round() as i32, w as i32 + 1, h as i32 + 1)).within(all);
        let place = c.clip;
        c.fill(place, k.back);
        // what can be pressed is where it was
        let buttons = std::mem::take(&mut self.buttons);
        let range = self.range();
        self.draw_pages(c, k, range);
        self.draw_more_paper(c, k);
        self.draw_roll(c, k);
        self.buttons = buttons;
        self.draw_eraser(c);
        c.clip = all;
        place
    }
    /// The pages in sight with all that lies on them, within the canvas's clip.
    fn draw_pages(&mut self, c: &mut Canvas, k: &Colours, range: Option<(Spot, Spot)>) {
        for i in self.on_screen() {
            let r = self.sheet(i);
            let Some(d) = &self.doc else { break };
            c.fill(Rect::new(r.x - 1, r.y - 1, r.w + 2, r.h + 2), k.line);
            if self.script.is_some() { let seen = f64::from(((r.y + r.h).min(c.clip.y + c.clip.h) - r.y.max(c.clip.y)).max(0)) * f64::from(r.w); self.blank.1 += seen; if !d.pics.contains_key(&i) { self.blank.0 += seen; } }
            match d.pics.get(&i).or_else(|| d.thumbs.get(&i)) { Some(p) => c.picture(r, p), None => c.fill(r, 0xffffff) }
            self.draw_marks(c, i, r);
            self.draw_forms(c, i, r);
            let Some(d) = &self.doc else { break };
            let Some(t) = d.texts.get(&i) else { continue };
            let on = |b: [f32; 4]| { let f = |v: f32, o: i32, z: i32| o + (v * z as f32).round() as i32; let (x, y) = (f(b[0], r.x, r.w), f(b[1], r.y, r.h)); Rect::new(x, y, f(b[2], r.x, r.w) - x, f(b[3], r.y, r.h) - y) };
            for (q, hit) in self.find.hits.iter().enumerate().filter(|(_, x)| x.0 == i) { for b in lines(t, hit.1, hit.2) { c.marker(on(b), if self.find.at == Some(q) { 0xffa040 } else { 0xffe680 }); } }
            if let Some((a, b)) = range.filter(|(a, b)| a.0 <= i && b.0 >= i) {
                let (x, y) = (if a.0 == i { a.1 } else { 0 }, if b.0 == i { b.1 } else { t.chars.len() });
                for b in lines(t, x, y) { c.marker(on(b), 0xa8ccff); }
            }
        }
        if c.night { for i in self.on_screen() { let r = self.sheet(i); c.invert(r); } }
    }
    fn draw(&mut self, c: &mut Canvas) {
        self.settle_on();
        self.settle_row();
        let k = if self.dark { &DARK } else { &LIGHT };
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let (left, top, vw, h) = self.view();
        let w = self.size.0;
        let (left, top, wide) = (left as i32, top.round() as i32, w as i32);
        let all = c.clip;
        c.clip = Rect::new(left, top, vw as i32 + 1, h as i32 + 1);
        c.fill(c.clip, k.back);
        let range = self.range();
        self.buttons.clear();
        if self.p.is_some() { self.draw_show(c, k); }
        else if self.e.is_some() { self.draw_tiles(c, k); }
        else if self.doc.as_ref().is_some_and(|d| !d.sheets.is_empty()) {
            self.draw_pages(c, k, range);
            self.draw_more_paper(c, k);
            self.draw_snap(c, k);
        }
        c.clip = all;
        let plain = self.e.is_none() && self.p.is_none();
        if self.doc.is_some() && plain { self.buttons.push((Rect::new((w - ROLL * s) as i32, top, (ROLL * s) as i32 + 1, h as i32), Do::Roll)); }
        if self.doc.is_none() && self.p.is_none() { self.draw_shelf(c, k); }
        if self.side.is_some() && plain { self.draw_side(c, k, top); }
        if self.doc.is_some() && plain { self.draw_lane(c, k); self.draw_roll(c, k); }
        self.draw_panel(c, k);
        self.draw_menu(c, k);
        if self.p.is_some() && self.m.on { self.draw_eraser(c); }
        let ground = if plain && self.bands() > 0 { self.row_ground(c, k).0 } else { 0 };
        if self.m.on && self.p.is_none() { self.draw_group(c, k); self.draw_set(c, k); }
        if self.e.is_none() && self.p.is_none() { self.draw_eraser(c); }
        if self.e.is_some() { self.draw_edit_row(c, k); }
        if self.p.is_some() { self.draw_show_row(c, k); }
        if self.e.is_some() { self.draw_edit_panel(c, k); }
        let below = plain && self.below();
        if below { let w = self.tools_wide(); self.draw_tools(c, k, ((wide - w) / 2).max(px(4.)), ground); }
        // the bar
        let under = top;
        self.draw_strip(c, k);
        let up = self.strip() as i32;
        let top = up + px(BAR);
        c.fill(Rect::new(0, up, wide, top - up), k.panel);
        c.fill(Rect::new(0, top - 1, wide, 1), k.line);
        let (z, mid) = (14. * s as f32, up + px(BAR) / 2);
        let mouse = self.mouse;
        let named = |_: Do| false;
        // a little air between groups
        let air = |d: Do| if matches!(d, Do::Back | Do::Page | Do::Less) { px(8.) } else { px(2.) };
        // left and right: words, what they do, on, and how soon they go under "more" (0: never, MORE: always there)
        const MORE: u8 = 100;
        type Knob = (String, Do, bool, u8);
        let knob = |t: &str, d: Do, on: bool, soon: u8| -> Knob { (t.into(), d, on, soon) };
        let mut left: Vec<Knob> = vec![];
        let mut right: Vec<Knob> = vec![];
        if let Some(d) = self.doc.as_ref() {
            let (e, p) = (self.e.is_some(), self.p.is_some());
            if plain {
                left.push(knob(tr("ページ一覧"), Do::Thumbs, self.side == Some(Side::Thumbs), 1));
                if !d.marks.is_empty() { left.push(knob(tr("目次"), Do::Marks, self.side == Some(Side::Marks), 6)); }
                if self.side == Some(Side::Notes) || self.m.marked() { left.push(knob(tr("書き込み一覧"), Do::Notes, self.side == Some(Side::Notes), 5)); }
                if !self.back.is_empty() || !self.forth.is_empty() { left.push(knob("←", Do::Back, false, 0)); left.push(knob("→", Do::Forth, false, 4)); }
                let n = d.sizes.len();
                if n > 0 {
                    let i = self.here().page;
                    left.push(knob(&match d.names.get(i) { Some(a) if !a.is_empty() && *a != (i + 1).to_string() => format!("{a} ({}) / {n}", i + 1), _ => format!("{} / {n}", i + 1) }, Do::Page, false, 0));
                }
                left.push(knob("－", Do::Less, false, 8));
                left.push(knob(&format!("{}%", (self.zoomed() * 100.).round()), Do::Fit, false, 8));
                left.push(knob("＋", Do::More, false, 8));
                right.push(knob(tr("検索"), Do::Find, self.find.on, 0));
                right.push(knob(tr("表示"), Do::Look, self.looking, 3));
            }
            if self.m.locked { right.push(knob(tr("パスワードを外す"), Do::Unlock, false, 2)); }
            if !p { right.push(knob(tr("ページの編集"), Do::Edit, e, if e { 0 } else { MORE })); }
            right.push(knob(tr("発表者ツール"), Do::Present, p, if p { 0 } else { MORE }));
            if !p { right.push(knob(tr("スライドショー"), Do::Start, false, MORE)); right.extend(self.over.iter().map(|b| knob(&b.0, b.1, false, MORE))); }
            if plain && ocr::home().is_some() { right.push(knob(if self.reads_scan() { tr("文字の認識をやめる") } else { tr("スキャンの文字を認識（OCR）") }, Do::Ocr, false, MORE)); }
            if plain && scans::offered() { right.push(knob(if self.makes_scan() { tr("スキャンの整形をやめる") } else { tr("スキャンを読みやすくする") }, Do::Scan, false, MORE)); }
            if plain { right.push(knob(tr("引用つきでコピー"), Do::Quote, false, MORE)); right.push(knob(tr("囲んだ所を画像でコピー"), Do::Snap, false, MORE)); if self.m.marked() || self.paper().is_some_and(|p| !p.seen.is_empty()) { right.push(knob(tr("読書メモをコピー"), Do::Memo, false, MORE)); right.push(knob(tr("コメントを見える形で書き出す"), Do::Beside, false, MORE)); } if d.zot.is_some() { right.push(knob(tr("Zotero で表示"), Do::Zotero, false, MORE)); } }
        }
        // not made for Android yet
        if cfg!(target_os = "android") { right.retain(|b| !matches!(b.1, Do::Present | Do::Start | Do::Snap)); }
        if self.doc.is_some() { right.push(knob(tr("情報・言語"), Do::Info, self.info, MORE)); } else { self.draw_shelf_bar(c, k, mid); }
        // the tools stand in the middle, whatever has to go
        let one = self.one_bar();
        // what is looked for is typed in the bar, too
        let finds = one && self.find.on;
        let found = px(300.);
        let tools = if plain && !below && self.doc.is_some() { self.tools_wide() } else { 0 };
        let middle = if tools > 0 { tools + px(24.) - if finds { px(marking::SETS) } else { 0 } } else { 0 };
        let words = &mut self.words;
        let mut tall = |l: &[Knob]| l.iter().map(|b| if finds && b.1 == Do::Find { found } else { icons::wide(words, s, &b.0, b.1, named(b.1)) } + air(b.1)).sum::<i32>();
        let more = tall(&[knob(tr("その他"), Do::Extra, false, 0)]);
        self.folded.clear();
        while left.iter().chain(&right).any(|b| b.3 == MORE) || tall(&left) + tall(&right) + middle + px(20.) + if self.folded.is_empty() { 0 } else { more } > wide {
            let Some(top) = left.iter().chain(&right).map(|b| b.3).max().filter(|m| *m > 0) else { break };
            // back in the order they stand in
            let mut gone: Vec<Knob> = vec![];
            for l in [&mut left, &mut right] { gone.extend(l.iter().filter(|b| b.3 == top).cloned()); l.retain(|b| b.3 != top); }
            // the zoom has its place under View, too
            self.folded.splice(0..0, gone.into_iter().filter(|b| b.1 != Do::Fit).map(|b| (match b.1 { Do::Less => tr("縮小する").into(), Do::More => tr("拡大する").into(), _ => b.0 }, b.1, b.2)));
        }
        if self.folded.is_empty() { self.extra = false; } else { right.push(knob(tr("その他"), Do::Extra, self.extra, 0)); }
        let mut x = px(10.);
        for (i, b) in left.iter().enumerate() { if i > 0 { x += air(b.1); } x += self.press_place(c, k, x, mid, &b.0, b.1, b.2, named(b.1), false); }
        let end: i32 = right.iter().map(|b| icons::wide(&mut self.words, s, &b.0, b.1, false) + air(b.1)).sum();
        if tools > 0 {
            let x = ((wide - tools) / 2).min(wide - px(22.) - end - tools).max(x + px(12.));
            let x = self.draw_tools(c, k, x, mid);
            if one { self.draw_set_in(c, k, x, wide - px(20.) - end - if finds { found - px(34.) } else { 0 }, mid); }
        }
        let mut r = wide - px(10.);
        for b in right.iter().rev() {
            if finds && b.1 == Do::Find { self.draw_find_in(c, k, Rect::new(r - found, mid - px(17.), found, px(34.))); r -= found + air(b.1); continue; }
            r -= self.press_place(c, k, r, mid, &b.0, b.1, b.2, named(b.1), true) + air(b.1);
        }
        if self.extra {
            let l = self.folded.clone();
            let w = l.iter().map(|b| self.words.wide(&b.0, z) as i32).max().unwrap_or(0) + px(44.);
            let b = Rect::new(wide - w - px(8.), under + px(4.), w, px(34.) * l.len() as i32 + px(10.));
            c.button(b, k.panel, k.line, px(10.));
            self.buttons.push((b, Do::List));
            for (i, (t, d, on)) in l.into_iter().enumerate() {
                let q = Rect::new(b.x + px(5.), b.y + px(5.) + px(34.) * i as i32, b.w - px(10.), px(34.));
                let over = q.has(mouse.0, mouse.1);
                c.flat(q, on, over, k, px(6.));
                self.words.put(c, &t, (q.x + px(12.)) as f32, q.y + q.h / 2, z, if on { k.ink } else { k.text });
                self.buttons.push((q, d));
            }
        }
        if plain { self.draw_kit(c, k); if self.m.on { self.draw_palette(c, k); } }
        self.draw_look(c, k, under);
        if self.find.on && !finds { self.draw_find(c, k, under); }
        if self.info { self.draw_info(c, k, under); }
        if !self.message.is_empty() {
            let (z, t) = (14. * s as f32, self.message.clone());
            let tw = self.words.wide(&t, z) as i32 + px(32.);
            let b = Rect::new((wide - tw) / 2, all.h - px(60.), tw, px(40.));
            // seen at once: the other way round than the window
            c.button(b, k.text, k.text, px(8.));
            self.words.put(c, &t, (b.x + px(16.)) as f32, b.y + b.h / 2, z, k.panel);
        }
        if plain { self.draw_list(c, k); self.draw_pad(c, k); }
        self.draw_chosen(c, k);
        self.draw_peek(c, k);
        #[cfg(windows)]
        { let h = self.strip() as i32; frame::tell(h, self.buttons.iter().map(|b| b.0).filter(|r| r.y < h && r.y + r.h <= h + 1).collect()); }
        if self.ask.is_some() {
            // a question waits for its answer: all else steps back
            if !matches!(self.ask, Some((Ask::Page, _))) { for p in c.px.iter_mut() { *p = (*p >> 1 & 0x7f7f7f) + (*p >> 3 & 0x1f1f1f); } }
            self.draw_ask(c, k);
        }
        // what a button is, once the pointer rests on it
        if let Some(t) = self.hover.0.filter(|b| self.button_at(self.mouse.0, self.mouse.1) == Some(*b) && self.hover.1.elapsed() >= REST && self.drag == Drag::None).and_then(|b| self.told(b)) {
            // no keys there
            let t = if cfg!(target_os = "android") && !matches!(self.hover.0, Some(Do::Tab(_) | Do::ShelfItem(_) | Do::Lane)) { t.split(['（', '(']).next().unwrap_or(&t).trim_end().to_string() } else { t };
            let z = 13. * s as f32;
            let tw = self.words.wide(&t, z) as i32 + px(16.);
            let b = Rect::new((self.mouse.0 as i32 - tw / 2).min(wide - tw - px(4.)).max(px(4.)), self.mouse.1 as i32 + px(if self.key.is_some() { 46. } else { 22. }), tw, px(26.));
            c.button(b, k.text, k.text, px(5.));
            self.words.put(c, &t, (b.x + px(8.)) as f32, b.y + b.h / 2, z, k.panel);
        }
    }
    fn draw_side(&mut self, c: &mut Canvas, k: &Colours, top: i32) {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let (w, h) = (self.view().0 as i32, self.view().3);
        let all = c.clip;
        c.clip = Rect::new(0, top, w, h as i32 + 1);
        c.fill(c.clip, k.panel);
        self.buttons.push((c.clip, Do::List));
        let here = self.here().page;
        if self.side == Some(Side::Notes) {
            self.list_marks();
            if self.m.list.is_empty() { let t = if self.read_all() { tr("書き込みはありません") } else { tr("探しています…") }; self.words.put(c, t, px(14.) as f32, top + px(24.), 13. * s as f32, k.soft); }
        }
        let mut y = 6. * s - self.side_y;
        let z = 13. * s as f32;
        // of the bookmarks: the last one before the place looked at
        let mark = self.doc.as_ref().and_then(|d| d.marks.iter().rposition(|m| matches!(m.goes, Some(Goes::Page(p, _)) if p <= here)));
        for i in 0..self.rows() {
            let r = self.row(i);
            if y > h { break; }
            if y + r > 0. {
                let b = Rect::new(0, top + y.round() as i32, w - 1, r.round() as i32);
                let on = match self.side { Some(Side::Marks) => mark == Some(i), Some(Side::Notes) => self.m.chosen == Some(self.m.list[i].id), _ => here == i };
                if on || b.has(self.mouse.0, self.mouse.1) { c.fill(b, if on { k.over } else { k.button }); }
                if self.side == Some(Side::Notes) { self.draw_note(c, k, i, b); y += r; continue; }
                let d = self.doc.as_ref().unwrap();
                match self.side {
                    Some(Side::Marks) => {
                        let m = &d.marks[i];
                        let (t, x) = (m.words.clone(), 10. + 12. * m.deep as f64);
                        self.words.put(c, &t, px(x) as f32, b.y + b.h / 2, z, k.text);
                        self.buttons.push((b, Do::Mark(i)));
                    }
                    _ => {
                        let t = Rect::new((w - px(THUMB)) / 2, b.y + px(6.), px(THUMB), b.h - px(34.));
                        c.fill(Rect::new(t.x - 1, t.y - 1, t.w + 2, t.h + 2), if on { k.main } else { k.line });
                        if on { let q = px(2.); c.fill(Rect::new(t.x - q, t.y - q, t.w + 2 * q, t.h + 2 * q), k.main); }
                        match d.thumbs.get(&i) { Some(p) => c.picture(t, p), None => c.fill(t, 0xffffff) }
                        let name = d.names.get(i).filter(|n| !n.is_empty() && **n != (i + 1).to_string()).map_or((i + 1).to_string(), |n| format!("{n} ({})", i + 1));
                        let tw = self.words.wide(&name, z);
                        self.words.put(c, &name, (w as f32 - tw) / 2., b.y + b.h - px(14.), z, k.text);
                        self.buttons.push((b, Do::Thumb(i)));
                    }
                }
            }
            y += r;
        }
        c.fill(Rect::new(w - 1, top, 1, h as i32 + 1), k.line);
        c.clip = all;
    }
    /// A field with what is typed in it; returns nothing, remembers its place as `what`.
    fn draw_field(&mut self, c: &mut Canvas, k: &Colours, f: Rect, field: &Field, hide: bool, what: Do) {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let (z, mid) = (14. * s as f32, f.y + f.h / 2);
        c.button(f, k.back, k.main, px(4.));
        let all = c.clip;
        c.clip = Rect::new(f.x + px(4.), f.y, f.w - px(8.), f.h);
        let show = |l: &[char]| -> String { if hide { "●".repeat(l.len()) } else { l.iter().collect() } };
        let (before, after) = (show(&field.text[..field.caret]), show(&field.text[field.caret..]));
        let room = (f.w - px(16.)) as f32;
        let full = self.words.wide(&before, z) + self.words.wide(&field.compose, z);
        let x0 = (f.x + px(8.)) as f32 - (full - room).max(0.);
        if field.all && !field.text.is_empty() { let t = self.words.wide(&format!("{before}{after}"), z); c.fill(Rect::new(x0 as i32, f.y + px(4.), t as i32, f.h - px(8.)), if self.dark { 0x35547d } else { 0xb8d4f8 }); }
        let mut x = self.words.put(c, &before, x0, mid, z, k.text);
        let from = x;
        x = self.words.put(c, &field.compose, x, mid, z, k.text);
        if x > from { c.fill(Rect::new(from as i32, mid + px(9.), (x - from) as i32, px(1.).max(1)), k.text); }
        c.fill(Rect::new(x as i32, mid - px(9.), px(1.).max(1), px(18.)), k.text);
        self.words.put(c, &after, x, mid, z, k.text);
        c.clip = all;
        self.buttons.push((f, what));
    }
    /// The number of a page is typed where it stands in the bar: nothing comes over the page (the user, 2026-12-30).
    fn draw_page_field(&mut self, c: &mut Canvas, k: &Colours, field: &Field) {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let r = self.buttons.iter().find(|b| b.1 == Do::Page).map_or(Rect::new(px(8.), self.strip() as i32 + px(7.), px(90.), px(34.)), |b| b.0);
        let r = Rect::new(r.x, r.y + px(2.), r.w.max(px(72.)), r.h - px(4.));
        c.fill(r, k.panel);
        self.draw_field(c, k, r, field, false, Do::Ask);
        if field.text.is_empty() && field.compose.is_empty() { let n = self.doc.as_ref().map_or(0, |d| d.sizes.len()); self.words.put(c, &format!("1 – {n}"), (r.x + px(14.)) as f32, r.y + r.h / 2, 14. * self.s as f32, k.soft); }
    }
    fn draw_ask(&mut self, c: &mut Canvas, k: &Colours) {
        let Some((what, field)) = self.ask.clone() else { return };
        if what == Ask::Page { self.draw_page_field(c, k, &field); return; }
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let z = 14. * s as f32;
        let first = self.doc.as_ref().is_some_and(|d| d.zot.as_ref().is_some_and(|z| z.first));
        let t = match what { Ask::Scan => tr("読みやすい PDF を別に作ります。元の PDF は変わりません。\n見開きを分け、傾きや曲がりを直し、紙を白くします。\n書き込み・しおり・検索用の文字は、新しい PDF には入りません。\nどちら向きに読む本ですか。"), Ask::Ocr => if first { tr("スキャンしたページの文字を読み取り、検索や選択ができるようにします。\nZotero の元の PDF なので、別のファイルに保存します。") } else { tr("スキャンしたページの文字を読み取り、検索や選択ができるようにします。\n見た目は変わりません。文字のあるページは飛ばします。") }, Ask::Black => tr("黒く塗ったところの文字や絵を、ファイルから取り除きます。\n別のファイルに保存し、元のファイルはそのまま残します。\n塗ったページは画像になり、添付ファイルと文書情報は消えます。"), Ask::Left => tr("前回、保存していない変更が残っています。\n戻しますか。"), Ask::First { .. } => tr("Zotero にある、元のままの PDF です。上書きすると元に戻せません。\n元の PDF を残すには、別名で保存するか、Zotero でこの文献を\n右クリックし、「Datspin PDF で書き込む」で写しを作ってください。"), Ask::Leave => if self.e.is_some() { tr("ページの編集がまだ保存されていません。") } else { tr("書き込みや記入がまだ保存されていません。") },
            Ask::Name => tr("新しい名前"),
            Ask::Print => tr("印刷するページ（空のままで全ページ。例: 1-3, 5）"),
            Ask::Unlock => tr("パスワードと制限のない PDF として保存します。\nだれでも開けるようになります。"),
            Ask::Right { .. } => tr("この PDF は、作った人が変更や印刷などを制限しています。\n制限を外せるのは、ご自身の PDF か、外す権限のある PDF だけです。"), Ask::Page => tr("移動先のページ番号"), Ask::Password { again: false } => tr("この PDF のパスワードを入力してください。"), Ask::Password { again: true } => tr("パスワードが違います。もう一度入力してください。") };
        // a narrow window: the lines are broken, the box gets higher
        let w = px(500.).min(self.size.0 as i32 - px(12.));
        let room = (w - px(36.)) as f32;
        let mut l: Vec<String> = vec![];
        for t in t.lines() {
            let mut now = String::new();
            for ch in t.chars() { now.push(ch); if self.words.wide(&now, z) > room { now.pop(); l.push(std::mem::replace(&mut now, ch.to_string())); } }
            l.push(now);
        }
        let h = px(150. + 24. * l.len().saturating_sub(if w < px(500.) { 2 } else { 3 }) as f64);
        let b = Rect::new((self.size.0 as i32 - w) / 2, (self.size.1 as i32 - h) / 3, w, h);
        c.button(b, k.panel, k.line, px(10.));
        for (i, t) in l.iter().enumerate() { self.words.put(c, t, (b.x + px(20.)) as f32, b.y + px(26. + 24. * i as f64), z, k.text); }
        if matches!(what, Ask::Name | Ask::Page | Ask::Print | Ask::Password { .. }) { self.draw_field(c, k, Rect::new(b.x + px(20.), b.y + px(46.), w - px(40.), px(32.)), &field, matches!(what, Ask::Password { .. }), Do::Ask); }
        let mut x = b.x + w - px(20.);
        let l: &[(&str, Do, bool)] = if what == Ask::Scan { &[("横書き（左から）", Do::Yes, true), ("縦書き（右から）", Do::ScanRight, true), ("やめる", Do::No, false)] } else if what == Ask::Ocr && first { &[("別名で保存", Do::Save, true), ("やめる", Do::No, false)] } else if what == Ask::Ocr { &[("このファイルに入れる", Do::Yes, true), ("別名で保存", Do::Save, false), ("やめる", Do::No, false)] } else if matches!(what, Ask::Unlock | Ask::First { .. }) { &[("別名で保存", Do::Save, true), ("上書き保存", Do::Yes, false), ("やめる", Do::No, false)] } else if matches!(what, Ask::Right { .. }) { &[("権限があるので外す", Do::Yes, true), ("やめる", Do::No, false)] } else if what == Ask::Black { &[("墨消しして保存", Do::Yes, true), ("やめる", Do::No, false)] } else if what == Ask::Left { &[("戻す", Do::Yes, true), ("あとで", Do::No, false), ("捨てる", Do::Drop, false)] } else if what == Ask::Leave { &[("保存", Do::Yes, true), ("やめる", Do::No, false), ("保存しない", Do::Drop, false)] } else { &[(if what == Ask::Print { "印刷" } else { "OK" }, Do::Yes, true), ("やめる", Do::No, false)] };
        for &(n, d, main) in l {
            let t = tr(n);
            let bw = self.words.wide(t, z) as i32 + px(32.);
            let r = Rect::new(x - bw, b.y + h - px(48.), bw, px(32.));
            let over = r.has(self.mouse.0, self.mouse.1);
            { let q = if main { k.main } else if over { k.over } else { k.button }; c.button(r, q, q, px(7.)); }
            self.words.put(c, t, (r.x + px(16.)) as f32, r.y + r.h / 2, z, if main { 0xffffff } else { k.text });
            self.buttons.push((r, d));
            x = r.x - px(8.);
        }
    }
    fn draw_find(&mut self, c: &mut Canvas, k: &Colours, top: i32) {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let (bw, bh) = (px(420.).min(self.size.0 as i32 - px(30.)), px(44.));
        let b = Rect::new(self.size.0 as i32 - bw - px(22.), top + px(6.), bw, bh);
        c.button(b, k.panel, k.line, px(7.));
        self.buttons.push((b, Do::List));
        self.draw_find_in(c, k, b);
    }
    /// The field, which of how many, on and back.
    fn draw_find_in(&mut self, c: &mut Canvas, k: &Colours, b: Rect) {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let mid = b.y + b.h / 2;
        let f = Rect::new(b.x + px(6.), mid - px(14.), b.w - px(168.), px(28.));
        let field = self.find.field.clone();
        self.draw_field(c, k, f, &field, false, Do::Field);
        let n = self.doc.as_ref().map_or(0, |d| d.sizes.len());
        let more = if self.find.looked.len() < n && !self.find.field.text.is_empty() { "…" } else { "" };
        let t = if self.find.field.text.is_empty() { String::new() } else { format!("{} / {}{more}", self.find.at.map_or(0, |i| i + 1), self.find.hits.len()) };
        let z = 13. * s as f32;
        let tw = self.words.wide(&t, z);
        self.words.put(c, &t, (f.x + f.w + px(34.)) as f32 - tw / 2., mid, z, k.soft);
        for (i, d) in [Do::Before, Do::Next, Do::Shut].into_iter().enumerate() {
            let r = Rect::new(b.x + b.w - px(32. * (3 - i) as f64), mid - px(14.), px(30.), px(28.));
            c.flat(r, false, r.has(self.mouse.0, self.mouse.1), k, px(7.));
            icons::draw(c, s as f32, d, ((r.x + r.w / 2) as f32, mid as f32), k.soft);
            self.buttons.push((r, d));
        }
    }
    /// The program itself: its version, a newer one, its licences, the language.
    fn draw_info(&mut self, c: &mut Canvas, k: &Colours, top: i32) {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let z = 14. * s as f32;
        let w = px(330.);
        let b = Rect::new(self.size.0 as i32 - w - px(8.), top + px(4.), w, px(116.));
        c.button(b, k.panel, k.line, px(10.));
        self.buttons.push((b, Do::List));
        self.words.put(c, concat!("Datspin PDF ", env!("CARGO_PKG_VERSION")), (b.x + px(16.)) as f32, b.y + px(24.), z, k.text);
        let (mut x, mid) = (b.x + px(6.), b.y + px(56.));
        x += self.small(c, k, x, mid, tr("新しい版を確かめる"), Do::Fresh, false) + px(5.);
        self.small(c, k, x, mid, tr("ライセンス"), Do::Licences, false);
        let (mid, now) = (b.y + px(90.), self.kept.lang);
        self.words.put(c, tr("言語"), (b.x + px(16.)) as f32, mid, z, k.soft);
        let mut x = b.x + px(78.);
        for (t, n) in [(tr("自動"), 0), ("日本語", 1), ("English", 2)] { x += self.small(c, k, x, mid, t, Do::Lang(n), now == n) + px(5.); }
    }
    /// What is told goes by itself after a while. What failed, or still goes on, stays until something else happens.
    fn told_goes(&mut self) -> Option<Instant> {
        if self.message.is_empty() { self.said.0.clear(); return None; }
        if self.said.0 != self.message { self.said = (self.message.clone(), Instant::now()); }
        if lang::stays(&self.message) || self.m.adding.is_some() || self.inking().is_some() || self.making.is_some() { return None; }
        let until = self.said.1 + Duration::from_millis(3000 + 70 * self.message.chars().count() as u64);
        if Instant::now() < until { return Some(until); }
        self.message.clear();
        self.wake();
        None
    }
}
/// Has the file a PDF's beginning and end?
fn whole(p: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let go = || -> std::io::Result<bool> {
        let mut f = std::fs::File::open(p)?;
        let n = f.metadata()?.len();
        let (mut a, mut b) = (vec![], vec![]);
        (&mut f).take(1029).read_to_end(&mut a)?;
        f.seek(SeekFrom::Start(n.saturating_sub(2048)))?;
        f.take(2048).read_to_end(&mut b)?;
        Ok(a.windows(5).any(|w| w == b"%PDF-") && b.windows(5).any(|w| w == b"%%EOF"))
    };
    go().unwrap_or(false)
}
/// The points of a pen that came at once, in one message of the system: when each was made, and how hard it was pressed. The
/// window library hands them over one after the other with neither (all with the last one's weight).
#[derive(Default)]
struct Strokes {
    #[cfg(windows)] id: u32, #[cfg(windows)] last: u64, #[cfg(windows)] before: u64, #[cfg(windows)] l: std::collections::VecDeque<(u64, u32, i32, i32)>,
    #[cfg(target_os = "android")] id: u64, #[cfg(target_os = "android")] last: i64,
}
impl Strokes {
    /// The next point: seconds since the one before it, and 0 to 1.
    #[cfg(windows)]
    fn load(&mut self, id: u64) -> Option<()> {
        use windows_sys::Win32::UI::Input::Pointer::{GetPointerPenInfo, GetPointerPenInfoHistory, POINTER_PEN_INFO};
        let id = id as u32;
        // SAFETY: plain structures that the system fills, of the number it is told
        unsafe {
            let mut i: POINTER_PEN_INFO = std::mem::zeroed();
            if GetPointerPenInfo(id, &mut i) == 0 { return None; }
            let now = i.pointerInfo.PerformanceCount;
            if (id, now) != (self.id, self.last) {
                if id != self.id { self.before = 0; }
                (self.id, self.last) = (id, now);
                let mut n = i.pointerInfo.historyCount.clamp(1, 512);
                let mut l = vec![i; n as usize];
                if GetPointerPenInfoHistory(id, &mut n, l.as_mut_ptr()) == 0 { return None; }
                l.truncate(n as usize);
                // the newest is the first
                self.l = l.iter().rev().map(|i| (i.pointerInfo.PerformanceCount, i.pressure, i.pointerInfo.ptPixelLocation.x, i.pointerInfo.ptPixelLocation.y)).collect();
            }
        }
        Some(())
    }
    /// Where on the screen the point is that comes next.
    #[cfg(windows)]
    fn peek(&self) -> Option<(i32, i32)> { self.l.front().map(|p| (p.2, p.3)) }
    #[cfg(windows)]
    fn next(&mut self, id: u64) -> Option<(Option<f64>, f32)> {
        use windows_sys::Win32::System::Performance::QueryPerformanceFrequency;
        self.load(id)?;
        // SAFETY: a plain number to be filled
        unsafe {
            let (t, press, ..) = self.l.pop_front()?;
            let mut hz = 0;
            QueryPerformanceFrequency(&mut hz);
            let gap = (self.before > 0 && t > self.before && hz > 0).then(|| (t - self.before) as f64 / hz as f64);
            self.before = t;
            Some((gap, (press as f32 / 1024.).min(1.)))
        }
    }
    #[cfg(target_os = "android")]
    fn next(&mut self, _: u64) -> Option<(Option<f64>, f32)> {
        let p = *winit::platform::android::PEN.lock().unwrap();
        let gap = (self.id == p.id && p.time > self.last).then(|| (p.time - self.last) as f64 / 1e9);
        (self.id, self.last) = (p.id, p.time);
        Some((gap, p.pressure.clamp(0., 1.)))
    }
    #[cfg(not(any(windows, target_os = "android")))]
    fn next(&mut self, _: u64) -> Option<(Option<f64>, f32)> { None }
}
/// Of a contact with the screen: is it a pen, is it its other end, and is its button held?
#[cfg(windows)]
fn pointer(id: u64) -> (bool, bool, bool) {
    use windows_sys::Win32::UI::Input::Pointer::{GetPointerPenInfo, GetPointerType, POINTER_PEN_INFO};
    unsafe {
        let mut k = 0;
        if GetPointerType(id as u32, &mut k) == 0 || k != 3 { return (false, false, false); }
        let mut i: POINTER_PEN_INFO = std::mem::zeroed();
        let f = if GetPointerPenInfo(id as u32, &mut i) != 0 { i.penFlags } else { 0 };
        // 1: the button at its side, 2 and 4: the other end
        (true, f & 6 != 0, f & 1 != 0)
    }
}
#[cfg(target_os = "android")]
fn pointer(_: u64) -> (bool, bool, bool) { let p = *winit::platform::android::PEN.lock().unwrap(); (p.pen, p.rub, p.button) }
#[cfg(not(any(windows, target_os = "android")))]
fn pointer(_: u64) -> (bool, bool, bool) { (false, false, false) }
fn title(p: &Path) -> String { format!("{} - Datspin PDF", p.file_name().unwrap_or_default().to_string_lossy()) }

impl ApplicationHandler for App {
    /// Android takes the window away when another program comes to the front, and may end this one then.
    #[cfg(target_os = "android")]
    fn suspended(&mut self, _: &ActiveEventLoop) {
        self.let_go();
        // it may never come back: what was written goes into the file now, where it is saved by itself
        self.close_pad();
        self.commit();
        self.auto_end();
        self.protect(true); self.write_down();
        self.surface = None;
    }
    fn resumed(&mut self, el: &ActiveEventLoop) {
        #[cfg(target_os = "android")]
        if let Some(w) = self.window.clone() {
            self.surface = softbuffer::Context::new(w.clone()).and_then(|c| softbuffer::Surface::new(&c, w.clone())).ok();
            self.film.wet = None;
            self.rubbed = None;
            self.wake();
            return;
        }
        if self.window.is_some() { return; }
        let mut a = Window::default_attributes().with_title(self.doc.as_ref().map_or("Datspin PDF".into(), |d| title(&d.path))).with_visible(false).with_maximized(self.kept.max).with_theme(tabs::frame_theme(self.kept.theme)).with_min_inner_size(LogicalSize::new(640., 420.));
        // the system's bar is ours: without this the window would be higher by it at each start
        #[cfg(windows)]
        let less = |h: u32| h.saturating_sub(frame::saved()).max(1);
        #[cfg(not(windows))]
        let less = |h: u32| h;
        a = match self.kept.size.map(|(w, h)| (w, less(h))) { Some((w, h)) => a.with_inner_size(PhysicalSize::new(w, h)), None => a.with_inner_size(LogicalSize::new(1280., 860.)) };
        // where it was, if that is on a screen still
        if let Some((x, y)) = self.kept.at.filter(|&(x, y)| el.available_monitors().any(|m| { let (p, z) = (m.position(), m.size()); x + 60 > p.x && x + 60 < p.x + z.width as i32 && y + 10 > p.y && y + 40 < p.y + z.height as i32 })) { a = a.with_position(PhysicalPosition::new(x, y)); }
        let w = Rc::new(el.create_window(a).expect("a window"));
        #[cfg(windows)]
        {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let want = self.kept.size.unwrap_or(((1280. * w.scale_factor()) as u32, (860. * w.scale_factor()) as u32));
            if let Ok(RawWindowHandle::Win32(h)) = w.window_handle().map(|h| h.as_raw()) { let p = self.proxy.clone(); frame::begin(h.hwnd.get() as _, (want.0 as i32, want.1 as i32), move || if let Some(p) = p.get() { let _ = p.send_event(()); }); }
        }
        let z = w.inner_size();
        self.size = (z.width.into(), z.height.into());
        self.measure(&w);
        self.surface = softbuffer::Context::new(w.clone()).and_then(|c| softbuffer::Surface::new(&c, w.clone())).ok();
        self.window = Some(w.clone());
        self.dress_up();
        self.times[0] = Some(self.began.elapsed().as_secs_f64() * 1000.);
        self.arrange();
        // one picture, whole, from the start: the page has a moment to come (it is being drawn since the program began)
        let until = Instant::now() + Duration::from_millis(60);
        while self.ask.is_none() && self.doc.as_ref().is_some_and(|d| d.sheets.is_empty() || !self.on_screen().all(|i| d.pics.contains_key(&i))) {
            self.ask();
            match self.news.recv_timeout(until.saturating_duration_since(Instant::now())) { Ok(n) => self.hear(n), Err(_) => break }
        }
        self.paint();
        w.set_visible(true);
        self.shown = true;
        self.paint();
        // after the page: reading the icons takes 20 ms
        #[cfg(windows)]
        {
            use winit::platform::windows::{IconExtWindows, WindowExtWindows};
            let i = winit::window::Icon::from_resource(1, None).ok();
            w.set_window_icon(i.clone());
            w.set_taskbar_icon(i);
        }
    }
    fn user_event(&mut self, _: &ActiveEventLoop, (): ()) {
        #[cfg(target_os = "android")]
        {
            for p in droid::come() { self.open(p); }
            for t in droid::typed() {
                match t {
                    droid::Typed::Words(t) => { self.ime(Ime::Commit(t)); self.uncover = true; }
                    droid::Typed::Open(t) => self.ime(Ime::Preedit(t, None)),
                    droid::Typed::Gone(n) => for _ in 0..n { self.key(&Key::Named(NamedKey::Backspace), None); },
                    droid::Typed::Covered(h) if f64::from(h) == self.covered => {}
                    droid::Typed::Covered(h) => { self.covered = f64::from(h); self.uncover = h > 0; self.hold(); self.wake(); }
                    droid::Typed::Page(p) => { if self.e.is_some() { self.add_pdf(&p); self.wake(); } }
                    droid::Typed::Seal(p) => { let r = std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| seals::Seal::read(&b)); self.seal_new(r); }
                    droid::Typed::Refused(p) => self.auto_refused(&p),
                    droid::Typed::Enter => self.key(&Key::Named(NamedKey::Enter), None),
                }
            }
        }
        // the pointer went to one of the window's buttons, or from them: it is on nothing of ours
        #[cfg(windows)]
        if frame::news() { if frame::over().is_some() && self.drag == Drag::None { self.mouse = (-1., -1.); self.hover.0 = None; } self.wake(); }
        while let Ok(n) = self.news.try_recv() { self.hear(n); }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        while let Ok(n) = self.news.try_recv() { self.hear(n); }
        #[cfg(target_os = "macos")]
        if mac::quit() { self.close(); }
        self.take_given();
        self.shelf_come();
        self.ocr_come();
        self.scan_come();
        // neither files nor records while the pen is down: a slow disk would be felt
        let inking = self.inking().is_some();
        let bare = self.ringed() || self.rubbing().is_some();
        if bare != self.bare { self.bare = bare; if let Some(w) = &self.window { w.set_cursor_visible(!bare); } }
        if !inking { self.auto_save(false); self.protect(false); }
        if self.quit { self.keeper_ends(); el.exit(); return; }
        let (coming, peek) = (self.form_come() | self.paper_come(), [self.peek_come(), self.hold_word(), self.told_goes(), self.bubble_held()].into_iter().flatten().min());
        if self.memo && self.read_all() { self.memo_done(); }
        if self.beside && self.read_all() { self.beside_done(); }
        if !inking && self.watched.elapsed() >= Duration::from_secs(1) { self.watch(); }
        if self.blacking.is_some() { self.black_done(); }
        self.show_window(el);
        if let Some(t) = self.rule() { el.set_control_flow(ControlFlow::WaitUntil(t)); if !test::on() { return; } }
        if let Some(t) = self.lifted.filter(|_| !inking) { if t.elapsed() >= LIFTED { self.sketch_keep(false); self.lifted = None; self.wake(); self.at_rest = true; } }
        let ready = !inking && self.lifted.is_none() && (self.draws() || self.sketching()) && self.p.is_none() && self.drawn.is_some();
        if ready && self.drawn.is_some_and(|t| t.elapsed() >= CALM) { self.prepare = true; if let Some(w) = &self.window { w.request_redraw(); } }
        let tick = self.show_tick();
        if test::go(self, el) { el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(5))); return; }
        if self.pull_tiles() { el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(12))); return; }
        // while words are dragged beyond the edge the pages move
        if let Drag::Words(_) = self.drag {
            let ((_, top, _, h), y) = (self.view(), self.mouse.1);
            let by = (y - top - 20. * self.s).min(0.) + (y - top - h + 20. * self.s).max(0.);
            if by != 0. { self.y += by * 0.25; self.hold(); let (x, y) = self.mouse; self.moved(x, y); el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(12))); return; }
        }
        if self.doc.is_some() {
            let mut next = self.watched + Duration::from_secs(1);
            if let Some(t) = peek { next = next.min(t); }
            if let Some(t) = self.auto_next().filter(|_| !inking) { next = next.min(t.max(Instant::now() + Duration::from_millis(15))); }
            if let Some(t) = self.lifted.filter(|_| !inking) { next = next.min(t + LIFTED); }
            if let Some(t) = self.drawn.filter(|_| ready && !self.prepare) { next = next.min(t + CALM); }
            if inking { next = next.max(Instant::now() + Duration::from_millis(100)); }
            if self.keeper.rests() { next = next.min(Instant::now() + Duration::from_millis(750)); }
            if self.blacking.is_some() { next = next.min(Instant::now() + Duration::from_millis(40)); }
            if coming { next = next.min(Instant::now() + Duration::from_millis(15)); }
            if self.hover.0.is_some_and(|b| self.told(b).is_some()) { let t = self.hover.1 + REST; if t > Instant::now() { next = next.min(t); } else if t + Duration::from_millis(60) > Instant::now() { self.wake(); } }
            el.set_control_flow(ControlFlow::WaitUntil(tick.map_or(next, |t| t.min(next))));
        } else {
            let l = [peek, self.shelf_next().filter(|_| !inking), self.lifted.filter(|_| !inking).map(|t| t + LIFTED), self.drawn.filter(|_| ready && !self.prepare).map(|t| t + CALM)];
            el.set_control_flow(l.into_iter().flatten().min().map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
        }
    }
    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, e: WindowEvent) {
        if self.is_audience(id) { self.audience_event(e); return; }
        if self.window.as_ref().is_none_or(|w| w.id() != id) { return; }            // the audience's, gone a moment ago
        match e {
            WindowEvent::CloseRequested => { self.close(); if self.quit { self.keeper_ends(); el.exit(); } }
            WindowEvent::Touch(t) => self.touch(&t),
            WindowEvent::RedrawRequested => self.paint(),
            WindowEvent::Resized(z) => {
                if z.width == 0 || z.height == 0 || (z.width.into(), z.height.into()) == self.size { return; }
                let p = self.here();
                self.size = (z.width.into(), z.height.into());
                self.arrange();
                if self.y > 0. { self.go(&p); }
                self.wake();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => { let _ = scale_factor; self.fit_screen(); }
            // onto another screen, perhaps
            WindowEvent::Moved(_) => self.fit_screen(),
            #[cfg(windows)]
            WindowEvent::Focused(_) => self.wake(),
            WindowEvent::ThemeChanged(t) => { if self.kept.theme == 0 { self.dark = t == Theme::Dark; } self.wake(); }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::CursorMoved { position: p, .. } => self.moved(p.x, p.y),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => { let (x, y) = self.mouse; if y > self.view().1 && self.button_at(x, y).is_none() { self.mouse_takes(); } self.press_quiet(); }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => self.let_go(),
            // the button of a pen that hovers comes as the right one of a mouse
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } => self.press_right(),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Middle, .. } => { if let Some(Do::Tab(i) | Do::ShutTab(i)) = self.button_at(self.mouse.0, self.mouse.1) { self.close_tab(i); } }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Back, .. } => self.travel(true),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Forward, .. } => self.travel(false),
            WindowEvent::MouseWheel { delta, .. } => match delta { MouseScrollDelta::LineDelta(_, y) => self.roll(y.into(), (0., 0.)), MouseScrollDelta::PixelDelta(p) => self.roll(0., (p.x, p.y)) },
            // two fingers on a Mac's trackpad
            WindowEvent::PinchGesture { delta, .. } if delta.is_finite() && self.doc.is_some() && self.p.is_none() && self.e.is_none() => self.set_zoom(Zoom::At(self.zoomed() * (1. + delta).max(0.2)), Some(self.mouse)),
            WindowEvent::KeyboardInput { event: k, .. } if k.state == ElementState::Pressed => self.key(&k.logical_key, k.text.as_deref()),
            WindowEvent::Ime(i) => self.ime(i),
            WindowEvent::DroppedFile(p) if self.e.is_some() => self.add_pdf(&p),
            WindowEvent::DroppedFile(p) if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) => self.open(p),
            _ => {}
        }
    }
}

/// The page that says whether there is a newer version. The program itself asks nobody: the browser opens a page that is the same for
/// all, and the version stands behind the #, which a browser keeps to itself.
fn news_at() -> String {
    let store = cfg!(windows) && std::env::current_exe().is_ok_and(|p| p.components().any(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps")));
    format!("https://yoshida-kd.github.io/datspin-pdf/update.html#{}-{}-{}", env!("CARGO_PKG_VERSION"), if store { "store" } else { std::env::consts::OS }, if lang::english() { "en" } else { "ja" })
}
/// A file of the program's bundle: Datspin PDF.app/Contents/...
#[cfg(target_os = "macos")]
fn of_bundle(d: &str, n: &str) -> Option<PathBuf> { Some(std::env::current_exe().ok()?.canonicalize().ok()?.parent()?.parent()?.join(d).join(n)).filter(|p| p.is_file()) }
fn library() -> PathBuf {
    let n = if cfg!(windows) { "pdfium.dll" } else if cfg!(target_os = "macos") { "libpdfium.dylib" } else { "libpdfium.so" };
    #[cfg(target_os = "android")]
    return n.into();                                                                 // the system finds it in the package
    #[allow(unreachable_code)]
    let beside = std::env::current_exe().unwrap_or_default().with_file_name(n);
    #[cfg(target_os = "macos")]
    let beside = of_bundle("Frameworks", n).unwrap_or(beside);
    std::env::var_os("DATSPIN_PDFIUM").map_or(beside, PathBuf::from)                // the variable: for trying it from the build folder
}

/// The settings. Those that cannot be read (of a newer version perhaps, or broken) are laid aside before they are written over.
fn kept_from(p: &Path) -> Option<Kept> {
    let b = std::fs::read(p).ok()?;
    let k = serde_json::from_slice(&b).ok();
    if k.is_none() && !b.is_empty() { let _ = std::fs::write(p.with_extension("json.old"), &b); }
    k
}
/// Where Android begins: there are no arguments, and the program's own folder is told by the system.
#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    if let Some(d) = app.internal_data_path() { std::env::set_var("XDG_CONFIG_HOME", &d); std::env::set_var("TMPDIR", &d); }
    std::env::set_var("DATSPIN_ALONE", "1");                                         // no helpers: a program cannot be started there
    std::env::set_var("DATSPIN_LANG", app.config().language().unwrap_or_default());
    let _ = ANDROID.set(app);
    let _ = winit::platform::android::KEYBOARD.set(droid::keyboard);
    main();
}
#[cfg(target_os = "android")]
static ANDROID: std::sync::OnceLock<winit::platform::android::activity::AndroidApp> = std::sync::OnceLock::new();

fn main() {
    if std::env::args_os().nth(1).is_some_and(|a| a == "--draw") { crew::work(); return; }
    let began = Instant::now();
    let (file, page) = zotero::started(std::env::args_os().skip(1), Path::is_file);
    let file = file.map(|p| std::path::absolute(&p).unwrap_or(p));
    if file.as_ref().is_some_and(|p| one::give(p, page)) { return; }
    moves_in();
    let kept: Kept = kept_file().and_then(|p| kept_from(&p)).unwrap_or_default();
    lang::set(kept.lang);
    // the file is read and its page drawn from the first moment, while the system makes the event loop and the window (8 ms and
    // more); what is told before there is a proxy waits in the channel, which is looked into before the first picture
    let (tell, news) = channel();
    let proxy: std::sync::Arc<std::sync::OnceLock<EventLoopProxy<()>>> = Default::default();
    let engine = Engine::start(library(), tell, { let p = proxy.clone(); move || if let Some(p) = p.get() { let _ = p.send_event(()); } });
    let s = if kept.scale > 0. { kept.scale } else { 1. };
    let dpi = if kept.dpi > 0. { kept.dpi } else { s };
    let size = kept.size.map_or((1280. * s, 860. * s), |(w, h)| (w.into(), h.into()));
    let mut app = App {
        began, window: None, surface: None, engine, news, gen: 0, asked: began, words: Words::new(lang::english(), marking::NOTO), kept, doc: None, place: None, said: (String::new(), began), bare: false, bubble: None, message: String::new(), size, s, dpi, dark: false,
        zoom: Zoom::Auto, y: 0., x: 0., to: None, then: began, wheel: (None, 0., 0.), mouse: (-1., -1.), mods: ModifiersState::empty(), drag: Drag::None, clicks: (None, (0., 0.), 0), marked: None,
        shelf: shelf::Shelf::default(), find: Find::default(), ask: None, side: None, side_y: 0., back: vec![], forth: vec![], watched: began, on: None, followed: usize::MAX, tried: None, word: None, stirred: None, info: false, buttons: vec![], times: [None; 4], script: test::Script::read(), shown: false, given: false, row: false, tabs: vec![tabs::Tab::default()], tab: 0, lay: tabs::Lay::default(), looking: false, busy: None, blacking: None, seals: Default::default(), snap: None, solid: false, stage: None, keeper: Default::default(), blank: (0., 0.), late: 0, agreed: Default::default(), able: Default::default(), gift: channel(), serving: false, serves: None, proxy: proxy.clone(), papers: Default::default(), asking: None, memo: false, beside: false, calm: Default::default(), hush: Default::default(), lifted: None, drawn: None, prepare: false, at_rest: false, auto: None, key: None, long: None, reading: None, making: None, over: vec![], folded: vec![], extra: false, m: marking::Marking::new(), e: None, p: None, printing: None, press: None, pen: false, pens: false, frame: vec![], #[cfg(target_os = "macos")] last: vec![], film: Default::default(), rubbed: None, peek: None, covered: 0., uncover: false, gap: None, strokes: Strokes::default(), hover: (None, began), ticked: began, after: None, next: None, quit: false, fingers: vec![], tap: None, held: began, quick: None, trail: Default::default(), fling: None,
    };
    if let Some(p) = file { app.given = true; app.open_at(p, page); }
    let mut el = EventLoop::with_user_event();
    #[cfg(target_os = "android")]
    { use winit::platform::android::EventLoopBuilderExtAndroid; el.with_android_app(ANDROID.get().expect("Android's side").clone()); }
    let el: EventLoop<()> = el.build().expect("an event loop");
    let _ = proxy.set(el.create_proxy());
    #[cfg(target_os = "android")]
    { let p = el.create_proxy(); droid::on_come(move || { let _ = p.send_event(()); }); }
    #[cfg(target_os = "macos")]
    { let p = el.create_proxy(); mac::begin(app.gift.0.clone(), move || { let _ = p.send_event(()); }); }
    el.run_app(&mut app).expect("the event loop");
}
#[cfg(test)]
mod sizes {
    use super::*;
    #[test]
    fn our_parts_go_with_the_screen_and_pages_do_not() {
        let l = [(1366., 768.), (1920., 1080.), (2560., 1440.), (3840., 2160.)].map(|z| parts(z, 0));
        assert_eq!(l, [0.9, 1., 1.15, 1.3]);
        assert_eq!([1, 2, 3, 9].map(|n| parts((1920., 1080.), n)), [0.85, 1., 1.25, 1.25]);
        assert_eq!(fit((600., 800.), Zoom::At(1.), 2000., 1000., (1., 1.)), fit((600., 800.), Zoom::At(1.), 2000., 1000., (1.3, 1.)));
    }
}
