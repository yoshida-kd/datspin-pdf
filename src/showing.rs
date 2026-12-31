//! Presenting: the presenter's page (this slide, the next, the notes, the time) in the window, and the slides alone in
//! another one, full screen, on the other screen when there is one. Slides are drawn ahead: a turn only copies a picture.
use super::*;
use crate::area::{lines as broken, Area};
use crate::marking::Tool;
use crate::notes::{self, Look, Notes};
use winit::window::Fullscreen;

const SIDE: f64 = 0.36;               // of the width: the next slide and the notes
const FOOT: f64 = 46.;
struct Audience { window: Rc<Window>, surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>, size: (i32, i32), shown: Option<usize>, moved: Option<Instant>, at: (f64, f64),
    /// it covers the presenter's page: the pointer brings a row of buttons
    one: bool, buttons: Vec<(Rect, Do)>, film: crate::marking::Film, rubbed: Option<(Rect, Rect)> }
pub struct Show {
    pub page: usize, groups: Vec<Vec<usize>>, of: Vec<usize>, notes: Notes, stamp: Option<(std::time::SystemTime, u64)>, note_y: f64, note_tall: f64, trouble: bool,
    cover: Option<u32>, laser: bool, dot: Option<(f64, f64)>, digits: String, run: Option<Instant>, spent: Duration,
    /// a window for the audience is wanted (made in the event loop, which alone can)
    wanted: bool, audience: Option<Audience>, awake: Option<Awake>,
    /// by page and size; the document's opening they are of
    pub pics: HashMap<(usize, usize, usize), (u64, Pic)>, grid: bool, grid_y: f64, turned: Option<Instant>, pub turns: Vec<f64>, asked: Option<Instant>,
    /// drawing on the slides; a part of the slide shown larger: its middle, how much; the note being written
    draw: bool, lens: Option<(f64, f64, f64)>, pub writing: Option<Area>, rows: Vec<(usize, usize)>,
}
impl Show {
    fn new(page: usize) -> Show {
        Show { page, groups: vec![], of: vec![], notes: Notes::default(), stamp: None, note_y: 0., note_tall: 0., trouble: false, cover: None, laser: false, dot: None, digits: String::new(), run: None, spent: Duration::ZERO, wanted: false, audience: None, awake: None,
            pics: HashMap::new(), grid: false, grid_y: 0., turned: None, turns: vec![], asked: None, draw: false, lens: None, writing: None, rows: vec![] }
    }
    fn time(&self) -> Duration { self.spent + self.run.map_or(Duration::ZERO, |r| r.elapsed()) }
    fn slides(&self) -> usize { self.groups.len() }
}

/// While it lives the screen is not turned off. Without it (no such service) the show runs all the same.
struct Awake { #[cfg(not(windows))] child: Option<std::process::Child> }
#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" { fn SetThreadExecutionState(flags: u32) -> u32; }
impl Awake {
    #[cfg(windows)]
    fn new() -> Awake { unsafe { SetThreadExecutionState(0x8000_0003); } Awake {} }            // continuous, display and system
    #[cfg(not(windows))]
    fn new() -> Awake {
        let run = |p: &str, a: &[&str]| std::process::Command::new(p).args(a).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().ok();
        if test::on() { return Awake { child: None }; }
        #[cfg(target_os = "macos")]
        return Awake { child: run("caffeinate", &["-di"]) };
        #[cfg(not(target_os = "macos"))]
        Awake { child: run("gnome-session-inhibit", &["--inhibit", "idle:suspend", "--reason", "Slideshow", "--inhibit-only"]).or_else(|| run("systemd-inhibit", &["--what=idle:sleep", "--who=Datspin PDF", "--why=Slideshow", "sleep", "infinity"])) }
    }
}
impl Drop for Awake {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe { SetThreadExecutionState(0x8000_0000); }
        #[cfg(not(windows))]
        if let Some(mut c) = self.child.take() { let _ = c.kill(); let _ = c.wait(); }
    }
}
/// The place of a page in a box, whole, in the middle.
fn inside((w, h): (f32, f32), b: Rect) -> Rect {
    let k = (f64::from(b.w) / f64::from(w)).min(f64::from(b.h) / f64::from(h));
    let (pw, ph) = (((f64::from(w) * k).round() as i32).max(1), ((f64::from(h) * k).round() as i32).max(1));
    Rect::new(b.x + (b.w - pw) / 2, b.y + (b.h - ph) / 2, pw, ph)
}
fn clock(d: Duration) -> String { let s = d.as_secs(); if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }
/// The hour and minute here.
fn now() -> String {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" { fn GetLocalTime(t: *mut [u16; 8]); }
        let mut t = [0u16; 8];
        unsafe { GetLocalTime(&mut t); }
        format!("{}:{:02}", t[4], t[5])
    }
    #[cfg(not(windows))]
    {
        extern "C" { fn time(t: *mut i64) -> i64; fn localtime_r(t: *const i64, out: *mut [i64; 8]) -> *mut c_void; }
        use std::ffi::c_void;
        let mut out = [0i64; 8];                                       // struct tm: seconds, minutes, hours are its first ints
        let t = unsafe { time(std::ptr::null_mut()) };
        unsafe { localtime_r(&t, &mut out); }
        format!("{}:{:02}", (out[1] & 0xffff_ffff) as i32, (out[0] >> 32) as i32)
    }
}

