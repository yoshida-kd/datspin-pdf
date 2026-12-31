//! PDFium on a thread of its own: it opens, draws and reads text while the window goes on answering. The window says what
//! it would like to have now (`Desk::want`, replaced at each frame); what is no longer wanted is never begun.
#[cfg(windows)]
use crate::lang::tr;
use crate::crew::{Crew, Kind};
use std::collections::HashSet;
use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void, CString};
use std::path::{Path, PathBuf};
use std::sync::{mpsc::{channel, Receiver, Sender}, Arc, Condvar, Mutex};

pub type Ptr = *mut c_void;

pub use crate::paint::Pic;
/// The characters of a page as PDFium orders them, and each one's box as shares of the shown page (x0, y0, x1, y1).
#[derive(Default)]
pub struct Text { pub chars: Vec<char>, pub boxes: Vec<[f32; 4]>, pub links: Vec<([f32; 4], Goes)>, pub notes: Vec<Annot>, half: Option<u32>,
    /// from the PDF's points to shares of the page as shown: x = m0 x + m2 y + m4, y = m1 x + m3 y + m5
    pub map: [f32; 6] }
/// An annotation a reader made: its place in the page's list, PDFium's number for its kind, its box, its words, the
/// record this program left in it (marks.rs) and when it was changed.
pub struct Annot { pub i: usize, pub kind: i32, pub area: [f32; 4], pub words: String, pub own: String, pub when: String }
#[derive(Clone, PartialEq, Debug)]
pub enum Goes { Page(usize, Option<f32>), Web(String) }         // f32: how far down the page
/// A bookmark: how deep it lies, its words, where it leads.
pub struct Mark { pub deep: usize, pub words: String, pub goes: Option<Goes> }

pub enum News {
    /// sizes in points; `gen` counts the openings
    Opened { gen: u64, sizes: Vec<(f32, f32)>, locked: bool, form: bool, note: bool },
    Failed { gen: u64, password: bool },
    /// the first page of a file on the shelf
    /// when: of the file as it was asked for
    Cover { path: PathBuf, when: std::time::SystemTime, wide: usize, pic: Option<Pic> },
    /// the words of a file are kept now
    Words { path: PathBuf },
    /// turn: of the last `hide` it was drawn after
    Page { gen: u64, page: usize, pic: Pic, turn: u64 },
    Text { gen: u64, page: usize, text: Text },
    Thumb { gen: u64, page: usize, pic: Pic },
    /// a small page of the edit view; src: 0 the document, else one of those added to it
    Tile { src: usize, page: usize, pic: Pic },
    /// pages sent to the printer; end: how it ended
    #[cfg_attr(not(windows), allow(dead_code))]
    Printed { done: usize, all: usize, end: Option<Result<(), String>> },
    /// the names of the pages, when they are not simply 1, 2, 3; the bookmarks
    More { gen: u64, names: Vec<String>, marks: Vec<Mark> },
}

/// What is known of a PDF that is added: its pages' sizes and names, its bookmarks.
pub struct Source { pub sizes: Vec<(f32, f32)>, pub names: Vec<String>, pub marks: Vec<Mark> }
/// A PDF on its way to a printer. ours: a copy made for it, to be taken away.
#[cfg(windows)]
pub struct Printing { pub path: PathBuf, pub ours: bool, pub password: Option<String>, pub list: Vec<usize>, pub name: String, pub job: crate::printing::win::Job }
/// A page of the new PDF: source, page, quarter turns, and what is cut off at the left, top, right, bottom as shown before
/// the turns, in shares of the page.
pub struct Leaf { pub src: usize, pub page: usize, pub turn: i32, pub cut: [f32; 4] }
/// Done while the window waits.
enum Errand {
    #[cfg(target_os = "android")]
    Flat(Vec<u8>, Sender<Option<Vec<u8>>>),
    /// the pages of a PDF that are dark where their numbers are to come
    Dark(Vec<u8>, crate::press::Numbers, Sender<Vec<usize>>),
    /// a page as large as wanted, without the annotations the window draws itself
    Picture(usize, usize, usize, Sender<Option<Pic>>),
    /// how far the print is from each edge of pages (source, page), in shares
    Edges(Vec<(usize, usize)>, Sender<Vec<Option<[f32; 4]>>>),
    /// another PDF beside the document; Err(true): protected
    Add(PathBuf, Sender<Result<Source, bool>>),
    /// lets go of those that were added
    Alone,
    /// a new PDF out of pages: (source, page, quarter turns), the sources' files
    Build(Vec<PathBuf>, Vec<Leaf>, Sender<Result<Vec<u8>, String>>),
    /// without its password; "owner": its maker did not allow changes, and `sure` was not said
    Unlock(PathBuf, Option<String>, bool, Sender<Result<Vec<u8>, String>>),
    /// a PDF with places blacked out for good (blackout.rs)
    Black(Vec<u8>, Vec<crate::blackout::Spot>, Sender<Result<(Vec<u8>, crate::blackout::Told), String>>),
}
/// A first page for the shelf: the file, how wide, and when the file was written.
pub type First = (PathBuf, usize, std::time::SystemTime);
type Guess = Box<dyn Fn(&[(f32, f32)]) -> Option<(usize, usize, usize)> + Send>;
#[derive(Default)]
pub struct Desk {
    /// being drawn now, by the engine or a helper: not to be begun twice
    pub now: Vec<(Kind, usize, usize, usize)>,
    open: Option<(u64, PathBuf, Option<String>, Option<Guess>, u8)>,
    want: Vec<(usize, usize, usize)>,
    texts: Vec<usize>,
    thumbs: Vec<(usize, usize, usize)>,
    tiles: Vec<(usize, usize, usize, usize)>,
    errand: Option<Errand>,
    #[cfg(windows)]
    print: Option<Printing>,
    stop: bool,
    more: bool,
    pub hide: (u64, HashSet<(usize, usize)>),
    /// first pages for the shelf, so wide
    covers: Vec<First>, covering: Option<First>,
    /// a file whose words are to be read, and where they are to be kept
    words: Option<(PathBuf, PathBuf)>,
    /// a page of this file, to have its letters read
    scan: Option<(PathBuf, usize, Sender<Result<Option<Pic>, ()>>)>,
    /// the document as PDFium writes it anew; the document let go, so that its file can be replaced
    copy: Option<Sender<Option<Vec<u8>>>>,
    close: Option<Sender<()>>,
}
impl Desk {
    /// The next picture to draw: a page, a small one, one of the edit view or the show.
    pub fn take_any(&mut self) -> Option<(Kind, usize, usize, usize)> {
        if self.open.is_some() || self.close.is_some() { return None; }
        let free = |k: Kind, p: usize, w: usize, h: usize, now: &[(Kind, usize, usize, usize)]| !now.contains(&(k, p, w, h));
        let hit = if let Some(i) = self.want.iter().position(|q| free(Kind::Page, q.0, q.1, q.2, &self.now)) { let q = self.want.remove(i); (Kind::Page, q.0, q.1, q.2) }
            else if let Some(i) = self.tiles.iter().position(|q| q.0 == 0 && free(Kind::Tile, q.1, q.2, q.3, &self.now)) { let q = self.tiles.remove(i); (Kind::Tile, q.1, q.2, q.3) }
            else if let Some(i) = self.thumbs.iter().position(|q| free(Kind::Thumb, q.0, q.1, q.2, &self.now)) { let q = self.thumbs.remove(i); (Kind::Thumb, q.0, q.1, q.2) }
            else { return None };
        self.now.push(hit);
        Some(hit)
    }
}
pub struct Engine { desk: Arc<(Mutex<Desk>, Condvar)>, crew: Arc<Crew>, news: Sender<News>, wake: Arc<dyn Fn() + Send + Sync>, lib: PathBuf }

