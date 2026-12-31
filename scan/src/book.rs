//! A scanned book in, one that is easier to read out: every scan looked at, the whole planned, the pages made and written into a
//! PDF one after the other. (Refolio's book.py.) Where the scans come from is the caller's (Source); letters to search for are put
//! on the pages later, by Datspin PDF's own reading.
use crate::geometry::Maps;
use crate::illum::{clean, has_colour, is_grey, view, view_colour};
use crate::img::{box_of, grey, rows, shrink, Grey, Real};
use crate::layout::{analyse, analyse_overhead, cut, plan, put, Ask, Book, Choice, Place, Scan, Want, HAND_ON_PRINT, SPREAD_ASPECT};
use crate::sv600::{hand, is_overhead, without_hand};
use crate::tidy::tidy;
use flate2::{write::ZlibEncoder, Compression};
use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::{Condvar, Mutex};
use std::thread;

type Res<T> = Result<T, String>;
fn err(e: impl std::fmt::Display) -> String { e.to_string() }

/// Of a page of the source: its size in points before it is turned, and by how many degrees it is shown turned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paper { pub w: f64, pub h: f64, pub turned: i32 }
impl Paper {
    /// As it is shown.
    fn shown(&self) -> (f64, f64) { if self.turned.rem_euclid(180) == 0 { (self.w, self.h) } else { (self.h, self.w) } }
}
pub trait Source: Sync {
    fn papers(&self) -> &[Paper];
    /// The scan of a page with the dots it was stored with, turned as it is shown (layout::orient); one value a dot, or blue, green, red.
    fn picture(&self, page: usize) -> Res<Grey>;
    /// Stored in black and white only: there is nothing to make better, and it stays so.
    fn bits(&self, page: usize) -> bool;
    /// How many dots wide the one picture is that the page is made of, when there is just one.
    fn dots(&self, _page: usize) -> Option<usize> { None }
}
#[derive(Clone, Copy, Debug)]
pub struct Options<'a> {
    pub split: Choice, pub dewarp: Choice, /** spreads scanned from above on a black ground */ pub overhead: Choice, pub want: Want<'a>,
    /** false: each scan stays a page as it is, only its light changes */ pub layout: bool,
    /** the grain only blurred: twice as fast */ pub fast: bool,
    /** grey pages in four tones, a third of the size */ pub compact: bool, pub quality: u8,
    /** pages at a time, 0.6 GB each at 600 dpi (each uses several cores by itself); 0: up to four */ pub workers: usize,
}
impl Default for Options<'_> { fn default() -> Self { Options { split: Choice::Auto, dewarp: Choice::Auto, overhead: Choice::Auto, want: Want::default(), layout: true, fast: false, compact: true, quality: 80, workers: 0 } } }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage { /** the scans are looked at */ Look, /** the pages are made */ Make }

/// How a page is stored in the PDF.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Bits, Tones, Grey, Colour }
#[derive(Clone, Debug)]
pub struct Stored { pub w: usize, pub h: usize, pub kind: Kind, pub data: Vec<u8> }