impl App {
    pub fn show_mode(&mut self, on: bool) -> bool {
        if on == self.p.is_some() { return true; }
        if !on {
            self.end_note();
            self.drawing_on(false);
            self.stage = None;
            let p = self.p.take().unwrap();
            drop(p.audience);
            self.arrange();
            if let Some(r) = self.doc.as_ref().and_then(|d| d.sheets.get(p.page)).copied() { self.y = r.0 - GAP * self.s; }
            self.hold();
            self.wake();
            return true;
        }
        if self.doc.as_ref().is_none_or(|d| d.sizes.is_empty()) { return false; }
        self.commit();
        let page = self.here().page;
        if self.e.is_some() && !self.edit_mode(false) { return false; }
        if self.m.on { self.marking(false); }
        self.shut();
        self.p = Some(Show::new(page));
        self.show_anew();
        self.wake();
        true
    }
    /// The document was read (again), or its pages' names have come.
    pub fn show_anew(&mut self) {
        let (Some(p), Some(d)) = (&mut self.p, &self.doc) else { return };
        // pages that build up one slide (Beamer, Typst) carry the same name: they count as one
        p.groups.clear();
        p.of.clear();
        for i in 0..d.sizes.len() {
            let name = |i: usize| d.names.get(i).filter(|n| !n.is_empty());
            if i > 0 && name(i).is_some() && name(i) == name(i - 1) { p.groups.last_mut().unwrap().push(i); } else { p.groups.push(vec![i]); }
            p.of.push(p.groups.len() - 1);
        }
        p.page = p.page.min(d.sizes.len().saturating_sub(1));
        self.read_notes();
    }
    pub fn read_notes(&mut self) {
        let (Some(p), Some(d)) = (&mut self.p, &self.doc) else { return };
        let f = d.path.with_extension("pdfpc");
        let now = stamp(&f).filter(|s| s.1 <= 8 << 20);
        if now == p.stamp && now.is_some() { return; }
        p.stamp = now;
        let n = now.and_then(|_| std::fs::read(&f).ok()).map(|b| notes::read(&String::from_utf8_lossy(&b)));
        p.trouble = matches!(n, Some(None));
        p.notes = n.flatten().unwrap_or_default();
        self.wake_all();
    }
    pub fn wake_show(&self) { self.wake_all(); }
    fn wake_all(&self) { self.wake(); if let Some(a) = self.p.as_ref().and_then(|p| p.audience.as_ref()) { a.window.request_redraw(); } }
    fn turn_to(&mut self, page: isize) {
        self.end_note();
        let n = self.doc.as_ref().map_or(0, |d| d.sizes.len());
        let Some(p) = &mut self.p else { return };
        if n == 0 { return; }
        let to = page.clamp(0, n as isize - 1) as usize;
        p.cover = None;
        if to != p.page { p.lens = None; }
        if to != p.page { (p.page, p.note_y, p.asked) = (to, 0., p.audience.is_some().then(Instant::now)); }
        self.wake_all();
    }
    pub fn act_show(&mut self, what: Do) {
        match what {
            Do::Present => { let on = self.p.is_none(); if on && self.e.as_ref().is_some_and(editing::Editing::dirty) { self.next = Some(Next::Present(false)); self.ask = Some((Ask::Leave, Field::default())); self.wake(); return; } self.show_mode(on); return; }
            Do::Start => {
                if self.e.as_ref().is_some_and(editing::Editing::dirty) { self.next = Some(Next::Present(true)); self.ask = Some((Ask::Leave, Field::default())); self.wake(); return; }
                if self.show_mode(true) { if let Some(p) = &mut self.p { if p.audience.is_none() { p.wanted = true; } } }
                return;
            }
            _ => {}
        }
        let Some(p) = &mut self.p else { return };
        let page = p.page as isize;
        match what {
            Do::EndShow => self.end_show(),
            Do::Laser => { let on = !p.laser; if on { self.drawing_on(false); } if let Some(p) = &mut self.p { (p.laser, p.dot) = (on, None); if on { p.lens = None; } } }
            Do::Black => p.cover = if p.cover == Some(0) { None } else { Some(0) },
            Do::White => p.cover = if p.cover == Some(0xffffff) { None } else { Some(0xffffff) },
            Do::Overview => { p.grid = !p.grid; if p.grid { self.grid_to(); } }
            Do::Prev => self.turn_to(page - 1),
            Do::Fwd => self.turn_to(page + 1),
            Do::Pause => match p.run.take() { Some(r) => p.spent += r.elapsed(), None => p.run = Some(Instant::now()) },
            Do::Zero => { p.spent = Duration::ZERO; if p.run.is_some() { p.run = Some(Instant::now()); } }
            Do::NoteBig => self.kept.note = (self.note_size() + 2.).min(60.),
            Do::NoteSmall => self.kept.note = (self.note_size() - 2.).max(12.),
            Do::Slide(i) => { p.grid = false; if let Some(g) = p.groups.get(i) { let to = g[0] as isize; self.turn_to(to); } }
            Do::Draw => { let on = !p.draw; self.drawing_on(on); }
            Do::Wipe => { let i = p.page; self.wipe(i); }
            Do::Lens => { p.lens = if p.lens.is_some() { None } else { p.laser = false; Some((0.5, 0.5, 2.)) }; if p.lens.is_some() && p.draw { self.drawing_on(false); } }
            Do::Longer | Do::Shorter => { let m = self.kept.minutes; self.kept.minutes = if what == Do::Longer { if m < 5 { m + 1 } else { m + 5 - m % 5 } } else if m <= 5 { m.saturating_sub(1) } else { m - 1 - (m - 1) % 5 }.min(300); }
            Do::NoteEdit => {
                if p.writing.is_some() { self.end_note(); } else {
                    let i = p.page;
                    p.writing = Some(Area::of(p.notes.of.get(&i).map_or("", String::as_str)));
                    p.note_y = 0.;
                    self.field();
                }
            }
            Do::SlideNow => if p.lens.is_none() && !p.laser { self.turn_to(page + 1) },
            _ => {}
        }
        self.wake_all();
    }
    /// Is the pen on the slides?
    /// This slide is shown as it is: not magnified, covered or among the others.
    pub fn slide_plain(&self, page: usize) -> bool { self.p.as_ref().is_some_and(|p| p.page == page && p.lens.is_none() && p.cover.is_none() && !p.grid) }
    pub fn drawing(&self) -> bool { self.p.as_ref().is_some_and(|p| p.draw) }
    /// The pen's tools are those of the page view; what they draw are marks as any others, saved or not afterwards.
    fn drawing_on(&mut self, on: bool) {
        if on && (self.m.locked || self.lay.spin != 0) { self.message = tr("この PDF には書き込めません（保護されているか、表示を回転しています）。").into(); self.wake(); return; }
        let Some(p) = &mut self.p else { return };
        if p.draw == on { return; }
        p.draw = on;
        if on { (p.laser, p.lens, p.dot) = (false, None, None); }
        self.commit();
        self.m.on = on;
        if let Some(a) = self.p.as_ref().and_then(|p| p.audience.as_ref()) { a.window.set_cursor(if on { CursorIcon::Crosshair } else { CursorIcon::Default }); a.window.set_cursor_visible(on || a.moved.is_some()); }
        self.take(if on { Tool::Pen } else { Tool::Select });
    }
    /// The page on the presenter's page.
    /// The slide the pointer is on: the audience's, or the one on the presenter's page.
    pub fn slide_box(&self, i: usize) -> Rect { let b = self.stage.map_or_else(|| self.boxes()[0], |z| Rect::new(0, 0, z.0, z.1)); self.doc.as_ref().and_then(|d| d.sizes.get(i)).map_or(b, |z| inside(*z, b)) }
    /// The note goes into the .pdfpc file.
    pub fn end_note(&mut self) {
        let Some(p) = &mut self.p else { return };
        let Some(a) = p.writing.take() else { return };
        let (page, s) = (p.page, a.string().trim_end().to_string());
        let same = p.notes.of.get(&page).map_or("", String::as_str) == s;
        self.m.caret = None;
        self.field();
        self.wake();
        if same { return; }
        let Some(f) = self.doc.as_ref().map(|d| d.path.with_extension("pdfpc")) else { return };
        let old = std::fs::read(&f).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
        let r = notes::with(old.as_deref(), page, &s).ok_or_else(|| tr("メモのファイルの形がわかりません").to_string()).and_then(|t| marking::replace(&f, t.as_bytes()).map_err(|e| e.to_string()));
        if let Err(e) = r { self.message = say!("メモを保存できませんでした: {e}", "Could not save the notes: {e}"); }
        self.read_notes();
    }
    fn note_size(&self) -> f64 { if self.kept.note > 0. { self.kept.note } else { 20. } }
    fn end_show(&mut self) {
        let Some(p) = &mut self.p else { return };
        if p.audience.take().is_none() { return; }
        self.stage = None;
        p.awake = None;
        p.cover = None;
        if let Some(r) = p.run.take() { p.spent += r.elapsed(); }
        if let Some(w) = &self.window { w.focus_window(); }
        self.wake();
    }
    /// true: the key was for the show
    pub fn key_show(&mut self, key: &Key, text: Option<&str>) -> bool {
        if self.p.as_ref().is_some_and(|p| p.writing.is_some()) {
            if *key == Key::Named(NamedKey::Escape) { self.end_note(); return true; }
            let rows = self.p.as_ref().map(|p| p.rows.clone()).unwrap_or_default();
            if let Some(a) = self.area() { a.key(key, text, &rows); }
            self.wake();
            return true;
        }
        if *key == Key::Named(NamedKey::F5) { self.act_show(Do::Start); return true; }
        let last = self.doc.as_ref().map_or(0, |d| d.sizes.len()) as isize;
        let Some(p) = &mut self.p else { return false };
        let page = p.page as isize;
        if let Key::Character(c) = key { if c.len() == 1 && c.as_bytes()[0].is_ascii_digit() { p.digits.push_str(c); if p.digits.len() > 4 { p.digits.remove(0); } self.wake(); return true; } }
        let digits = std::mem::take(&mut p.digits);
        match key {
            Key::Named(NamedKey::Enter) if !digits.is_empty() => { if let Some(i) = digits.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).filter(|i| *i < p.slides()) { self.act_show(Do::Slide(i)); } }
            Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown | NamedKey::PageDown | NamedKey::Space | NamedKey::Enter) => self.turn_to(page + 1),
            Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp | NamedKey::PageUp | NamedKey::Backspace) => self.turn_to(page - 1),
            Key::Named(NamedKey::Home) => self.turn_to(0),
            Key::Named(NamedKey::End) => self.turn_to(last - 1),
            Key::Named(NamedKey::Escape) => { if p.grid { p.grid = false; } else if p.lens.is_some() { p.lens = None; } else if p.draw { self.drawing_on(false); } else if p.audience.is_some() { self.end_show(); } else { self.show_mode(false); } }
            Key::Character(c) => match c.to_lowercase().as_str() {
                "n" => self.turn_to(page + 1),
                "p" => self.turn_to(page - 1),
                " " => self.turn_to(page + 1),
                "b" | "." => self.act_show(Do::Black),
                "w" | "," => self.act_show(Do::White),
                "g" => self.act_show(Do::Overview),
                "l" => self.act_show(Do::Laser),
                "d" => self.act_show(Do::Draw),
                "z" => self.act_show(Do::Lens),
                "e" if p.draw => { let t = if self.tool() == Tool::Eraser { Tool::Pen } else { Tool::Eraser }; self.take(t); }
                "x" if p.draw => self.act_show(Do::Wipe),
                _ => {}
            },
            _ => {}
        }
        self.wake_all();
        true
    }

    // ---- the audience's window
    pub fn show_window(&mut self, el: &ActiveEventLoop) {
        if !self.p.as_mut().is_some_and(|p| std::mem::take(&mut p.wanted)) { return; }
        let Some(main) = self.window.clone() else { return };
        let here = main.current_monitor().map(|m| m.position());
        let other = el.available_monitors().find(|m| Some(m.position()) != here);
        let one = other.is_none();
        let at = other.or_else(|| main.current_monitor());
        let mut a = Window::default_attributes().with_title("Datspin PDF").with_fullscreen(Some(Fullscreen::Borderless(at.clone())));
        if let Some(m) = &at { a = a.with_position(m.position()); }
        // a virtual screen has nobody who makes it as large as the screen
        if crate::test::on() { a = a.with_inner_size(PhysicalSize::new(self.size.0, self.size.1)); }
        let w = match el.create_window(a) { Ok(w) => Rc::new(w), Err(e) => { self.message = say!("スライドショーを始められませんでした: {e}", "Could not start the slideshow: {e}"); self.wake(); return; } };
        let z = w.inner_size();
        let surface = softbuffer::Context::new(w.clone()).and_then(|c| softbuffer::Surface::new(&c, w.clone())).ok();
        w.set_cursor_visible(false);
        // with one screen it covers the presenter's page and has the keyboard
        if one { w.focus_window(); } else { main.focus_window(); }
        let Some(p) = &mut self.p else { return };
        p.audience = Some(Audience { window: w, surface, size: (z.width as i32, z.height as i32), shown: None, moved: None, at: (0., 0.), one, buttons: vec![], film: Default::default(), rubbed: None });
        p.awake = Some(Awake::new());
        (p.run, p.spent) = (Some(Instant::now()), Duration::ZERO);
        self.wake_all();
    }
    pub fn is_audience(&self, id: WindowId) -> bool { self.p.as_ref().and_then(|p| p.audience.as_ref()).is_some_and(|a| a.window.id() == id) }
    pub fn audience_event(&mut self, e: WindowEvent) {
        match e {
            WindowEvent::RedrawRequested => { self.paint_audience(); return; }
            WindowEvent::CloseRequested => { self.end_show(); return; }
            WindowEvent::ModifiersChanged(m) => { self.mods = m.state(); return; }
            WindowEvent::KeyboardInput { event: k, .. } if k.state == ElementState::Pressed && !self.mods.control_key() && !self.mods.super_key() && !self.mods.alt_key() => { self.key_show(&k.logical_key, k.text.as_deref()); return; }
            _ => {}
        }
        let Some(p) = &mut self.p else { return };
        let page = p.page as isize;
        let quick = p.turned.is_some_and(|t| t.elapsed() < Duration::from_millis(250));
        let Some(a) = &mut p.audience else { return };
        match e {
            WindowEvent::Resized(z) => { a.size = (z.width as i32, z.height as i32); a.window.request_redraw(); self.wake(); }
            WindowEvent::CursorMoved { position: q, .. } => self.stage_move(q.x, q.y),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => self.stage_press(),
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => self.stage_release(),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Forward, .. } => self.turn_to(page + 1),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right | MouseButton::Back, .. } => self.turn_to(page - 1),
            WindowEvent::Touch(t) => self.stage_touch(&t),
            WindowEvent::MouseWheel { delta, .. } if !quick => {
                let y = match delta { MouseScrollDelta::LineDelta(_, y) => f64::from(y) * 100., MouseScrollDelta::PixelDelta(q) => q.y };
                if y.abs() >= 10. { p.turned = Some(Instant::now()); self.turn_to(if y < 0. { page + 1 } else { page - 1 }); }
            }
            _ => {}
        }
    }
    fn stage(&mut self, x: f64, y: f64) {
        let Some(a) = self.p.as_mut().and_then(|p| p.audience.as_mut()) else { return };
        a.at = (x, y);
        (self.stage, self.mouse) = (Some(a.size), (x, y));
    }
    pub fn stage_move(&mut self, x: f64, y: f64) {
        let Some(p) = &mut self.p else { return };
        let (draw, laser, page) = (p.draw, p.laser, p.page);
        let Some(a) = &mut p.audience else { return };
        // a window that has just come up is told where the pointer is: that is no movement
        if (a.at.0 - x).hypot(a.at.1 - y) > 2. {
            if a.at != (0., 0.) { a.moved = Some(Instant::now()); a.window.set_cursor_visible(!laser); }
            if a.one { a.window.request_redraw(); }
        }
        self.stage(x, y);
        if draw { if self.move_mark(x, y) || self.rubs() { self.wake_all(); } return; }
        let r = self.slide_box(page);
        let at = r.part(x, y);
        let Some(p) = &mut self.p else { return };
        if let Some(l) = p.lens.as_mut() { (l.0, l.1) = (at.0.clamp(0., 1.), at.1.clamp(0., 1.)); } else if laser { p.dot = r.has(x, y).then_some(at); } else { return; }
        self.wake_all();
    }
    pub fn stage_press(&mut self) {
        let Some((x, y)) = self.p.as_ref().and_then(|p| p.audience.as_ref()).map(|a| a.at) else { return };
        self.stage(x, y);
        let Some(p) = &self.p else { return };
        let (page, draw, a) = (p.page as isize, p.draw, p.audience.as_ref().unwrap());
        let hit = a.buttons.iter().rev().find(|b| a.moved.is_some() && b.0.has(x, y)).map(|b| b.1);
        match hit {
            Some(Do::List) => {}
            Some(b) => { self.act(b); if let Some(a) = self.p.as_mut().and_then(|p| p.audience.as_mut()) { a.moved = Some(Instant::now()); } }
            None if draw => { self.press_mark(x, y, false); }
            None => self.turn_to(page + 1),
        }
        self.wake_all();
    }
    pub fn stage_release(&mut self) { if self.drawing() { self.end_mark(); self.wake_all(); } }
    /// A pen draws, and a finger where there is no pen; else a tap turns: at the left third back.
    fn stage_touch(&mut self, t: &winit::event::Touch) {
        use winit::event::TouchPhase::{Cancelled, Ended, Moved, Started};
        let (x, y) = (t.location.x, t.location.y);
        let (pen, rub, button) = pointer(t.id);
        let rub = rub || button;
        if pen { self.pens = true; }
        let Some(p) = &mut self.p else { return };
        let (page, draw) = (p.page as isize, p.draw && (pen || !self.pens));
        let Some(a) = &mut p.audience else { return };
        let (first, width) = (t.phase == Started, f64::from(a.size.0));
        // a second finger does not draw along
        if first && self.fingers.is_empty() { self.fingers.push((t.id, x, y)); } else if self.fingers.first().is_none_or(|f| f.0 != t.id) { return; }
        let hit = first && a.moved.is_some() && a.buttons.iter().any(|b| b.0.has(x, y));
        if matches!(t.phase, Ended | Cancelled) { self.fingers.clear(); }
        if first && a.one { a.moved = Some(Instant::now()); }
        self.press = t.force.map(|f| f.normalized() as f32).filter(|_| pen);
        if pen { self.pen_point(t.id); }
        self.stage(x, y);
        match t.phase {
            Started if hit => self.stage_press(),
            Started if draw => { if rub { self.swap_eraser(true); } self.press_mark(x, y, false); }
            Started => self.turn_to(if x > width / 3. { page + 1 } else { page - 1 }),
            Moved if draw => { self.move_mark(x, y); }
            Moved => {}
            Ended | Cancelled => { if draw { self.end_mark(); self.swap_eraser(false); } self.press = None; }
        }
        self.wake_all();
    }
    /// The row of buttons on the only screen, while the pointer moves.
    fn draw_stage_row(&mut self, c: &mut Canvas, a: &mut Audience) {
        a.buttons.clear();
        if !a.one || a.moved.is_none() || self.inking().is_some() || self.rubbing().is_some() { return; }
        let Some((draw, laser, lens)) = self.p.as_ref().map(|p| (p.draw, p.laser, p.lens.is_some())) else { return };
        let (k, s, rub) = (&DARK, self.s, self.tool() == Tool::Eraser);
        let px = |v: f64| (v * s).round() as i32;
        let mut l = vec![("←", Do::Prev, false), ("→", Do::Fwd, false), (tr("ペン"), Do::Draw, draw)];
        if draw { l.extend([(tr("消しゴム"), Do::Tool(if rub { Tool::Pen } else { Tool::Eraser }), rub), (tr("全部消す"), Do::Wipe, false)]); }
        l.extend([(tr("ポインター"), Do::Laser, laser), (tr("拡大"), Do::Lens, lens), (tr("終える（Esc）"), Do::EndShow, false)]);
        let dots = if draw { px(28. * 5. + 8.) } else { 0 };
        let w = l.iter().map(|b| self.words.wide(b.0, 14. * s as f32) as i32 + px(18. + 6.)).sum::<i32>() + dots + px(18.);
        let b = Rect::new((a.size.0 - w) / 2, a.size.1 - px(62.), w, px(46.));
        c.button(b, k.panel, k.line, px(9.));
        let kept = std::mem::replace(&mut self.buttons, vec![(b, Do::List)]);
        let (mid, mut x) = (b.y + b.h / 2, b.x + px(12.));
        for (t, d, on) in l {
            x += self.small(c, k, x, mid, t, d, on) + px(6.);
            if d == Do::Draw && draw { x = self.pen_dots(c, k, x + px(4.), mid) + px(4.); }
        }
        a.buttons = std::mem::replace(&mut self.buttons, kept);
    }
    /// Every quarter of a second: the clock, the notes' file, the pointer that is not moved. When to look again.
    pub fn show_tick(&mut self) -> Option<Instant> {
        let p = self.p.as_mut()?;
        if let Some(a) = &mut p.audience { if a.moved.is_some_and(|t| t.elapsed() > Duration::from_secs(2)) { a.moved = None; a.window.set_cursor_visible(p.draw); if a.one { a.window.request_redraw(); } } }
        let now = Instant::now();
        if self.ticked.elapsed() >= Duration::from_millis(250) { self.ticked = now; self.wake(); }
        Some(self.ticked + Duration::from_millis(250))
    }
    pub fn paint_show(&mut self) { self.paint_audience(); }
    pub fn stage_size(&self) -> (f64, f64) { self.p.as_ref().and_then(|p| p.audience.as_ref()).map_or((1., 1.), |a| (a.size.0.into(), a.size.1.into())) }
    fn paint_audience(&mut self) {
        let Some(mut a) = self.p.as_mut().and_then(|p| p.audience.take()) else { return };
        let (w, h) = a.size;
        if let (Some(nw), Some(nh), Some(mut s)) = (NonZeroU32::new(w as u32), NonZeroU32::new(h as u32), a.surface.take()) {
            if s.resize(nw, nh).is_ok() { if let Ok(mut b) = s.buffer_mut() {
                let fresh = b.age() == 1;
                let mut c = Canvas { px: &mut b, w, h, clip: Rect::new(0, 0, w, h), night: false, glow: false };
                // on this window the slide is as large as it goes
                let all = c.clip;
                let r = self.inking().filter(|i| self.slide_plain(*i) && a.shown == Some(*i)).and_then(|i| self.doc.as_ref()?.sizes.get(i)).map(|z| inside(*z, all));
                let mut only = None;
                if let Some(r) = r {
                    let mut film = std::mem::take(&mut a.film);
                    only = self.paint_ink(&mut c, fresh, false, &mut film, r, r, |s, c| { s.m.layers.next(); s.draw_slide(c, &mut a); });
                    a.film = film;
                } else if let (Some(place), Some(i), Some(r)) = { let was = a.rubbed.take().filter(|_| fresh); let i = self.rubbing().filter(|i| self.slide_plain(*i) && a.shown == Some(*i)); let r = i.and_then(|i| self.doc.as_ref()?.sizes.get(i)).map(|z| inside(*z, all)); let (place, now) = r.map_or((None, None), |r| self.rub_place(was, r, self.stage.is_some())); a.rubbed = now; (place, i, r) } {
                    only = Some(self.draw_slide_part(&mut c, i, r, place));
                    c.clip = only.unwrap_or_default();
                } else {
                    a.film.wet = None;
                    if self.drawing() && a.film.under.len() != c.px.len() { a.film.under = c.px.to_vec(); }
                    self.m.layers.next();
                    self.draw_slide(&mut c, &mut a);
                }
                if self.stage.is_some() && self.rubs() && !a.buttons.iter().any(|b| a.moved.is_some() && b.0.has(a.at.0, a.at.1)) { self.draw_ring(&mut c); }
                c.clip = all;
                self.draw_stage_row(&mut c, &mut a);
                test::shot_audience(&mut self.script, &b, w, h);
                a.window.pre_present_notify();
                send(b, only);
            } }
            a.surface = Some(s);
        }
        if let Some(p) = &mut self.p { p.audience = Some(a); }
        self.ask();
    }
    fn draw_slide(&mut self, c: &mut Canvas, a: &mut Audience) {
        let all = c.clip;
        c.fill(all, 0);
        let (Some(p), Some(d)) = (&mut self.p, &self.doc) else { return };
        if let Some(col) = p.cover { c.fill(all, col); return; }
        let at = |i: usize| d.sizes.get(i).map(|z| inside(*z, all));
        if let (Some((x, y, k)), Some(z)) = (p.lens, d.sizes.get(p.page)) {
            let r = inside(*z, all);
            let big = (((f64::from(r.w) * k) as i32).max(1), ((f64::from(r.h) * k) as i32).max(1));
            // the middle where the pointer is, but nothing beyond the slide
            let off = |v: f64, big: i32, room: i32| if big <= room { f64::from(room - big) / 2. } else { (f64::from(room) / 2. - v * f64::from(big)).clamp(f64::from(room - big), 0.) };
            let to = Rect::new(off(x, big.0, all.w) as i32, off(y, big.1, all.h) as i32, big.0, big.1);
            let q = p.pics.get(&(p.page, big.0 as usize, big.1 as usize)).or_else(|| p.pics.get(&(p.page, r.w as usize, r.h as usize)));
            if let Some((_, q)) = q { c.picture(to, q); a.shown = Some(p.page); let i = p.page; self.draw_marks(c, i, to); return; }
        }
        // the old slide stays until the new one is drawn: nothing blank between them
        if at(p.page).is_some_and(|r| p.pics.contains_key(&(p.page, r.w as usize, r.h as usize))) {
            if a.shown != Some(p.page) { if let Some(t) = p.asked.take() { p.turns.push(t.elapsed().as_secs_f64() * 1000.); } }
            a.shown = Some(p.page);
        }
        let Some(i) = a.shown else { return };
        let Some(r) = at(i) else { return };
        if let Some((_, q)) = p.pics.get(&(i, r.w as usize, r.h as usize)) { c.picture(r, q); }
        let dot = p.dot.filter(|_| p.laser);
        self.draw_marks(c, i, r);
        if let Some((x, y)) = dot { spot(c, r, x, y, f64::from(all.h) / 90.); }
    }
    /// The next frame of both windows is drawn whole.
    pub fn anew(&mut self) { (self.film.wet, self.rubbed) = (None, None); if let Some(a) = self.p.as_mut().and_then(|p| p.audience.as_mut()) { (a.film.wet, a.rubbed) = (None, None); } }
    pub fn take_slide(&mut self, page: usize, pic: Pic) { let g = self.gen; self.m.layers.drop_page(page); self.anew(); if let Some(p) = &mut self.p { p.pics.insert((page, pic.w, pic.h), (g, pic)); } self.wake_all(); }

    // ---- the presenter's page
    /// The boxes: this slide, the next, the notes, the foot.
    fn boxes(&self) -> [Rect; 4] {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let (_, top, w, h) = self.view();
        let (top, w, h) = (top as i32, w as i32, h as i32);
        let (side, foot, g) = ((f64::from(w) * SIDE) as i32, px(FOOT), px(12.));
        let next = ((side - g) * 9 / 16 + px(26.)).min((h - foot) / 2);
        [Rect::new(g, top + g, w - side - 2 * g, h - foot - 2 * g), Rect::new(w - side, top + g + px(22.), side - g, next - px(22.)), Rect::new(w - side, top + g + next + px(40.), side - g, h - foot - next - px(40.) - 2 * g), Rect::new(0, top + h - foot, w, foot)]
    }
    pub fn move_show(&mut self, x: f64, y: f64) {
        let b = self.boxes()[0];
        let Some(d) = &self.doc else { return };
        let Some(p) = &mut self.p else { return };
        let r = inside(d.sizes[p.page], b);
        if let Some(l) = p.lens.as_mut().filter(|_| r.has(x, y)) { (l.0, l.1) = r.part(x, y); self.wake_all(); return; }
        if !p.laser { return; }
        p.dot = r.has(x, y).then(|| r.part(x, y));
        self.wake_all();
    }
    pub fn roll_show(&mut self, by: f64) {
        let (notes, view) = (self.boxes()[2], self.view().3);
        let rows = self.p.as_ref().map_or(0, |p| p.groups.len()).div_ceil(self.grid_columns());
        let tall = rows as f64 * self.grid_cell().1 + 20. * self.s;
        let (mx, my) = self.mouse;
        let Some(p) = &mut self.p else { return };
        if let Some(l) = p.lens.as_mut().filter(|_| !notes.has(mx, my)) { l.2 = (l.2 * if by > 0. { 1.25 } else { 0.8 }).clamp(1.25, 6.); self.wake_all(); return; }
        if p.grid { p.grid_y = (p.grid_y - by).clamp(0., (tall - view).max(0.)); }
        else if notes.has(mx, my) { p.note_y = (p.note_y - by).clamp(0., (p.note_tall - f64::from(notes.h)).max(0.)); }
        else if by.abs() > 5. && !p.turned.is_some_and(|t| t.elapsed() < Duration::from_millis(250)) { p.turned = Some(Instant::now()); let to = p.page as isize + if by < 0. { 1 } else { -1 }; self.turn_to(to); }
        self.wake();
    }
    fn grid_cell(&self) -> (f64, f64) { let z = self.doc.as_ref().and_then(|d| d.sizes.first()).copied().unwrap_or((16., 9.)); let w = 240. * self.s; (w + 20. * self.s, (w * f64::from(z.1 / z.0)).min(w * 1.5) + 40. * self.s) }
    fn grid_columns(&self) -> usize { (self.size.0 / self.grid_cell().0).floor().max(1.) as usize }
    fn grid_to(&mut self) {
        let (n, t, h) = (self.grid_columns(), self.grid_cell().1, self.view().3);
        if let Some(p) = &mut self.p { p.grid_y = ((p.of.get(p.page).copied().unwrap_or(0) / n) as f64 * t - (h - t) / 2.).max(0.); }
        self.roll_show(0.);
    }
    fn grid_place(&self, i: usize) -> Rect {
        let ((w, t), n) = (self.grid_cell(), self.grid_columns());
        let left = (self.size.0 - w * n as f64) / 2.;
        let y = self.p.as_ref().map_or(0., |p| p.grid_y);
        Rect::new((left + (i % n) as f64 * w) as i32, (self.view().1 + 10. * self.s + (i / n) as f64 * t - y) as i32, w as i32, t as i32)
    }
    /// What the engine is to draw, the most needed first.
    pub fn ask_slides(&mut self) {
        let b = self.boxes();
        let (Some(p), Some(d)) = (&self.p, &self.doc) else { return };
        let n = d.sizes.len();
        if n == 0 { return; }
        let screen = p.audience.as_ref().map(|a| Rect::new(0, 0, a.size.0, a.size.1));
        let i = p.page;
        let mut l: Vec<(usize, Rect)> = vec![];
        let mut add = |i: usize, b: Option<Rect>| if let (true, Some(b)) = (i < n, b) { l.push((i, inside(d.sizes[i], b))); };
        add(i, screen);
        if let (Some((_, _, k)), Some(s)) = (p.lens, screen) { let r = inside(d.sizes[i], s); l.push((i, Rect::new(0, 0, ((f64::from(r.w) * k) as i32).max(1), ((f64::from(r.h) * k) as i32).max(1)))); }
        let mut add = |i: usize, b: Option<Rect>| if let (true, Some(b)) = (i < n, b) { l.push((i, inside(d.sizes[i], b))); };
        add(i, Some(b[0]));
        add(i + 1, Some(b[1]));
        add(i + 1, screen);
        add(i + 1, Some(b[0]));
        add(i.wrapping_sub(1), screen);
        add(i.wrapping_sub(1), Some(b[0]));
        add(i + 2, Some(b[1]));
        add(i + 2, screen);
        if p.grid {
            let h = self.size.1 as i32;
            for (k, g) in p.groups.iter().enumerate() { let r = self.grid_place(k); if r.y < h && r.y + r.h > 0 { let j = *g.last().unwrap(); l.push((j, self.grid_picture(r, d.sizes[j]))); } }
        }
        let g = self.gen;
        let want: Vec<_> = l.iter().map(|(i, r)| (*i, r.w as usize, r.h as usize)).filter(|k| p.pics.get(k).is_none_or(|q| q.0 != g)).map(|(i, w, h)| (0, i, w, h)).collect();
        self.summon(p.grid && want.len() > 3);
        self.engine.tiles(want);
        // far ones go when there are many
        let keep: std::collections::HashSet<_> = l.into_iter().map(|(i, r)| (i, r.w as usize, r.h as usize)).collect();
        if let Some(p) = &mut self.p { if p.pics.values().map(|q| q.1.px.len() * 4).sum::<usize>() > 400_000_000 { p.pics.retain(|k, _| keep.contains(k)); } }
    }
    fn grid_picture(&self, r: Rect, z: (f32, f32)) -> Rect { let px = |v: f64| (v * self.s).round() as i32; inside(z, Rect::new(r.x + px(10.), r.y + px(4.), r.w - px(20.), r.h - px(40.))) }
    /// A place of a slide that is shown as it is, drawn again: what of it is on the canvas.
    pub fn draw_slide_part(&mut self, c: &mut Canvas, i: usize, r: Rect, place: Rect) -> Rect {
        let all = c.clip;
        c.clip = place.within(r.within(all));
        let place = c.clip;
        self.draw_page_in(c, i, r);
        c.clip = all;
        place
    }
    fn draw_page_in(&mut self, c: &mut Canvas, i: usize, r: Rect) {
        let Some(p) = &self.p else { return };
        let key = (i, r.w as usize, r.h as usize);
        // until it is drawn at this size: at another
        match p.pics.get(&key).or_else(|| p.pics.iter().filter(|(k, _)| k.0 == i).max_by_key(|(k, _)| k.1).map(|q| q.1)) { Some((_, q)) => c.picture(r, q), None => c.fill(r, 0xffffff) }
        self.draw_marks(c, i, r);
    }
    pub fn draw_show(&mut self, c: &mut Canvas, k: &Colours) {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let b = self.boxes();
        let z = 14. * s as f32;
        let Some(d) = &self.doc else { return };
        let (sizes, stem, has) = (d.sizes.clone(), d.path.file_stem().unwrap_or_default().to_string_lossy().into_owned(), self.p.as_ref().is_some_and(|p| p.stamp.is_some()));
        let Some(p) = &self.p else { return };
        if p.page >= sizes.len() { return; }                                    // being read again
        let (page, laser, cover, dot, grid, live, running, time, trouble, digits, lens, draw, writing) = (p.page, p.laser, p.cover, p.dot, p.grid, p.audience.is_some(), p.run.is_some(), p.time(), p.trouble, p.digits.clone(), p.lens, p.draw, p.writing.is_some());
        let (slide, slides, step) = (p.of.get(page).copied().unwrap_or(0), p.slides(), p.of.get(page).and_then(|g| p.groups.get(*g)).map_or((0, 1), |g| (g.iter().position(|i| *i == page).unwrap_or(0), g.len())));
        if grid { self.draw_grid(c, k, &sizes, slide); }
        else {
            let r = inside(sizes[page], b[0]);
            c.fill(Rect::new(r.x - 1, r.y - 1, r.w + 2, r.h + 2), k.line);
            self.draw_page_in(c, page, r);
            if let Some(col) = cover { c.frame(Rect::new(r.x - px(4.), r.y - px(4.), r.w + px(8.), r.h + px(8.)), if col == 0 { 0x000000 } else { 0xf08a00 }, px(4.)); }
            if let (true, Some((x, y))) = (laser, dot) { spot(c, r, x, y, 6. * s); }
            if let Some((x, y, m)) = lens {
                let (w, h) = (f64::from(r.w) / m, f64::from(r.h) / m);
                let (x, y) = ((x * f64::from(r.w) - w / 2.).clamp(0., f64::from(r.w) - w), (y * f64::from(r.h) - h / 2.).clamp(0., f64::from(r.h) - h));
                c.frame(Rect::new(r.x + x as i32, r.y + y as i32, w as i32, h as i32), 0xf08a00, px(3.));
            }
            if !draw { self.buttons.push((r, Do::SlideNow)); }
            self.words.put(c, tr("次"), b[1].x as f32, b[1].y - px(12.), z, k.soft);
            if page + 1 < sizes.len() {
                let r = inside(sizes[page + 1], b[1]);
                c.fill(Rect::new(r.x - 1, r.y - 1, r.w + 2, r.h + 2), k.line);
                self.draw_page_in(c, page + 1, r);
            } else { self.words.put(c, tr("最後のページです"), (b[1].x + px(20.)) as f32, b[1].y + px(30.), z, k.soft); }
            let mid = b[2].y - px(18.);
            let e = self.words.put(c, tr("メモ"), b[2].x as f32, mid, z, k.soft) as i32;
            let e = e + px(12.);
            let w = self.small(c, k, e, mid, "A－", Do::NoteSmall, false);
            let w2 = self.small(c, k, e + w + px(4.), mid, "A＋", Do::NoteBig, false);
            self.small(c, k, e + w + w2 + px(14.), mid, if writing { tr("書き終える（Esc）") } else { tr("メモを書く") }, Do::NoteEdit, writing);
            if writing { self.draw_writing(c, k, b[2]); } else { self.draw_notes(c, k, b[2], page, if trouble { tr("発表メモ（.pdfpc）を読めませんでした。").into() } else if has { String::new() } else { say!("PDF と同じ場所に {stem}.pdfpc があると、ここにメモが出ます。「メモを書く」で作れます。", "Notes show here when {stem}.pdfpc lies beside the PDF. \"Write notes\" makes it.") }); }
        }
        // the foot
        let f = b[3];
        c.fill(f, k.panel);
        c.fill(Rect::new(f.x, f.y, f.w, 1), k.line);
        let mid = f.y + f.h / 2;
        let mut x = px(12.);
        x += self.small(c, k, x, mid, "←", Do::Prev, false) + px(10.);
        let t = if digits.is_empty() { format!("{} / {slides}{}", slide + 1, if step.1 > 1 { say!("（{}/{} 段）", " (step {}/{})", step.0 + 1, step.1) } else { String::new() }) } else { say!("{digits} 枚目へ: Enter", "To slide {digits}: Enter") };
        x = self.words.put(c, &t, x as f32, mid, 17. * s as f32, k.text) as i32 + px(10.);
        self.small(c, k, x, mid, "→", Do::Fwd, false);
        let big = 22. * s as f32;
        let t = clock(time);
        let mut x = (f.w / 2 - px(220.)).max(px(230.));
        x = self.words.put(c, &t, x as f32, mid, big, if running || !live { k.text } else { k.soft }) as i32 + px(14.);
        x += self.small(c, k, x, mid, if running { tr("止める") } else { tr("動かす") }, Do::Pause, false) + px(5.);
        x += self.small(c, k, x, mid, tr("0 に戻す"), Do::Zero, false) + px(18.);
        // the time there is, and what is left of it
        let m = self.kept.minutes;
        x += self.small(c, k, x, mid, "－", Do::Shorter, false) + px(5.);
        let left = i64::from(m) * 60 - time.as_secs() as i64;
        let t = if m == 0 { tr("持ち時間なし").into() } else if !running && time.is_zero() { say!("{m} 分", "{m} min") } else if left >= 0 { say!("残り {}", "{} left", clock(Duration::from_secs(left as u64))) } else { say!("{} 超過", "{} over", clock(Duration::from_secs(-left as u64))) };
        let col = if m == 0 { k.soft } else if left < 0 { 0xe02020 } else if left < 120.min(i64::from(m) * 12) && !time.is_zero() { 0xf08a00 } else { k.text };
        x = self.words.put(c, &t, x as f32, mid, 17. * s as f32, col) as i32 + px(5.);
        x += self.small(c, k, x, mid, "＋", Do::Longer, false);
        let t = now();
        let w = self.words.wide(&t, big);
        if f.w as f32 - w - px(22.) as f32 > x as f32 { self.words.put(c, &t, f.w as f32 - w - px(16.) as f32, mid, big, k.text); }
    }
    fn draw_grid(&mut self, c: &mut Canvas, k: &Colours, sizes: &[(f32, f32)], here: usize) {
        let (s, (_, top, _, h)) = (self.s, self.view());
        let px = |v: f64| (v * s).round() as i32;
        let groups = self.p.as_ref().map(|p| p.groups.clone()).unwrap_or_default();
        let z = 14. * s as f32;
        for (i, g) in groups.iter().enumerate() {
            let r = self.grid_place(i);
            if r.y + r.h < top as i32 || r.y > (top + h) as i32 { continue; }
            let j = *g.last().unwrap();
            let t = self.grid_picture(r, sizes[j]);
            let edge = if i == here { px(3.) } else { 1 };
            c.fill(Rect::new(t.x - edge, t.y - edge, t.w + 2 * edge, t.h + 2 * edge), if i == here { k.main } else { k.line });
            self.draw_page_in(c, j, t);
            let n = (i + 1).to_string();
            let w = self.words.wide(&n, z);
            self.words.put(c, &n, r.x as f32 + (r.w as f32 - w) / 2., r.y + r.h - px(18.), z, k.text);
            self.buttons.push((r, Do::Slide(i)));
        }
    }
    fn draw_writing(&mut self, c: &mut Canvas, k: &Colours, b: Rect) {
        let z = (self.note_size() * self.s) as f32;
        let Some(p) = &self.p else { return };
        let Some(a) = &p.writing else { return };
        let ((t, caret), y0, all) = (a.shown(), p.note_y, a.all);
        let rows = broken(&t, (b.w as f32 - z) / z, |c| self.words.step(c));
        c.button(b, k.panel, k.main, (5. * self.s) as i32);
        let clip = std::mem::replace(&mut c.clip, Rect::new(b.x + 2, b.y + 2, b.w - 4, b.h - 4));
        let at = marking::write_rows(c, &mut self.words, &t, &rows, caret, (b.x as f32 + z * 0.4, b.y as f32 + z * 0.4 - y0 as f32), z, z * 1.5, 1.05, k.text, all);
        c.clip = clip;
        self.m.caret = Some(at);
        if let Some(p) = &mut self.p {
            p.note_tall = f64::from(rows.len() as f32 * z * 1.5 + z);
            p.rows = rows;
            // the caret stays in sight
            if at.y + at.h > b.y + b.h - 4 { p.note_y += f64::from(at.y + at.h - b.y - b.h + 8); self.wake(); } else if at.y < b.y && p.note_y > 0. { p.note_y = (p.note_y - f64::from(b.y - at.y + 8)).max(0.); self.wake(); }
        }
    }
    fn draw_notes(&mut self, c: &mut Canvas, k: &Colours, b: Rect, page: usize, none: String) {
        let Some(p) = &self.p else { return };
        let (y0, md) = (p.note_y, p.notes.markdown);
        // a note of any step of the slide is the slide's
        let note = std::iter::once(page).chain(p.of.get(page).and_then(|g| p.groups.get(*g)).into_iter().flatten().copied()).find_map(|i| p.notes.of.get(&i)).cloned();
        let all = c.clip;
        c.clip = b;
        let size = (self.note_size() * self.s) as f32;
        let mut y = b.y as f32 - y0 as f32;
        let Some(note) = note else {
            let t: Vec<char> = none.chars().collect();
            let z = 14. * self.s as f32;
            for (a, e) in broken(&t, b.w as f32 / z, |c| self.words.step(c)) { self.words.put(c, &t[a..e].iter().collect::<String>(), b.x as f32, (y + z) as i32, z, k.soft); y += z * 1.6; }
            c.clip = all;
            if let Some(p) = &mut self.p { p.note_tall = 0.; }
            return;
        };
        for q in notes::paragraphs(&note, md) {
            let z = if q.head { size * 1.2 } else { size };
            let left = b.x as f32 + q.deep as f32 * size * 1.2;
            if !q.mark.is_empty() { let w = self.words.wide(&q.mark, z); self.words.put(c, &q.mark, left - w.min(size * 1.2), (y + z * 0.8) as i32, z, k.text); }
            let t: Vec<char> = q.text.iter().map(|c| c.0).collect();
            for (a, e) in broken(&t, ((b.x + b.w) as f32 - left - 8.) / z, |c| self.words.step(c)) {
                let mut x = left;
                let mut i = a;
                while i < e {
                    let look = q.text[i].1;
                    let j = (i..e).find(|j| q.text[*j].1 != look).unwrap_or(e);
                    let part: String = t[i..j].iter().collect();
                    let w = self.words.wide(&part, z);
                    if look == Look::Code { c.fill(Rect::new(x as i32, (y + z * 0.12) as i32, w as i32, (z * 1.3) as i32), k.over); }
                    self.words.put(c, &part, x, (y + z * 0.8) as i32, z, if look == Look::Lean { k.main } else { k.text });
                    if look == Look::Bold { self.words.put(c, &part, x + (z / 24.).max(1.), (y + z * 0.8) as i32, z, k.text); }
                    x += w;
                    i = j;
                }
                y += z * 1.55;
            }
            y += size * 0.35;
        }
        c.clip = all;
        if let Some(p) = &mut self.p { p.note_tall = f64::from(y) + y0 - f64::from(b.y); }
    }
    pub fn draw_show_row(&mut self, c: &mut Canvas, k: &Colours) {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let (mid, two) = self.row_ground(c, k);
        let Some(p) = &self.p else { return };
        let (live, laser, cover, grid, lens, draw) = (p.audience.is_some(), p.laser, p.cover, p.grid, p.lens.is_some(), p.draw);
        let mut x = px(10.);
        if live { x += self.small(c, k, x, mid, tr("スライドショーを終える"), Do::EndShow, false); } else { x += self.small(c, k, x, mid, tr("スライドショーを始める"), Do::Start, true); }
        x += px(16.);
        for (t, d, on) in [(tr("ポインター"), Do::Laser, laser), (tr("拡大"), Do::Lens, lens), (tr("ペン"), Do::Draw, draw), (tr("黒い画面"), Do::Black, cover == Some(0)), (tr("白い画面"), Do::White, cover == Some(0xffffff)), (tr("一覧"), Do::Overview, grid)] { x += self.small(c, k, x, mid, t, d, on) + px(5.); }
        if draw {
            let mid = if two { x = px(10.); mid + px(marking::ROW - 2.) } else { c.fill(Rect::new(x + px(6.), mid - px(12.), 1, px(24.)), k.line); x += px(18.); mid };
            let rub = self.tool() == Tool::Eraser;
            x = self.pen_dots(c, k, x, mid) + px(4.);
            x = self.nib_row(c, k, x, mid) + px(5.);
            x += self.small(c, k, x, mid, tr("消しゴム"), Do::Tool(if rub { Tool::Pen } else { Tool::Eraser }), rub) + px(5.);
            self.small(c, k, x, mid, tr("全部消す"), Do::Wipe, false);
        }
    }
}
/// The pointer: a red spot with a light edge.
fn spot(c: &mut Canvas, r: Rect, x: f64, y: f64, far: f64) {
    let at = (r.x as f32 + (x * f64::from(r.w)) as f32, r.y as f32 + (y * f64::from(r.h)) as f32);
    c.line(&[at], (far * 2.4) as f32, 0xffffff, false);
    c.line(&[at], (far * 2.) as f32, 0xe02020, false);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_slide_is_whole_and_in_the_middle() {
        assert_eq!(inside((160., 90.), Rect::new(0, 0, 1920, 1200)), Rect::new(0, 60, 1920, 1080));
        assert_eq!(inside((100., 200.), Rect::new(10, 0, 400, 400)), Rect::new(110, 0, 200, 400));
    }
    #[test]
    fn times() { assert_eq!((clock(Duration::from_secs(65)).as_str(), clock(Duration::from_secs(3725)).as_str()), ("1:05", "1:02:05")); let n = now(); assert!(n.len() >= 4 && n.contains(':'), "{n}"); println!("{n}"); }
}