impl Engine {
    pub fn start(lib: PathBuf, news: Sender<News>, wake: impl Fn() + Send + Sync + 'static) -> Engine {
        let desk: Arc<(Mutex<Desk>, Condvar)> = Arc::default();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let e = Engine { desk: desk.clone(), crew: Default::default(), news: news.clone(), wake: wake.clone(), lib: lib.clone() };
        std::thread::spawn(move || work(&lib, &desk, &news, &*wake));
        e
    }
    /// The window waits for pages: helpers come (crew.rs), if they are not there.
    pub fn help(&self, gen: u64, path: &Path, password: Option<String>, spin: u8) { crate::crew::call(&self.crew, &self.desk, &self.news, &self.wake, &crate::crew::Task { lib: self.lib.clone(), path: path.into(), password, spin }, gen); }
    pub fn helped(&self) -> bool { self.crew.here() }
    /// guess: from the sizes, the page (and its pixels) that will be wanted first; drawn without waiting to be asked.
    pub fn open(&self, gen: u64, path: PathBuf, password: Option<String>, guess: Option<Guess>, spin: u8) {
        self.crew.dismiss();
        let mut d = self.desk.0.lock().unwrap();
        #[cfg(windows)]
        let print = d.print.take();
        *d = Desk { open: Some((gen, path, password, guess, spin)), more: true, errand: d.errand.take(), stop: d.stop, #[cfg(windows)] print, ..Default::default() };
        self.desk.1.notify_all();
    }
    /// Annotations (page, place) not to be drawn: the window shows them itself, changed. `turn` counts the changes.
    pub fn hide(&self, turn: u64, these: HashSet<(usize, usize)>) { self.desk.0.lock().unwrap().hide = (turn, these); }
    #[cfg(windows)]
    pub fn print(&self, p: Printing) { let mut d = self.desk.0.lock().unwrap(); (d.print, d.stop) = (Some(p), false); self.desk.1.notify_all(); }
    /// The printing under way is given up.
    pub fn stop(&self) { self.desk.0.lock().unwrap().stop = true; }
    fn send(&self, e: Errand) { self.desk.0.lock().unwrap().errand = Some(e); self.desk.1.notify_all(); }
    pub fn add(&self, path: PathBuf) -> Result<Source, bool> { let (t, r) = channel(); self.send(Errand::Add(path, t)); r.recv().unwrap_or(Err(false)) }
    /// The same without waiting for it.
    pub fn picture_begin(&self, page: usize, w: usize, h: usize) -> Receiver<Option<Pic>> { let (t, r) = channel(); self.send(Errand::Picture(page, w, h, t)); r }
    pub fn picture(&self, page: usize, w: usize, h: usize) -> Option<Pic> { let (t, r) = channel(); self.send(Errand::Picture(page, w, h, t)); r.recv().ok()? }
    pub fn alone(&self) { self.send(Errand::Alone); }
    pub fn edges(&self, l: Vec<(usize, usize)>) -> Vec<Option<[f32; 4]>> { let (t, r) = channel(); self.send(Errand::Edges(l, t)); r.recv().unwrap_or_default() }
    pub fn words(&self, p: PathBuf, to: PathBuf) { self.desk.0.lock().unwrap().words = Some((p, to)); self.desk.1.notify_all(); }
    /// The first pages in sight that are still missing, in their order; what was asked for before and is out of sight is forgotten.
    pub fn covers(&self, l: Vec<First>) { let mut d = self.desk.0.lock().unwrap(); let now = d.covering.take(); d.covers = l.into_iter().filter(|q| now.as_ref() != Some(q)).collect(); d.covering = now; self.desk.1.notify_all(); }
    pub fn cover_had(&self, q: &First) { let mut d = self.desk.0.lock().unwrap(); if d.covering.as_ref() == Some(q) { d.covering = None; } }
    /// Pages as pictures for reading, from another thread. Ok(None): the page has words; Err: another file is open now.
    pub fn scanner(&self, path: PathBuf) -> impl Fn(usize) -> Result<Option<Pic>, ()> + Send + 'static {
        let desk = self.desk.clone();
        move |p| { let (t, r) = channel(); desk.0.lock().unwrap().scan = Some((path.clone(), p, t)); desk.1.notify_all(); r.recv().unwrap_or(Err(())) }
    }
    /// The marks made part of the pages; None: there are none.
    #[cfg(target_os = "android")]
    pub fn flat(&self, bytes: Vec<u8>) -> Option<Vec<u8>> { let (t, r) = channel(); self.send(Errand::Flat(bytes, t)); r.recv().ok().flatten() }
    pub fn dark(&self, bytes: Vec<u8>, n: crate::press::Numbers) -> Vec<usize> { let (t, r) = channel(); self.send(Errand::Dark(bytes, n, t)); r.recv().unwrap_or_default() }
    pub fn build(&self, files: Vec<PathBuf>, plan: Vec<Leaf>) -> Result<Vec<u8>, String> { let (t, r) = channel(); self.send(Errand::Build(files, plan, t)); r.recv().unwrap_or(Err("PDFium".into())) }
    pub fn unlock(&self, path: PathBuf, password: Option<String>, sure: bool) -> Result<Vec<u8>, String> { let (t, r) = channel(); self.send(Errand::Unlock(path, password, sure, t)); r.recv().unwrap_or(Err("PDFium".into())) }
    /// The answer comes when it is done.
    pub fn black_begin(&self, bytes: Vec<u8>, l: Vec<crate::blackout::Spot>) -> Receiver<Result<(Vec<u8>, crate::blackout::Told), String>> { let (t, r) = channel(); self.send(Errand::Black(bytes, l, t)); r }
    pub fn tiles(&self, tiles: Vec<(usize, usize, usize, usize)>) {
        let mut d = self.desk.0.lock().unwrap();
        if d.open.is_some() { return; }
        (d.want, d.texts, d.thumbs) = (vec![], vec![], vec![]);
        d.tiles = tiles;
        self.desk.1.notify_all();
    }
    pub fn copy(&self) -> Option<Vec<u8>> { self.copier()() }
    /// The same for another thread to ask.
    pub fn copier(&self) -> impl FnOnce() -> Option<Vec<u8>> + Send + 'static {
        let desk = self.desk.clone();
        move || {
            let (tell, told) = channel();
            desk.0.lock().unwrap().copy = Some(tell);
            desk.1.notify_all();
            told.recv().ok()?
        }
    }
    pub fn close(&self) {
        self.crew.dismiss();
        let (tell, told) = channel();
        self.desk.0.lock().unwrap().close = Some(tell);
        self.desk.1.notify_all();
        let _ = told.recv();
    }
    pub fn want(&self, want: Vec<(usize, usize, usize)>, texts: Vec<usize>, thumbs: Vec<(usize, usize, usize)>) {
        let mut d = self.desk.0.lock().unwrap();
        if d.open.is_some() { return; }
        d.want = want;
        d.texts = texts;
        d.thumbs = thumbs;
        d.tiles.clear();
        self.desk.1.notify_all();
    }
}