fn packed(v: &[u8], level: u32) -> Vec<u8> { let mut z = ZlibEncoder::new(Vec::new(), Compression::new(level)); z.write_all(v).expect("memory"); z.finish().expect("memory") }
/// Rows of so many bits a dot, the first dot in the highest bits.
fn in_bits(g: &Grey, bits: usize, f: impl Fn(u8) -> u8 + Sync) -> Vec<u8> {
    let each = 8 / bits;
    let n = g.w.div_ceil(each);
    let mut o = vec![0u8; n * g.h];
    rows(&mut o, n, |y, r| for (d, s) in r.iter_mut().zip(g.row(y).chunks(each)) { *d = s.iter().enumerate().fold(0, |a, (i, v)| a | f(*v) << (8 - bits * (i + 1))); });
    o
}
/// Black, white and two greys, four dots in a byte.
pub fn tones(g: &Grey) -> Vec<u8> { in_bits(g, 2, |v| ((u16::from(v) * 3 + 127) / 255) as u8) }
/// Smooth grey over more than a speck of the page: a photograph, which four tones would spoil.
pub fn photo(g: &Grey) -> bool {
    let f = (g.w / 600).max(1);
    let s = if f > 1 { shrink(g, g.w / f, g.h / f) } else { g.clone() };
    let m = box_of(&s.map(|v| u8::from(v > 40 && v < 215)), 5, 5, false);
    m.px.iter().map(|v| usize::from(*v)).sum::<usize>() as f64 / m.px.len() as f64 > 0.005
}
pub fn store(g: &Grey, quality: u8, compact: bool, fast: bool) -> Res<Stored> {
    let (w, h) = (g.w, g.h);
    // paper is white and ink black already: 0, 85, 170, 255 look the same
    if compact && g.c == 1 && !photo(g) { return Ok(Stored { w, h, kind: Kind::Tones, data: packed(&tones(g), if fast { 6 } else { 9 }) }); }
    let side = |n: usize| u16::try_from(n).map_err(err);
    let mut data = vec![];
    let e = jpeg_encoder::Encoder::new(&mut data, quality);
    let kind = if g.c == 1 { Kind::Grey } else { Kind::Colour };
    e.encode(&g.px, side(w)?, side(h)?, if g.c == 1 { jpeg_encoder::ColorType::Luma } else { jpeg_encoder::ColorType::Bgr }).map_err(err)?;
    Ok(Stored { w, h, kind, data })
}
fn store_bits(g: &Grey) -> Stored { let g = if g.c == 1 { g.clone() } else { grey(g) }; Stored { w: g.w, h: g.h, kind: Kind::Bits, data: packed(&in_bits(&g, 1, |v| u8::from(v >= 128)), 9) } }