/// A first page, from its picture beside the settings or drawn, and then kept there.
fn cover(api: &Api, path: &Path, wide: usize) -> Option<Pic> {
    let kept = crate::shelf::cover_file(path, wide);
    if let Some(p) = kept.as_ref().and_then(|k| std::fs::read(k).ok()).and_then(|b| crate::press::jpeg(&b)) { return Some(p); }
    let d = Doc::open(api, path, None).ok()?;
    let z = d.size(0);
    let q = d.draw(0, wide, ((wide as f32 * z.1 / z.0) as usize).clamp(1, wide * 4), &[])?;
    if let Some(k) = kept {
        let b: Vec<u8> = q.px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
        let mut j = vec![];
        if jpeg_encoder::Encoder::new(&mut j, 82).encode(&b, q.w as u16, q.h as u16, jpeg_encoder::ColorType::Rgb).is_ok() { let _ = std::fs::create_dir_all(k.parent()?); let _ = std::fs::write(k, j); }
    }
    Some(q)
}
/// The marks and form fields drawn into a page, as they are printed. PDFium takes a page for a Letter that has its size from the
/// node above it: it is told the size first.
/// SAFETY: p is a page that is open
#[cfg(any(test, windows, target_os = "android"))]
unsafe fn flatten(api: &Api, p: Ptr) -> bool {
    let (mut a, mut b, mut c, mut d) = (0., 0., 0., 0.);
    let mut r = [0f32; 4];                                      // left, top, right, bottom
    if (api.FPDFPage_GetMediaBox)(p, &mut a, &mut b, &mut c, &mut d) == 0 && (api.FPDF_GetPageBoundingBox)(p, r.as_mut_ptr()) != 0 { (api.FPDFPage_SetMediaBox)(p, r[0], r[3], r[2], r[1]); }
    (api.FPDFPage_Flatten)(p, 1) == 1
}
/// That of the build folder, for the tests.
#[cfg(test)]
impl Api { pub fn here() -> Self { Self::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("third_party/pdfium").join(if cfg!(windows) { "pdfium.dll" } else if cfg!(target_os = "macos") { "libpdfium.dylib" } else { "libpdfium.so" })).unwrap() } }
/// PDFium is for one thread at a time: tests that use it wait for each other.
#[cfg(test)]
pub fn alone() -> std::sync::MutexGuard<'static, ()> { static ONE: Mutex<()> = Mutex::new(()); ONE.lock().unwrap_or_else(|e| e.into_inner()) }
enum Job { Words, Cover(First), Scan(PathBuf, usize, Sender<Result<Option<Pic>, ()>>), Open(u64, PathBuf, Option<String>, Option<Guess>, u8), Draw(usize, usize, usize), Read(usize), Thumb(usize, usize, usize), More, Copy(Sender<Option<Vec<u8>>>), Close(Sender<()>), Errand(Errand), Tile(usize, usize, usize, usize), #[cfg(windows)] Print }
/// Takes a picture off the list of those being drawn, however its drawing ends.
struct Done<'a>(&'a (Mutex<Desk>, Condvar), (Kind, usize, usize, usize));
impl Drop for Done<'_> { fn drop(&mut self) { self.0.0.lock().unwrap().now.retain(|n| *n != self.1); } }
fn work(lib: &Path, desk: &(Mutex<Desk>, Condvar), news: &Sender<News>, wake: &dyn Fn()) {
    let Some(api) = Api::load(lib) else { eprintln!("PDFium: {} cannot be loaded", lib.display()); return };
    let (mut doc, mut gen): (Option<Doc>, u64) = (None, 0);
    let mut others: Vec<Doc> = vec![];
    let mut here = PathBuf::new();
    // the file whose words are being read, so far: a few pages at a time, so that nobody waits for it
    let mut book: Option<(PathBuf, PathBuf, Option<Doc>, usize, String)> = None;
    #[cfg(windows)]
    let mut paper: Option<Paper> = None;
    loop {
        let (job, turn, hide) = {
            let mut d = desk.0.lock().unwrap();
            let job =
            loop {
                if let Some(e) = d.errand.take() { break Job::Errand(e); }
                if let Some(t) = d.close.take() { break Job::Close(t); }
                if let Some(t) = d.copy.take() { break Job::Copy(t); }
                if let Some((g, p, w, f, t)) = d.open.take() { break Job::Open(g, p, w, f, t); }
                if doc.is_some() {
                    let now = std::mem::take(&mut d.now);
                    let k = d.want.iter().position(|q| !now.contains(&(Kind::Page, q.0, q.1, q.2)));
                    d.now = now;
                    if let Some(k) = k { let (p, w, h) = d.want.remove(k); d.now.push((Kind::Page, p, w, h)); break Job::Draw(p, w, h); }
                    if std::mem::take(&mut d.more) { break Job::More; }
                    if let Some(k) = d.tiles.iter().position(|q| q.0 != 0 || !d.now.contains(&(Kind::Tile, q.1, q.2, q.3))) { let (s, p, w, h) = d.tiles.remove(k); if s == 0 { d.now.push((Kind::Tile, p, w, h)); } break Job::Tile(s, p, w, h); }
                    // finding asks for every page's words: the small pictures on the screen go between them
                    if let Some(k) = d.thumbs.iter().position(|q| !d.now.contains(&(Kind::Thumb, q.0, q.1, q.2))) { let (p, w, h) = d.thumbs.remove(k); d.now.push((Kind::Thumb, p, w, h)); break Job::Thumb(p, w, h); }
                    if !d.texts.is_empty() { break Job::Read(d.texts.remove(0)); }
                }
                if let Some((p, i, t)) = d.scan.take() { break Job::Scan(p, i, t); }
                if doc.is_none() { if !d.covers.is_empty() { let q = d.covers.remove(0); d.covering = Some(q.clone()); break Job::Cover(q); } if book.is_some() || d.words.is_some() { if book.is_none() { book = d.words.take().map(|w| (w.0, w.1, None, 0, String::new())); } break Job::Words; } }
                #[cfg(windows)]
                {
                    if paper.is_none() { if let Some(p) = d.print.take() { paper = Some(Paper { p, doc: None, done: 0 }); } }
                    if paper.is_some() { break Job::Print; }
                }
                d = desk.1.wait(d).unwrap();
            };
            #[cfg(windows)]
            if let (true, Some(p)) = (d.stop, &mut paper) { p.done = usize::MAX; d.stop = false; }
            let hide: Vec<usize> = if let Job::Draw(p, ..) | Job::Tile(0, p, ..) | Job::Errand(Errand::Picture(p, ..)) = &job { d.hide.1.iter().filter(|h| h.0 == *p).map(|h| h.1).collect() } else { vec![] };
            (job, d.hide.0, hide)
        };
        let tell = |n| { let _ = news.send(n); wake(); };
        match job {
            Job::Open(g, path, password, guess, spin) => {
                gen = g;
                doc = None;
                // its file is let go; it is asked for again
                book = None;
                here.clone_from(&path);
                match Doc::open(&api, &path, password.as_deref()) {
                    Ok(mut d) => {
                        d.spin = spin;
                        let sizes = d.sizes();
                        let first = guess.and_then(|f| f(&sizes));
                        tell(News::Opened { gen, sizes, locked: d.locked(), note: d.note(), form: unsafe { (api.FPDF_GetFormType)(d.doc) } != 0 });
                        if let Some((page, w, h)) = first { if let Some(pic) = d.draw(page, w, h, &[]) { tell(News::Page { gen, page, pic, turn }); } }
                        doc = Some(d);
                    }
                    Err(password) => tell(News::Failed { gen, password }),
                }
            }
            Job::Draw(page, w, h) => {
                // a page that cannot be drawn is a white one: it is not asked for again and again
                let pic = doc.as_ref().and_then(|d| d.draw(page, w, h, &hide)).unwrap_or(Pic { w, h, px: vec![0xff_ffff; w * h] });
                desk.0.lock().unwrap().now.retain(|n| *n != (Kind::Page, page, w, h));
                tell(News::Page { gen, page, pic, turn });
                // its small picture at once, while the page is open
                let small = { let mut d = desk.0.lock().unwrap(); let k = if d.open.is_none() { d.thumbs.iter().position(|t| t.0 == page) } else { None }; k.map(|k| d.thumbs.remove(k)) };
                if let Some((page, w, h)) = small { if let Some(pic) = doc.as_ref().and_then(|d| d.draw(page, w, h, &[])) { tell(News::Thumb { gen, page, pic }); } }
            }
            Job::Thumb(page, w, h) => { let _done = Done(desk, (Kind::Thumb, page, w, h)); if let Some(pic) = doc.as_ref().and_then(|d| d.draw(page, w, h, &[])) { tell(News::Thumb { gen, page, pic }); } }
            #[cfg(windows)]
            Job::Print => {
                let mut p = paper.take().unwrap();
                let all = p.p.list.len();
                match p.next(&api) {
                    Ok(true) => { tell(News::Printed { done: p.done, all, end: None }); paper = Some(p); }
                    r => { drop(p.doc.take()); p.p.job.end(r.is_ok()); if p.p.ours { let _ = std::fs::remove_file(&p.p.path); } tell(News::Printed { done: all, all, end: Some(r.map(|_| ())) }); }
                }
            }
            Job::Tile(src, page, w, h) => {
                let _done = Done(desk, (Kind::Tile, page, w, h));
                let d = if src == 0 { doc.as_ref() } else { others.get(src - 1) };
                if let Some(pic) = d.and_then(|d| d.draw(page, w, h, &hide)) { tell(News::Tile { src, page, pic }); }
            }
            Job::Errand(Errand::Picture(page, w, h, to)) => { let _ = to.send(doc.as_ref().and_then(|d| d.draw(page, w, h, &hide))); }
            Job::Errand(Errand::Alone) => others.clear(),
            Job::Errand(Errand::Add(path, to)) => {
                let r = Doc::open(&api, &path, None).and_then(|d| if d.locked() { Err(true) } else { Ok(d) });
                let _ = to.send(r.map(|d| { let s = Source { sizes: d.sizes(), names: d.names(), marks: d.marks() }; others.push(d); s }));
            }
            Job::Errand(Errand::Edges(l, to)) => { let _ = to.send(l.into_iter().map(|(s, p)| if s == 0 { doc.as_ref() } else { others.get(s - 1) }.and_then(|d| d.edges(p))).collect()); }
            Job::Words => {
                let (path, to, d, page, t) = book.as_mut().unwrap();
                if d.is_none() { *d = Doc::open(&api, path, None).ok(); }
                let (began, n) = (std::time::Instant::now(), d.as_ref().map_or(0, |d| d.sizes().len()));
                while let Some(d) = d.as_ref().filter(|_| *page < n && began.elapsed().as_millis() < 8) { t.extend(crate::plain(d.text(*page).chars.into_iter()).0); t.push('\u{c}'); *page += 1; }
                if *page >= n { let _ = to.parent().map(std::fs::create_dir_all); let _ = std::fs::write(&*to, &*t); let path = path.clone(); book = None; tell(News::Words { path }); }
            }
            Job::Cover((path, wide, when)) => { let pic = cover(&api, &path, wide); tell(News::Cover { path, when, wide, pic }); }
            Job::Scan(path, i, to) => { let _ = to.send(match &doc { Some(d) if here == path => Ok(d.scan(i)), _ => Err(()) }); }
            #[cfg(target_os = "android")]
            Job::Errand(Errand::Flat(bytes, to)) => { let _ = to.send(Doc::of_bytes(&api, bytes).ok().and_then(|d| d.flat())); }
            Job::Errand(Errand::Dark(bytes, n, to)) => { let _ = to.send(Doc::of_bytes(&api, bytes).map(|d| d.dark(n)).unwrap_or_default()); }
            Job::Errand(Errand::Build(files, plan, to)) => { let _ = to.send(build(&api, &files, &plan)); }
            Job::Errand(Errand::Black(bytes, l, to)) => { let _ = to.send(crate::blackout::out(&api, bytes, &l)); }
            Job::Errand(Errand::Unlock(path, password, sure, to)) => {
                let _ = to.send(Doc::open(&api, &path, password.as_deref()).map_err(|_| "open".to_string()).and_then(|d| {
                    // bit 4 of the permissions: the contents may be changed
                    if !sure && unsafe { (api.FPDF_GetDocPermissions)(d.doc) } & 8 == 0 { return Err("owner".into()); }
                    d.write(3).ok_or_else(|| "write".into())                                    // 3: without its security
                }));
            }
            Job::Copy(to) => { let _ = to.send(doc.as_ref().and_then(Doc::copy)); }
            Job::Close(to) => { doc = None; let _ = to.send(()); }
            Job::More => { if let Some(d) = &doc { tell(News::More { gen, names: d.names(), marks: d.marks() }); } }
            Job::Read(page) => { let text = doc.as_ref().map(|d| d.text(page)).unwrap_or_default(); tell(News::Text { gen, page, text }); }
        }
    }
}

/// A printing under way: one page at a call, so that the window's wishes come between.
#[cfg(windows)]
struct Paper<'a> { p: Printing, doc: Option<Doc<'a>>, done: usize }
#[cfg(windows)]
impl<'a> Paper<'a> {
    /// Ok(false): that was the last one.
    fn next(&mut self, api: &'a Api) -> Result<bool, String> {
        if self.done == usize::MAX { return Err("stopped".into()); }
        if self.doc.is_none() {
            let d = Doc::open(api, &self.p.path, self.p.password.as_deref()).map_err(|_| tr("ファイルを読めませんでした").to_string())?;
            if unsafe { (api.FPDF_GetDocPermissions)(d.doc) } & 4 == 0 { return Err("limited".into()); }       // bit 3: printing
            self.doc = Some(d);
            if !self.p.job.begin(&self.p.name) { return Err(tr("プリンターが受け付けませんでした").into()); }
        }
        let Some(&page) = self.p.list.get(self.done) else { return Ok(false) };
        let (d, job) = (self.doc.as_ref().unwrap(), &self.p.job);
        let size = d.size(page);
        let (x, y, w, h, turn) = job.sheet().place(size.0.into(), size.1.into());
        // SAFETY: the printer's context is ours alone; the library has one thread
        unsafe {
            let mut p = (api.FPDF_LoadPage)(d.doc, page as c_int);
            // a form's fields are not drawn with the page: put into it, in this document of our own (1: as for printing)
            if !p.is_null() && (api.FPDF_GetFormType)(d.doc) != 0 && flatten(&api, p) { (api.FPDF_ClosePage)(p); p = (api.FPDF_LoadPage)(d.doc, page as c_int); }
            if p.is_null() { return Err(say!("{} ページを読めませんでした", "page {} could not be read", page + 1)); }
            let ok = job.page(true) && { (api.FPDF_RenderPage)(job.dc(), p, x, y, w, h, turn, 0x801); job.page(false) };      // annotations, for printing
            (api.FPDF_ClosePage)(p);
            if !ok { return Err(tr("プリンターに送れませんでした").into()); }
        }
        self.done += 1;
        Ok(self.done < self.p.list.len())
    }
}

/// The first source in use is changed in place, so that its bookmarks, links and names stay; pages of the others are copied
/// in. What PDFium cannot write (bookmarks, names of pages) and what is left of removed pages: tidy.rs.
pub fn build(api: &Api, files: &[PathBuf], plan: &[Leaf]) -> Result<Vec<u8>, String> {
    let home = plan.iter().map(|q| q.src).min().ok_or("no pages")?;
    let docs: Vec<Option<Doc>> = files.iter().enumerate().map(|(i, f)| if plan.iter().any(|q| q.src == i) { Doc::open(api, f, None).map(Some).map_err(|_| say!("{} を読めませんでした", "{} could not be read", f.display())) } else { Ok(None) }).collect::<Result<_, _>>()?;
    let doc = |i: usize| docs[i].as_ref().unwrap().doc;
    let count = |i: usize| unsafe { (api.FPDF_GetPageCount)(doc(i)) } as usize;
    if plan.iter().any(|q| q.page >= count(q.src)) { return Err("changed".into()); }
    let (base, own) = (doc(home), count(home));
    let mut n = own;
    let mut used = HashSet::new();
    let mut at = vec![];
    // SAFETY: documents and pages of this library, used on its one thread
    unsafe {
        // copies first (from untouched pages), then what is not wanted goes, then the order
        for &Leaf { src, page, .. } in plan {
            if src == home && used.insert(page) { at.push(page); continue; }
            if (api.FPDF_ImportPagesByIndex)(base, doc(src), &(page as c_int), 1, n as c_int) == 0 { return Err(format!("copy {src}/{page}")); }
            at.push(n);
            n += 1;
        }
        let gone: Vec<usize> = (0..own).filter(|i| !used.contains(i)).collect();
        for i in gone.iter().rev() { (api.FPDFPage_Delete)(base, *i as c_int); }
        // each old place less the pages gone before it
        let order: Vec<c_int> = at.iter().map(|i| (i - gone.partition_point(|g| g < i)) as c_int).collect();
        if order.iter().enumerate().any(|(i, v)| *v != i as c_int) && (api.FPDF_MovePages)(base, order.as_ptr(), order.len() as c_ulong, 0) == 0 { return Err("move".into()); }
        for (i, q) in plan.iter().enumerate().filter(|(_, q)| q.turn & 3 != 0 || q.cut != [0.; 4]) {
            let p = (api.FPDF_LoadPage)(base, i as c_int);
            if p.is_null() { return Err(format!("turn {i}")); }
            let was = (api.FPDFPage_GetRotation)(p);
            if q.cut != [0.; 4] {
                // the edges as shown, from the page's own left, bottom, right, top
                let (mut l, mut b, mut r, mut t) = (0f32, 0f32, 0f32, 0f32);
                if (api.FPDFPage_GetCropBox)(p, &mut l, &mut b, &mut r, &mut t) == 0 && (api.FPDFPage_GetMediaBox)(p, &mut l, &mut b, &mut r, &mut t) == 0 { (l, b, r, t) = (0., 0., 612., 792.); }
                let c = q.cut;
                let e = match was & 3 { 1 => [c[1], c[0], c[3], c[2]], 2 => [c[2], c[1], c[0], c[3]], 3 => [c[3], c[2], c[1], c[0]], _ => [c[0], c[3], c[2], c[1]] };
                let (w, h) = (r - l, t - b);
                (api.FPDFPage_SetCropBox)(p, l + e[0] * w, b + e[1] * h, r - e[2] * w, t - e[3] * h);
            }
            (api.FPDFPage_SetRotation)(p, (was + q.turn) & 3);
            (api.FPDF_ClosePage)(p);
        }
    }
    if count(home) != plan.len() { return Err("page count".into()); }
    docs[home].as_ref().unwrap().write(2).ok_or_else(|| "write".into())
}