/// A PDF with one picture on each page, written as the pages come.
pub struct Writer<W: Write> { to: W, at: u64, places: Vec<u64>, pages: Vec<usize> }
impl<W: Write> Writer<W> {
    pub fn new(to: W) -> Res<Self> {
        let mut o = Writer { to, at: 0, places: vec![0, 0], pages: vec![] };
        o.put(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")?;
        o.object(1, &[b"<< /Type /Catalog /Pages 2 0 R >>"])?;
        Ok(o)
    }
    fn put(&mut self, b: &[u8]) -> Res<()> { self.to.write_all(b).map_err(err)?; self.at += b.len() as u64; Ok(()) }
    fn object(&mut self, n: usize, parts: &[&[u8]]) -> Res<()> {
        self.places[n - 1] = self.at;
        self.put(format!("{n} 0 obj\n").as_bytes())?;
        for p in parts { self.put(p)?; }
        self.put(b"\nendobj\n")
    }
    fn next(&mut self, parts: &[&[u8]]) -> Res<usize> { self.places.push(0); let n = self.places.len(); self.object(n, parts)?; Ok(n) }
    pub fn page(&mut self, s: &Stored, p: &Paper) -> Res<()> {
        let (space, bits, filter) = match s.kind { Kind::Bits => ("Gray", 1, "Flate"), Kind::Tones => ("Gray", 2, "Flate"), Kind::Grey => ("Gray", 8, "DCT"), Kind::Colour => ("RGB", 8, "DCT") };
        let head = format!("<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /Device{space} /BitsPerComponent {bits} /Filter /{filter}Decode /Length {} >>\nstream\n", s.w, s.h, s.data.len());
        let image = self.next(&[head.as_bytes(), &s.data, b"\nendstream"])?;
        let draw = format!("q {:.2} 0 0 {:.2} 0 0 cm /Im0 Do Q", p.w, p.h);
        let content = self.next(&[format!("<< /Length {} >>\nstream\n{draw}\nendstream", draw.len()).as_bytes()])?;
        let page = self.next(&[format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Rotate {} /Resources << /XObject << /Im0 {image} 0 R >> >> /Contents {content} 0 R >>", p.w, p.h, p.turned).as_bytes()])?;
        self.pages.push(page);
        Ok(())
    }
    pub fn done(mut self) -> Res<W> {
        let kids: Vec<String> = self.pages.iter().map(|k| format!("{k} 0 R")).collect();
        self.object(2, &[format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), kids.len()).as_bytes()])?;
        let (at, n) = (self.at, self.places.len() + 1);
        let l: String = self.places.iter().map(|p| format!("{p:010} 00000 n \n")).collect();
        self.put(format!("xref\n0 {n}\n0000000000 65535 f \n{l}trailer\n<< /Size {n} /Root 1 0 R >>\nstartxref\n{at}\n%%EOF\n").as_bytes())?;
        self.to.flush().map_err(err)?;
        Ok(self.to)
    }
}

/// f of 0..n, several at a time; `each` gets the results in their order. An error of either ends it.
pub fn in_order<T: Send>(n: usize, workers: usize, f: impl Fn(usize) -> Res<T> + Sync, mut each: impl FnMut(usize, T) -> Res<()>) -> Res<()> {
    struct State<T> { next: usize, given: usize, stop: bool, done: BTreeMap<usize, Res<T>> }
    let (state, bell) = (Mutex::new(State { next: 0, given: 0, stop: false, done: BTreeMap::new() }), Condvar::new());
    thread::scope(|s| {
        for _ in 0..workers.min(n) { s.spawn(|| loop {
            let mut q = state.lock().unwrap();
            // not too far ahead of what has been given: the pages are large
            while !q.stop && q.next < n && q.next >= q.given + 2 * workers { q = bell.wait(q).unwrap(); }
            if q.stop || q.next >= n { return; }
            let i = q.next;
            q.next += 1;
            drop(q);
            // a page that cannot be made must not leave the others waiting
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(i))).unwrap_or_else(|_| Err(format!("page {}", i + 1)));
            state.lock().unwrap().done.insert(i, r);
            bell.notify_all();
        }); }
        let mut r = Ok(());
        for i in 0..n {
            let mut q = state.lock().unwrap();
            let v = loop { if let Some(v) = q.done.remove(&i) { break v; } q = bell.wait(q).unwrap(); };
            drop(q);
            r = v.and_then(|v| each(i, v));
            let mut q = state.lock().unwrap();
            q.given = i + 1;
            q.stop = r.is_err();
            drop(q);
            bell.notify_all();
            if r.is_err() { break; }
        }
        r
    })
}
/// What waits between the two passes, in a file: the tables of curled pages are a megabyte each.
pub struct Shed { file: Mutex<std::fs::File> }
#[derive(Clone, Copy)]
pub struct Kept { at: u64, w: usize, h: usize }
impl Shed {
    pub fn new() -> Res<Shed> {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("datspin-scan-{}-{n}.tmp", std::process::id()));
        // a new file, never one (or a link) that somebody put there
        let mut o = std::fs::OpenOptions::new();
        o.read(true).write(true).create_new(true);
        // gone with the program, however that ends (FILE_FLAG_DELETE_ON_CLOSE; elsewhere its name is taken away at once)
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::custom_flags(&mut o, 0x0400_0000);
        let file = o.open(&path).map_err(err)?;
        #[cfg(not(windows))]
        std::fs::remove_file(&path).map_err(err)?;
        Ok(Shed { file: Mutex::new(file) })
    }
    pub fn put(&self, b: &[u8]) -> Res<(u64, usize)> {
        let mut f = self.file.lock().unwrap();
        let at = f.seek(SeekFrom::End(0)).map_err(err)?;
        f.write_all(b).map_err(err)?;
        Ok((at, b.len()))
    }
    pub fn get(&self, (at, n): (u64, usize)) -> Res<Vec<u8>> {
        let mut b = vec![0u8; n];
        let mut f = self.file.lock().unwrap();
        f.seek(SeekFrom::Start(at)).and_then(|_| f.read_exact(&mut b)).map_err(err)?;
        Ok(b)
    }
    pub fn put_maps(&self, m: &Maps) -> Res<Kept> {
        let b: Vec<u8> = m.x.px.iter().chain(&m.y.px).flat_map(|v| v.to_le_bytes()).collect();
        Ok(Kept { at: self.put(&b)?.0, w: m.x.w, h: m.x.h })
    }
    pub fn get_maps(&self, k: Kept) -> Res<Maps> {
        let n = k.w * k.h * 4;
        let b = self.get((k.at, 2 * n))?;
        let real = |b: &[u8]| Real::of(k.w, k.h, 1, b.chunks_exact(4).map(|v| f32::from_le_bytes(v.try_into().unwrap())).collect());
        Ok(Maps { x: real(&b[..n]), y: real(&b[n..]) })
    }
}