macro_rules! api { ($($(#[$m:meta])* $name:ident: ($($t:ty),*) $(-> $r:ty)?;)*) => {
    #[allow(non_snake_case)]
    pub struct Api { $($(#[$m])* pub $name: unsafe extern "C" fn($($t),*) $(-> $r)?,)* _lib: libloading::Library }
    impl Api {
        pub fn load(path: &Path) -> Option<Api> {
            // SAFETY: PDFium's own library, its functions as its headers have them
            unsafe {
                let lib = libloading::Library::new(path).ok()?;
                let a = Api { $($(#[$m])* $name: *lib.get(concat!(stringify!($name), "\0").as_bytes()).ok()?,)* _lib: lib };
                (a.FPDF_InitLibrary)();
                // version 2 of the interface to the system's fonts: asked for one by one as they are wanted, not all listed first
                #[cfg(windows)]
                if std::env::var_os("DATSPIN_ALL_FONTS").is_none() { let f = (a.FPDF_GetDefaultSystemFontInfo)(); if !f.is_null() { (a.FPDF_SetSystemFontInfo)(crate::fonts::over(f)); } }
                Some(a)
            }
        }
    }
} }
api! {
    FPDF_InitLibrary: ();
    #[cfg(windows)]
    FPDF_GetDefaultSystemFontInfo: () -> *mut crate::fonts::Info;
    #[cfg(windows)]
    FPDF_SetSystemFontInfo: (*mut crate::fonts::Info);
    FPDF_LoadCustomDocument: (*mut Access, *const c_char) -> Ptr;
    FPDF_GetLastError: () -> c_ulong;
    FPDF_CloseDocument: (Ptr);
    FPDF_GetPageCount: (Ptr) -> c_int;
    FPDF_GetPageSizeByIndexF: (Ptr, c_int, *mut f32) -> c_int;
    FPDF_LoadPage: (Ptr, c_int) -> Ptr;
    FPDF_ClosePage: (Ptr);
    FPDFBitmap_CreateEx: (c_int, c_int, c_int, Ptr, c_int) -> Ptr;
    FPDFBitmap_Destroy: (Ptr);
    FPDF_RenderPageBitmap: (Ptr, Ptr, c_int, c_int, c_int, c_int, c_int, c_int);
    FPDF_PageToDevice: (Ptr, c_int, c_int, c_int, c_int, c_int, f64, f64, *mut c_int, *mut c_int) -> c_int;
    FPDFText_LoadPage: (Ptr) -> Ptr;
    FPDFText_ClosePage: (Ptr);
    FPDFText_CountChars: (Ptr) -> c_int;
    FPDFText_GetUnicode: (Ptr, c_int) -> c_uint;
    FPDFText_GetLooseCharBox: (Ptr, c_int, *mut f32) -> c_int;
    FPDFText_IsGenerated: (Ptr, c_int) -> c_int;
    FPDFText_GetCharAngle: (Ptr, c_int) -> f32;
    FPDFText_GetTextObject: (Ptr, c_int) -> Ptr;
    FPDFTextObj_GetTextRenderMode: (Ptr) -> c_int;
    FPDFPage_CountObjects: (Ptr) -> c_int;
    FPDFPage_GetObject: (Ptr, c_int) -> Ptr;
    FPDFPageObj_GetType: (Ptr) -> c_int;
    FPDFPageObj_GetBounds: (Ptr, *mut f32, *mut f32, *mut f32, *mut f32) -> c_int;
    FPDFImageObj_GetImagePixelSize: (Ptr, *mut c_uint, *mut c_uint) -> c_int;
    FPDFLink_Enumerate: (Ptr, *mut c_int, *mut Ptr) -> c_int;
    FPDFLink_GetAnnotRect: (Ptr, *mut f32) -> c_int;
    FPDFLink_GetDest: (Ptr, Ptr) -> Ptr;
    FPDFLink_GetAction: (Ptr) -> Ptr;
    FPDFAction_GetType: (Ptr) -> c_ulong;
    FPDFAction_GetDest: (Ptr, Ptr) -> Ptr;
    FPDFAction_GetURIPath: (Ptr, Ptr, *mut u8, c_ulong) -> c_ulong;
    FPDFDest_GetDestPageIndex: (Ptr, Ptr) -> c_int;
    FPDFDest_GetLocationInPage: (Ptr, *mut c_int, *mut c_int, *mut c_int, *mut f32, *mut f32, *mut f32) -> c_int;
    FPDFBookmark_GetFirstChild: (Ptr, Ptr) -> Ptr;
    FPDFBookmark_GetNextSibling: (Ptr, Ptr) -> Ptr;
    FPDFBookmark_GetTitle: (Ptr, *mut u16, c_ulong) -> c_ulong;
    FPDFBookmark_GetDest: (Ptr, Ptr) -> Ptr;
    FPDFBookmark_GetAction: (Ptr) -> Ptr;
    FPDFPage_GetAnnotCount: (Ptr) -> c_int;
    FPDFPage_GetAnnot: (Ptr, c_int) -> Ptr;
    FPDFPage_CloseAnnot: (Ptr);
    FPDFAnnot_GetSubtype: (Ptr) -> c_int;
    FPDFAnnot_GetFlags: (Ptr) -> c_int;
    FPDFAnnot_SetFlags: (Ptr, c_int) -> c_int;
    FPDFAnnot_GetRect: (Ptr, *mut f32) -> c_int;
    FPDFAnnot_GetStringValue: (Ptr, *const c_char, *mut u16, c_ulong) -> c_ulong;
    FPDF_GetSecurityHandlerRevision: (Ptr) -> c_int;
    #[cfg(windows)]
    FPDF_RenderPage: (Ptr, Ptr, c_int, c_int, c_int, c_int, c_int, c_int);
    FPDF_GetFormType: (Ptr) -> c_int;
    FPDF_GetMetaText: (Ptr, *const c_char, *mut u16, c_ulong) -> c_ulong;
    FPDFDOC_InitFormFillEnvironment: (Ptr, Ptr) -> Ptr;
    FPDFDOC_ExitFormFillEnvironment: (Ptr);
    FORM_OnBeforeClosePage: (Ptr, Ptr);
    FPDF_FFLDraw: (Ptr, Ptr, Ptr, c_int, c_int, c_int, c_int, c_int, c_int);
    #[cfg_attr(not(windows), allow(dead_code))]
    #[allow(dead_code)]
    FPDFPage_SetMediaBox: (Ptr, f32, f32, f32, f32);
    #[allow(dead_code)]
    FPDF_GetPageBoundingBox: (Ptr, *mut f32) -> c_int;
    #[allow(dead_code)]
    FPDFPage_Flatten: (Ptr, c_int) -> c_int;
    FPDF_GetDocPermissions: (Ptr) -> c_ulong;
    FPDF_ImportPagesByIndex: (Ptr, Ptr, *const c_int, c_ulong, c_int) -> c_int;
    FPDFPage_Delete: (Ptr, c_int);
    FPDF_MovePages: (Ptr, *const c_int, c_ulong, c_int) -> c_int;
    FPDFPage_GetRotation: (Ptr) -> c_int;
    FPDFPage_GetCropBox: (Ptr, *mut f32, *mut f32, *mut f32, *mut f32) -> c_int;
    FPDFPage_GetMediaBox: (Ptr, *mut f32, *mut f32, *mut f32, *mut f32) -> c_int;
    FPDFPage_SetCropBox: (Ptr, f32, f32, f32, f32);
    FPDFPage_SetRotation: (Ptr, c_int);
    FPDF_SaveAsCopy: (Ptr, *mut Writer, c_ulong) -> c_int;
    FPDF_GetPageLabel: (Ptr, c_int, *mut u16, c_ulong) -> c_ulong;
}

#[repr(C)]
pub struct Writer { version: c_int, put: unsafe extern "C" fn(*mut Writer, *const u8, c_ulong) -> c_int, to: Vec<u8> }
unsafe extern "C" fn put(w: *mut Writer, p: *const u8, n: c_ulong) -> c_int { unsafe { (*w).to.extend_from_slice(std::slice::from_raw_parts(p, n as usize)); } 1 }
/// The file, read by PDFium in the parts it needs.
#[repr(C)]
pub struct Access { len: c_ulong, get: unsafe extern "C" fn(Ptr, c_ulong, *mut u8, c_ulong) -> c_int, param: Ptr }
unsafe extern "C" fn read(f: Ptr, at: c_ulong, to: *mut u8, n: c_ulong) -> c_int {
    use std::io::{Read, Seek, SeekFrom};
    let f = unsafe { &mut *f.cast::<std::fs::File>() };
    #[allow(clippy::unnecessary_cast)]
    let ok = f.seek(SeekFrom::Start(at as u64)).is_ok() && f.read_exact(unsafe { std::slice::from_raw_parts_mut(to, n as usize) }).is_ok();
    c_int::from(ok)
}
unsafe extern "C" fn read_held(f: Ptr, at: c_ulong, to: *mut u8, n: c_ulong) -> c_int {
    let b = unsafe { &*f.cast::<Vec<u8>>() };
    #[allow(clippy::unnecessary_cast)]
    let part = (at as usize).checked_add(n as usize).and_then(|end| b.get(at as usize..end));
    if let Some(p) = part { unsafe { std::ptr::copy_nonoverlapping(p.as_ptr(), to, p.len()); } }
    c_int::from(part.is_some())
}
/// Where a document is read from: a file, or bytes in memory.
enum From { File(#[allow(dead_code)] Box<std::fs::File>), #[allow(clippy::box_collection)] Bytes(#[allow(dead_code)] Box<Vec<u8>>) }
pub struct Doc<'a> { pub api: &'a Api, pub doc: Ptr, _from: From, _access: Box<Access>,
    /// quarter turns for looking only, and the pages that have them already
    pub spin: u8, spun: std::cell::RefCell<HashSet<usize>>,
    /// what PDFium wants for drawing the fields of a form (made at the first drawing), and the block it was told of:
    /// FPDF_FORMFILLINFO, version 1, with none of its functions
    form: std::cell::OnceCell<Ptr>, told: Box<[usize; 64]>,
    /// the pages drawn last stay open, the newest at the end: their pictures are unpacked already (a JPEG 2000 page again in 8 ms
    /// and not 140)
    held: std::cell::RefCell<Vec<(usize, Ptr)>> }
const HELD: usize = 3;
impl Drop for Doc<'_> { fn drop(&mut self) { unsafe { for (_, p) in self.held.take() { self.shut(p); } if let Some(f) = self.form.get().filter(|f| !f.is_null()) { (self.api.FPDFDOC_ExitFormFillEnvironment)(*f); } (self.api.FPDF_CloseDocument)(self.doc) } } }
impl<'a> Doc<'a> {
    /// Err(true): it wants a password, or another one.
    pub fn open(api: &'a Api, path: &Path, password: Option<&str>) -> Result<Doc<'a>, bool> {
        let mut file = Box::new(std::fs::File::open(path).map_err(|_| false)?);
        let len = c_ulong::try_from(file.metadata().map_err(|_| false)?.len()).map_err(|_| false)?;
        let access = Box::new(Access { len, get: read, param: std::ptr::from_mut(&mut *file).cast() });
        Self::load(api, access, From::File(file), password)
    }
    pub fn of_bytes(api: &'a Api, bytes: Vec<u8>) -> Result<Doc<'a>, bool> {
        let mut b = Box::new(bytes);
        let len = c_ulong::try_from(b.len()).map_err(|_| false)?;
        let access = Box::new(Access { len, get: read_held, param: std::ptr::from_mut(&mut *b).cast() });
        Self::load(api, access, From::Bytes(b), None)
    }
    fn load(api: &'a Api, mut access: Box<Access>, from: From, password: Option<&str>) -> Result<Doc<'a>, bool> {
        let word = password.and_then(|p| CString::new(p).ok());
        // SAFETY: what is read from and access live as long as the document
        let doc = unsafe { (api.FPDF_LoadCustomDocument)(&mut *access, word.as_ref().map_or(std::ptr::null(), |w| w.as_ptr())) };
        if doc.is_null() { return Err(unsafe { (api.FPDF_GetLastError)() } == 4); }
        Ok(Doc { api, doc, _from: from, _access: access, spin: 0, spun: Default::default(), form: Default::default(), told: Box::new({ let mut t = [0; 64]; t[0] = 1; t }), held: Default::default() })
    }
    fn sizes(&self) -> Vec<(f32, f32)> {
        (0..unsafe { (self.api.FPDF_GetPageCount)(self.doc) }).map(|i| self.size(i as usize)).collect()
    }
    /// A page to work on, turned as wanted.
    pub unsafe fn page(&self, i: usize) -> Ptr {
        unsafe {
            let p = (self.api.FPDF_LoadPage)(self.doc, i as c_int);
            if !p.is_null() && self.spin != 0 && self.spun.borrow_mut().insert(i) { (self.api.FPDFPage_SetRotation)(p, ((self.api.FPDFPage_GetRotation)(p) + c_int::from(self.spin)) & 3); }
            p
        }
    }
    /// A page that stays open for the next drawing.
    pub unsafe fn hold(&self, i: usize) -> Ptr {
        let mut l = self.held.borrow_mut();
        let p = match l.iter().position(|h| h.0 == i) { Some(k) => l.remove(k).1, None => unsafe { self.page(i) } };
        if p.is_null() { return p; }
        l.push((i, p));
        if l.len() > HELD { let (_, old) = l.remove(0); unsafe { self.shut(old); } }
        p
    }
    unsafe fn shut(&self, p: Ptr) { unsafe { if let Some(f) = self.form.get().filter(|f| !f.is_null()) { (self.api.FORM_OnBeforeClosePage)(*f, p); } (self.api.FPDF_ClosePage)(p); } }
    pub fn size(&self, i: usize) -> (f32, f32) {
        let s = self.own_size(i);
        if self.spin & 1 == 1 && !self.spun.borrow().contains(&i) { (s.1, s.0) } else { s }
    }
    fn own_size(&self, i: usize) -> (f32, f32) {
            let mut s = [0f32; 2];
            let ok = unsafe { (self.api.FPDF_GetPageSizeByIndexF)(self.doc, i as c_int, s.as_mut_ptr()) };
            if ok != 0 && s[0] >= 1. && s[1] >= 1. { (s[0], s[1]) } else { (612., 792.) }
    }
    /// A page for having its letters read: 300 dots an inch, without marks. None: it has words.
    fn scan(&self, i: usize) -> Option<Pic> {
        if self.text(i).chars.iter().filter(|c| c.is_alphanumeric()).count() >= 20 { return None; }
        let z = self.size(i);
        let k = (300. / 72f32).min(5000. / z.0.max(z.1));
        // SAFETY: an open document and a page of it
        let marks: Vec<usize> = unsafe { let p = self.hold(i); if p.is_null() { return None; } (0..(self.api.FPDFPage_GetAnnotCount)(p).max(0) as usize).collect() };
        let q = self.draw(i, ((z.0 * k) as usize).max(1), ((z.1 * k) as usize).max(1), &marks)?;
        // nothing on it
        let (mut lo, mut hi) = (255, 0);
        for p in q.px.iter().step_by(7) { let g = p >> 8 & 255; lo = lo.min(g); hi = hi.max(g); }
        (hi - lo > 40).then_some(q)
    }
    /// The pages on which light figures are read better than dark ones, where these numbers come.
    pub fn dark(&self, n: crate::press::Numbers) -> Vec<usize> {
        // SAFETY: an open document
        let all = unsafe { (self.api.FPDF_GetPageCount)(self.doc) } as usize;
        (0..all).filter(|&i| n.of(i, all).is_some_and(|t| {
            let z = self.size(i);
            let k = 240. / z.0.max(z.1);
            let (w, h) = (((z.0 * k) as usize).max(1), ((z.1 * k) as usize).max(1));
            let Some(q) = self.draw(i, w, h, &[]) else { return false };
            let b = crate::marks::figures(z, n.place, t.chars().count());
            let f = |v: f32, n: usize| ((v * n as f32) as usize).min(n - 1);
            let l: Vec<u32> = (f(b[1], h)..=f(b[3], h)).flat_map(|y| (f(b[0], w)..=f(b[2], w)).map(move |x| y * w + x)).map(|i| { let p = q.px[i]; ((p >> 16 & 255) * 54 + (p >> 8 & 255) * 183 + (p & 255) * 19) / 256 }).collect();
            // there the contrast with both is the same
            l.iter().sum::<u32>() < 122 * l.len() as u32
        })).collect()
    }
    /// How far the print is from the left, top, right and bottom edge. None: an empty page.
    fn edges(&self, page: usize) -> Option<[f32; 4]> {
        let z = self.size(page);
        let k = 700. / z.0.max(z.1);
        let (w, h) = (((z.0 * k) as usize).max(1), ((z.1 * k) as usize).max(1));
        let q = self.draw(page, w, h, &[])?;
        // rows and columns with more than a speck in them; the rim (shadows of a scan) does not count
        let dark = |i: usize| { let p = q.px[i]; (p >> 16 & 255) + (p >> 8 & 255) + (p & 255) < 3 * 170 };
        let (mx, my) = (w / 60, h / 60);
        let rows: Vec<bool> = (0..h).map(|y| (my..h - my).contains(&y) && (mx..w - mx).filter(|x| dark(y * w + x)).count() > 1).collect();
        let cols: Vec<bool> = (0..w).map(|x| (mx..w - mx).contains(&x) && (my..h - my).filter(|y| dark(y * w + x)).count() > 1).collect();
        // two next to each other
        let first = |l: &[bool]| l.windows(2).position(|a| a[0] && a[1]);
        let last = |l: &[bool]| l.windows(2).rposition(|a| a[0] && a[1]).map(|i| i + 2);
        Some([first(&cols)? as f32 / w as f32, first(&rows)? as f32 / h as f32, 1. - last(&cols)? as f32 / w as f32, 1. - last(&rows)? as f32 / h as f32])
    }
    /// Null: no form.
    fn form(&self) -> Ptr { *self.form.get_or_init(|| unsafe { if (self.api.FPDF_GetFormType)(self.doc) == 0 { std::ptr::null_mut() } else { (self.api.FPDFDOC_InitFormFillEnvironment)(self.doc, self.told.as_ptr().cast_mut().cast()) } }) }
    /// Protected: opened with a password, or limited in what may be done with it.
    fn locked(&self) -> bool { unsafe { (self.api.FPDF_GetSecurityHandlerRevision)(self.doc) != -1 } }
    /// Made here, to write on (note.rs).
    pub fn note(&self) -> bool { [crate::note::CREATOR, crate::note::CREATOR_OLD].contains(&&*Self::words(|b, n| unsafe { (self.api.FPDF_GetMetaText)(self.doc, c"Creator".as_ptr(), b, n) })) }
    /// A copy with all marks and form fields drawn into the pages: Android's printing leaves annotations out. None: there is nothing to draw in.
    #[cfg(any(test, target_os = "android"))]
    pub fn flat(&self) -> Option<Vec<u8>> {
        let mut any = false;
        for i in 0..self.sizes().len() {
            // SAFETY: a page of the open document; 1: as it is printed
            unsafe { let p = self.hold(i); if !p.is_null() && (self.api.FPDFPage_GetAnnotCount)(p) > 0 { any |= flatten(self.api, p); } }
        }
        if any { self.write(2) } else { None }
    }
    pub fn copy(&self) -> Option<Vec<u8>> { self.write(2) }                      // 2: not as an update
    fn write(&self, how: c_ulong) -> Option<Vec<u8>> {
        let mut w = Writer { version: 1, put, to: vec![] };
        (unsafe { (self.api.FPDF_SaveAsCopy)(self.doc, &mut w, how) } != 0).then_some(w.to)
    }
    /// What a reader made on a page: not links (2), pop-up windows (16), form fields (20), nor what is hidden.
    unsafe fn annots(&self, p: Ptr, at: &dyn Fn(f32, f32) -> (f32, f32)) -> Vec<Annot> {
        let a = self.api;
        let mut out = vec![];
        unsafe {
            for i in 0..(a.FPDFPage_GetAnnotCount)(p).min(20_000) {
                let n = (a.FPDFPage_GetAnnot)(p, i);
                if n.is_null() { continue; }
                let (kind, mut r) = ((a.FPDFAnnot_GetSubtype)(n), [0f32; 4]);
                if ![0, 2, 16, 20].contains(&kind) && (a.FPDFAnnot_GetFlags)(n) & 2 == 0 && (a.FPDFAnnot_GetRect)(n, r.as_mut_ptr()) != 0 {
                    let (p, q) = (at(r[0], r[1]), at(r[2], r[3]));
                    let get = |k: &std::ffi::CStr| Self::words(|b, z| (a.FPDFAnnot_GetStringValue)(n, k.as_ptr(), b, z));
                    out.push(Annot { i: i as usize, kind, area: [p.0.min(q.0), p.1.min(q.1), p.0.max(q.0), p.1.max(q.1)], words: get(c"Contents"), own: Some(get(c"DatspinPDF")).filter(|s| !s.is_empty()).unwrap_or_else(|| get(c"SaitenPDF")), when: get(c"M") });
                }
                (a.FPDFPage_CloseAnnot)(n);
            }
        }
        out
    }
    pub fn draw(&self, page: usize, w: usize, h: usize, hide: &[usize]) -> Option<Pic> {
        let a = self.api;
        let mut px = crate::paint::white(w * h);
        unsafe {
            let p = self.hold(page);
            if p.is_null() { return None; }
            // hidden for this drawing only, by their flag
            let flags: Vec<(c_int, c_int)> = hide.iter().map(|&i| {
                let n = (a.FPDFPage_GetAnnot)(p, i as c_int);
                if n.is_null() { return (-1, 0); }
                let f = (a.FPDFAnnot_GetFlags)(n);
                (a.FPDFAnnot_SetFlags)(n, f | 2);
                (a.FPDFPage_CloseAnnot)(n);
                (i as c_int, f)
            }).collect();
            let b = (a.FPDFBitmap_CreateEx)(w as c_int, h as c_int, 3, px.as_mut_ptr().cast(), (w * 4) as c_int);      // 3: BGRx
            if !b.is_null() {
                (a.FPDF_RenderPageBitmap)(b, p, 0, 0, w as c_int, h as c_int, 0, 1);
                let f = self.form();
                if !f.is_null() { (a.FPDF_FFLDraw)(f, b, p, 0, 0, w as c_int, h as c_int, 0, 1); }
                (a.FPDFBitmap_Destroy)(b);
            }
            for (i, f) in flags { let n = (a.FPDFPage_GetAnnot)(p, i); if !n.is_null() { (a.FPDFAnnot_SetFlags)(n, f); (a.FPDFPage_CloseAnnot)(n); } }
        }
        Some(Pic { w, h, px })
    }
    /// A string from a function that tells its length in bytes first (UTF-16, a 0 at its end).
    fn words(f: impl Fn(*mut u16, c_ulong) -> c_ulong) -> String {
        let n = f(std::ptr::null_mut(), 0);
        if !(3..1 << 24).contains(&n) { return String::new(); }
        let mut b = vec![0u16; n as usize / 2 + 1];
        f(b.as_mut_ptr(), n);
        String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
    }
    fn names(&self) -> Vec<String> {
        let n = unsafe { (self.api.FPDF_GetPageCount)(self.doc) };
        let l: Vec<String> = (0..n).map(|i| Self::words(|p, k| unsafe { (self.api.FPDF_GetPageLabel)(self.doc, i, p, k) })).collect();
        if l.iter().enumerate().all(|(i, s)| s.is_empty() || *s == (i + 1).to_string()) { vec![] } else { l }
    }
    fn marks(&self) -> Vec<Mark> {
        let a = self.api;
        let mut out = vec![];
        // (the next one, how deep); a broken file may lead round in a circle
        let mut stack = vec![(unsafe { (a.FPDFBookmark_GetFirstChild)(self.doc, std::ptr::null_mut()) }, 0)];
        while let Some((b, deep)) = stack.pop() {
            if b.is_null() || out.len() >= 5000 || deep > 30 { continue; }
            let words = Self::words(|p, n| unsafe { (a.FPDFBookmark_GetTitle)(b, p, n) });
            let goes = unsafe { self.goes((a.FPDFBookmark_GetDest)(self.doc, b), || (a.FPDFBookmark_GetAction)(b)) };
            out.push(Mark { deep, words, goes });
            unsafe { stack.push(((a.FPDFBookmark_GetNextSibling)(self.doc, b), deep)); stack.push(((a.FPDFBookmark_GetFirstChild)(self.doc, b), deep + 1)); }
        }
        out
    }
    unsafe fn goes(&self, dest: Ptr, action: impl Fn() -> Ptr) -> Option<Goes> {
        let a = self.api;
        unsafe {
            if !dest.is_null() { return self.place(dest); }
            let act = action();
            if act.is_null() { return None; }
            match (a.FPDFAction_GetType)(act) {
                1 => { let d = (a.FPDFAction_GetDest)(self.doc, act); if d.is_null() { None } else { self.place(d) } }
                3 => {
                    let n = (a.FPDFAction_GetURIPath)(self.doc, act, std::ptr::null_mut(), 0);
                    if !(2..1 << 16).contains(&n) { return None; }
                    let mut b = vec![0u8; n as usize];
                    (a.FPDFAction_GetURIPath)(self.doc, act, b.as_mut_ptr(), n);
                    b.pop();
                    Some(Goes::Web(String::from_utf8_lossy(&b).into_owned()))
                }
                _ => None,
            }
        }
    }
    unsafe fn place(&self, dest: Ptr) -> Option<Goes> {
        let a = self.api;
        unsafe {
            let page = usize::try_from((a.FPDFDest_GetDestPageIndex)(self.doc, dest)).ok()?;
            let ((mut hx, mut hy, mut hz), (mut x, mut y, mut z)) = ((0, 0, 0), (0f32, 0f32, 0f32));
            if (a.FPDFDest_GetLocationInPage)(dest, &mut hx, &mut hy, &mut hz, &mut x, &mut y, &mut z) == 0 || hy == 0 { return Some(Goes::Page(page, None)); }
            let p = self.page(page);
            if p.is_null() { return Some(Goes::Page(page, None)); }
            let (mut u, mut v) = (0, 0);
            (a.FPDF_PageToDevice)(p, 0, 0, 10_000, 10_000, 0, if hx != 0 { x.into() } else { 0. }, y.into(), &mut u, &mut v);
            (a.FPDF_ClosePage)(p);
            Some(Goes::Page(page, Some((v as f32 / 10_000.).clamp(0., 1.))))
        }
    }
    pub fn text(&self, page: usize) -> Text {
        let a = self.api;
        let mut out = Text::default();
        unsafe {
            let p = self.page(page);
            if p.is_null() { return out; }
            const K: i32 = 100_000;
            let at = |x: f32, y: f32| { let (mut u, mut v) = (0, 0); (a.FPDF_PageToDevice)(p, 0, 0, K, K, 0, x.into(), y.into(), &mut u, &mut v); (u as f32 / K as f32, v as f32 / K as f32) };
            { let (o, u, v) = (at(0., 0.), at(1000., 0.), at(0., 1000.)); out.map = [(u.0 - o.0) / 1000., (u.1 - o.1) / 1000., (v.0 - o.0) / 1000., (v.1 - o.1) / 1000., o.0, o.1]; }
            let (mut n, mut link) = (0, std::ptr::null_mut());
            while (a.FPDFLink_Enumerate)(p, &mut n, &mut link) != 0 && out.links.len() < 5000 {
                let mut r = [0f32; 4];
                if (a.FPDFLink_GetAnnotRect)(link, r.as_mut_ptr()) == 0 { continue; }
                let (p, q) = (at(r[0], r[1]), at(r[2], r[3]));
                if let Some(g) = self.goes((a.FPDFLink_GetDest)(self.doc, link), || (a.FPDFLink_GetAction)(link)) { out.links.push(([p.0.min(q.0), p.1.min(q.1), p.0.max(q.0), p.1.max(q.1)], g)); }
            }
            out.notes = self.annots(p, &at);
            let t = (a.FPDFText_LoadPage)(p);
            if !t.is_null() {
                for i in 0..(a.FPDFText_CountChars)(t) {
                    let c = char::from_u32((a.FPDFText_GetUnicode)(t, i)).filter(|c| *c != '\u{fffe}').unwrap_or('\0');
                    let mut r = [0f32; 4];                                     // left, top, right, bottom
                    let b = if (a.FPDFText_GetLooseCharBox)(t, i, r.as_mut_ptr()) != 0 {
                        let (p, q) = (at(r[0], r[1]), at(r[2], r[3]));
                        [p.0.min(q.0), p.1.min(q.1), p.0.max(q.0), p.1.max(q.1)]
                    } else { [0.; 4] };
                    // a letter beyond the first 65536 (those of mathematics) may come in two halves
                    let c = match (out.half.take(), (a.FPDFText_GetUnicode)(t, i)) { (Some(h), l @ 0xdc00..=0xdfff) => { if let Some(p) = out.chars.last_mut() { *p = char::from_u32(0x10000 + ((h - 0xd800) << 10) + (l - 0xdc00)).unwrap_or('\0'); } '\0' } (_, h @ 0xd800..=0xdbff) => { out.half = Some(h); c } _ => c };
                    out.chars.push(c);
                    out.boxes.push(b);
                }
                (a.FPDFText_ClosePage)(t);
            }
            (a.FPDF_ClosePage)(p);
        }
        out
    }
}
#[cfg(test)]
mod flat {
    use super::*;
    #[test]
    fn marks_become_part_of_the_page() {
        let _alone = alone();
        let api = Api::here();
        use lopdf::{dictionary, Dictionary, Document, Object, Stream};
        let mut d = Document::with_version("1.7");
        let up = d.new_object_id();
        let ap = d.add_object(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 50.into(), 50.into()] }, b"1 0 0 rg 0 0 50 50 re f".to_vec()));
        let mark = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Square", "F" => 4, "Rect" => vec![50.into(), 50.into(), 100.into(), 100.into()], "AP" => dictionary! { "N" => ap } });
        let c = d.add_object(Stream::new(Dictionary::new(), b"0 0 1 rg 0 0 20 20 re f".to_vec()));
        let kids: Vec<Object> = vec![d.add_object(dictionary! { "Type" => "Page", "Parent" => up, "Contents" => c, "Annots" => vec![mark.into()] }).into(), d.add_object(dictionary! { "Type" => "Page", "Parent" => up, "Contents" => c }).into()];
        d.set_object(up, dictionary! { "Type" => "Pages", "Count" => 2, "Kids" => kids, "MediaBox" => vec![0.into(), 0.into(), 200.into(), 200.into()] });
        let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => up });
        d.trailer.set("Root", root);
        let mut b = vec![]; d.save_to(&mut b).unwrap();
        let open = |b| Doc::of_bytes(&api, b).unwrap_or_else(|_| panic!());
        let (was, new) = (open(b.clone()), open(open(b).flat().unwrap()));
        // SAFETY: a page of an open document
        assert_eq!(unsafe { (api.FPDFPage_GetAnnotCount)(new.hold(0)) }, 0);
        assert_eq!(new.size(0), (200., 200.));
        for i in 0..2 { assert!(was.draw(i, 200, 200, &[]).unwrap().px == new.draw(i, 200, 200, &[]).unwrap().px, "page {i}"); }
        assert!(new.flat().is_none(), "nothing is left to draw in");
    }
}