/// A grey scan that is stored in colour, in one value a dot: the same picture.
pub fn plain(g: Grey) -> Grey { if g.c == 3 && is_grey(&g) { grey(&g) } else { g } }
/// The light of a page. paper: the grain is wiped off the paper, too.
pub fn lit(g: &Grey, paper: bool, fast: bool) -> Grey {
    if g.c == 3 && has_colour(g) { return view_colour(g, fast); }
    let one;
    let g = if g.c == 3 { one = grey(g); &one } else { g };
    view(&clean(g, 12., None, paper, fast), None)
}
/// One page of the book out of its scan.
fn page(g: Grey, scan: &Scan, at: &Place, maps: Option<Maps>, bits: bool, o: &Options) -> Res<Stored> {
    let mut p = scan.parts[at.part].clone();
    let g = if p.hand.is_none() { plain(g) } else { g };
    if let (Some(c), Some(m)) = (&mut p.curl, maps) { c.maps = m; }
    let c = cut(&g, &p, 1.);
    drop(g);
    if bits { return Ok(store_bits(&put(c, at, 1.))); }
    // a hand that is not on the print: the light is measured without it, then it is white
    let v = match p.hand.filter(|h| *h > HAND_ON_PRINT).and_then(|_| hand(&c, 1.)) {
        Some((m, _)) => { let mut v = lit(&without_hand(&c, &m), true, o.fast); let n = v.c; for (d, m) in v.px.chunks_exact_mut(n).zip(&m.px) { if *m > 0 { d.fill(255); } } v }
        None => lit(&c, true, o.fast),
    };
    store(&put(tidy(v, p.side, p.text), at, 1.), o.quality, o.compact, o.fast)
}

/// The whole of it. told: how far it is; false: stop. Gives back what was written to, how many pages, and what the book is like.
pub fn make<W: Write>(src: &impl Source, to: W, o: &Options, mut told: impl FnMut(Stage, usize, usize) -> bool) -> Res<(W, usize, Option<Book>)> {
    let papers = src.papers();
    let n = papers.len();
    let workers = if o.workers > 0 { o.workers } else { (thread::available_parallelism().map_or(1, |c| c.get()) / 2).clamp(1, 4) };
    let mut out = Writer::new(to)?;
    let mut say = |s, i, n| if told(s, i, n) { Ok(()) } else { Err("stopped".to_string()) };
    if !o.layout {
        in_order(n, workers, |i| {
            let g = src.picture(i)?;
            // as it is shown: the page is not turned again
            if src.bits(i) { Ok(store_bits(&g)) } else { store(&lit(&plain(g), false, o.fast), o.quality, o.compact, o.fast) }
        }, |i, s| { let (w, h) = papers[i].shown(); out.page(&s, &Paper { w, h, turned: 0 })?; say(Stage::Make, i + 1, n) })?;
        return Ok((out.done()?, n, None));
    }
    // most scans upright: a book scanned page by page
    let wide = papers.iter().filter(|p| { let (w, h) = p.shown(); w / h > SPREAD_ASPECT }).count();
    let ask = Ask { split: o.split, spreads: wide * 2 >= n, dewarp: o.dewarp, ..Ask::default() };
    let shed = Shed::new()?;
    let (mut scans, mut kept) = (vec![], vec![]);
    in_order(n, workers, |i| {
        let g = src.picture(i)?;
        let one = if g.c == 3 { grey(&g) } else { g.clone() };
        let above = o.overhead != Choice::Off && o.split != Choice::Off && one.w as f64 / one.h as f64 > SPREAD_ASPECT && (o.overhead == Choice::On || is_overhead(&one));
        let mut s = above.then(|| analyse_overhead(&g, o.dewarp)).flatten().unwrap_or_else(|| analyse(&one, &ask));
        let k = s.parts.iter_mut().map(|p| p.curl.as_mut().map(|c| { let k = shed.put_maps(&c.maps); c.maps = Maps { x: Real::new(0, 0, 1), y: Real::new(0, 0, 1) }; k }).transpose()).collect::<Res<Vec<Option<Kept>>>>()?;
        Ok((s, k))
    }, |i, (s, k)| { scans.push(s); kept.push(k); say(Stage::Look, i + 1, n) })?;
    let dpis: Vec<f64> = scans.iter().zip(papers).map(|(s, p)| s.w as f64 / (p.shown().0 / 72.)).collect();
    let (pages, book) = plan(&scans, &dpis, &o.want);
    in_order(pages.len(), workers, |i| {
        let at = &pages[i];
        let maps = kept[at.scan][at.part].map(|k| shed.get_maps(k)).transpose()?;
        page(src.picture(at.scan)?, &scans[at.scan], at, maps, src.bits(at.scan), o)
    }, |i, s| { out.page(&s, &Paper { w: pages[i].paper.0, h: pages[i].paper.1, turned: 0 })?; say(Stage::Make, i + 1, pages.len()) })?;
    Ok((out.done()?, pages.len(), Some(book)))
}
#[cfg(test)]
mod tests {
    use super::*;
    struct One(Vec<Paper>, Grey);
    impl Source for One { fn papers(&self) -> &[Paper] { &self.0 } fn picture(&self, i: usize) -> Res<Grey> { if i == 9 { panic!("a broken page") } Ok(self.1.clone()) } fn bits(&self, i: usize) -> bool { i == 1 } }
    fn printed() -> Grey {
        let (w, h) = (620, 877);
        let mut g = Grey::of(w, h, 1, vec![225; w * h]);
        for y in 80..780 { for x in 70..540 { if y % 24 < 12 && x % 14 < 10 && (x + y) % 3 > 0 { g.px[y * w + x] = 40; } } }
        g
    }
    #[test]
    fn a_book_is_made() {
        let s = One(vec![Paper { w: 298., h: 421., turned: 0 }; 5], printed());
        let mut seen = vec![];
        let (b, n, book) = make(&s, Vec::new(), &Options { workers: 3, ..Options::default() }, |s, i, _| { seen.push((s, i)); true }).unwrap();
        assert_eq!((n, book.unwrap().size), (5, "a6"));
        assert_eq!(seen, (1..=5).map(|i| (Stage::Look, i)).chain((1..=5).map(|i| (Stage::Make, i))).collect::<Vec<_>>());
        // the table at the end points at the objects
        let text = String::from_utf8_lossy(&b).into_owned();
        assert!(text.ends_with("%%EOF\n") && text.contains("/Count 5") && text.contains("/BitsPerComponent 1 ") && text.contains("/BitsPerComponent 2 "));
        let find = |q: &[u8]| b.windows(q.len()).rposition(|w| w == q).unwrap();
        let table = std::str::from_utf8(&b[find(b"xref\n0 ")..]).unwrap_or("");
        for (i, l) in table.lines().skip(3).take_while(|l| l.ends_with(" n ")).enumerate() { let at: usize = l[..10].parse().unwrap(); assert!(b[at..].starts_with(format!("{} 0 obj", i + 1).as_bytes()), "{i}"); }
    }
    #[test]
    fn it_ends_when_told_or_broken() {
        let s = One(vec![Paper { w: 298., h: 421., turned: 0 }; 12], printed());
        let o = Options { workers: 3, fast: true, ..Options::default() };
        assert_eq!(make(&s, Vec::new(), &o, |_, i, _| i < 2).unwrap_err(), "stopped");
        assert_eq!(make(&s, Vec::new(), &o, |_, _, _| true).unwrap_err(), "page 10");
    }
}
