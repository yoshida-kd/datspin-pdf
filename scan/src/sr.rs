//! Scans of few dots made finer by Real-ESRGAN, a program of its own that the person has put there, and the guard that tells whether what
//! it made may be used: such a program can draw a glyph anew (髙 as 高), so a page is taken only when the ink of every glyph is
//! where it was. (Refolio's sr.py, which tells how each number was found.)
use crate::book::{Paper, Shed, Source};
use crate::illum::{background, flatten, has_colour, ink};
use crate::img::{close, dilate, enlarge, grey, percentile, pieces, shrink, stretch_real, Grey};
use crate::metrics::char_height;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

type Res<T> = Result<T, String>;
fn err(e: impl std::fmt::Display) -> String { e.to_string() }
const MODEL: &str = "realesrgan-x4plus";
/// A glyph whose ink is not where it was: left, top, width, height; the share that agrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bad { pub at: [usize; 4], pub score: f64 }
#[derive(Clone, Debug)]
pub struct Told { pub worst: f64, pub glyphs: usize, pub bad: Vec<Bad> }

/// Glyph by glyph: is the ink of `made` (of the same page, of any size) that of `g`? A stroke may be off by a dot at half the size,
/// none may be new or missing.
pub fn guard(g: &Grey, made: &Grey) -> Told {
    let half = |g: &Grey| shrink(g, (g.w / 2).max(1), (g.h / 2).max(1));
    let back;
    let made = if (made.w, made.h) == (g.w, g.h) { made } else { back = shrink(made, g.w, g.h); &back };
    let flat = flatten(&half(g), None, false);
    let (a, b) = (flat.map(|v| u8::from(v < 150)), ink(&half(made)));
    let (wide_a, wide_b) = (dilate(&a, 3, 3), dilate(&b, 3, 3));
    let ch = Some(char_height(&a, None)).filter(|c| *c > 0.).unwrap_or(8.);
    let k = ((ch * 0.3) as usize).max(3);
    let mut t = Told { worst: 1., glyphs: 0, bad: vec![] };
    for q in &pieces(&close(&a, k, k)).1[1..] {
        let (w, h) = (q.w as f64, q.h as f64);
        // rules and slivers, and the grain at the scan's edge
        if !(0.5 * ch <= h && h <= 2. * ch && 0.3 * ch <= w && w <= 2.5 * ch) || q.x <= 1 || q.y <= 1 || q.x + q.w >= a.w - 1 || q.y + q.h >= a.h - 1 { continue; }
        let all = || (q.y..q.y + q.h).flat_map(|y| (q.x..q.x + q.w).map(move |x| (x, y))).map(|(x, y)| y * a.w + x);
        let dark: Vec<f64> = all().filter(|i| a.px[*i] > 0).map(|i| f64::from(flat.px[i])).collect();
        // grain that lies together is faint
        if dark.is_empty() || percentile(dark, 10.) > 100. { continue; }
        t.glyphs += 1;
        let share = |m: &Grey, in_: &Grey| { let (mut n, mut k) = (0usize, 0usize); for i in all() { if m.px[i] > 0 { n += 1; k += usize::from(in_.px[i] > 0); } } if n == 0 { 0. } else { k as f64 / n as f64 } };
        let score = share(&a, &wide_b).min(share(&b, &wide_a));
        t.worst = t.worst.min(score);
        if score < 0.85 { t.bad.push(Bad { at: [q.x * 2, q.y * 2, q.w * 2, q.h * 2], score: (score * 1000.).round_ties_even() / 1000. }); }
    }
    t
}

/// A place for the program's pictures; gone afterwards.
struct Desk(PathBuf);
impl Desk {
    fn new() -> Res<Desk> {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!("datspin-scan-sr-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        // new, never one that somebody put there
        std::fs::create_dir(&p).map_err(err)?;
        Ok(Desk(p))
    }
}
impl Drop for Desk { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

pub struct Engine { exe: PathBuf }
impl Engine {
    /// Where it was put: DATSPIN_ESRGAN (the program), realesrgan/ beside this program, the PATH.
    pub fn find() -> Option<Engine> {
        let n = if cfg!(windows) { "realesrgan-ncnn-vulkan.exe" } else { "realesrgan-ncnn-vulkan" };
        let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("realesrgan").join(n)));
        let path: Vec<PathBuf> = std::env::var_os("PATH").map_or(vec![], |p| std::env::split_paths(&p).filter(|d| d.is_absolute()).map(|d| d.join(n)).collect());
        std::env::var_os("DATSPIN_ESRGAN").map(PathBuf::from).into_iter().chain(beside).chain(path).find(|p| p.is_file()).map(|exe| Engine { exe })
    }
    /// Four times as wide and high.
    pub fn enlarge(&self, g: &Grey) -> Res<Grey> {
        let d = Desk::new()?;
        let (a, b) = (d.0.join("in.png"), d.0.join("out.png"));
        write_png(&a, g, 8)?;
        let mut c = std::process::Command::new(&self.exe);
        c.arg("-i").arg(&a).arg("-o").arg(&b).args(["-s", "4", "-n", MODEL]).stdin(std::process::Stdio::null());
        let models = self.exe.canonicalize().unwrap_or_else(|_| self.exe.clone()).with_file_name("models");
        if models.is_dir() {
            // without its model it gives a black picture, and no error
            if !models.join(format!("{MODEL}.param")).is_file() { return Err(format!("{}: no {MODEL}", models.display())); }
            c.arg("-m").arg(&models);
        }
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
        let o = c.output().map_err(|e| format!("{}: {e}", self.exe.display()))?;
        if !o.status.success() { return Err(format!("Real-ESRGAN: {}", String::from_utf8_lossy(&o.stderr).lines().rfind(|l| !l.trim().is_empty()).unwrap_or("it failed"))); }
        let u = read_png(&b)?;
        let u = if u.c == 3 { grey(&u) } else { u };
        if (u.w, u.h) != (4 * g.w, 4 * g.h) { return Err(format!("Real-ESRGAN: {} x {} out of {} x {}", u.w, u.h, g.w, g.h)); }
        Ok(u)
    }
    /// The same for a page with a shadow at its spine: it is shown the page without it, and where the paper is dark, where it takes
    /// glyphs for others, the scan stays.
    pub fn enlarge_shaded(&self, g: &Grey) -> Res<Grey> {
        let bg = background(g, None, false).map(f32::from);
        let mut lit = g.clone();
        for (d, b) in lit.px.iter_mut().zip(&bg.px) { *d = (f32::from(*d) * (245. / b.max(40.))).clamp(0., 255.) as u8; }
        let mut u = self.enlarge(&lit)?;
        let (bg, base) = (stretch_real(&bg, u.w, u.h), enlarge(g, u.w, u.h));
        for ((u, b), s) in u.px.iter_mut().zip(&bg.px).zip(&base.px) {
            let w = ((b - 150.) / 30.).clamp(0., 1.);
            *u = (f32::from(*s) * (1. - w) + f32::from(*u) / (245. / b.max(40.)) * w).clamp(0., 255.).round_ties_even() as u8;
        }
        Ok(u)
    }
}

/// What became of the pages, from 0.
#[derive(Clone, Debug, Default)]
pub struct Sum { pub used: Vec<usize>, pub refused: Vec<usize>, /** why it ended before the last */ pub error: Option<String> }
/// Scans of which those of few dots were made finer.
pub struct Finer<'a, S> { from: &'a S, shed: Shed, kept: BTreeMap<usize, ((u64, usize), usize, usize)>, pub sum: Sum }
impl<'a, S: Source> Finer<'a, S> {
    /// Grey scans under `below` dots an inch come to `target`. told: how many are done, of how many; false stops it.
    pub fn new(from: &'a S, engine: &Engine, below: f64, target: f64, mut told: impl FnMut(usize, usize) -> bool) -> Res<Self> {
        let dpi = |i: usize| from.dots(i).map(|w| w as f64 / (from.papers()[i].w / 72.));
        let todo: Vec<(usize, f64)> = (0..from.papers().len()).filter(|i| !from.bits(*i)).filter_map(|i| Some((i, dpi(i).filter(|d| *d < below)?))).collect();
        let mut o = Finer { from, shed: Shed::new()?, kept: BTreeMap::new(), sum: Sum::default() };
        for (k, (i, dpi)) in todo.iter().enumerate() {
            let g = from.picture(*i)?;
            if g.c == 3 && has_colour(&g) { continue; }
            let g = if g.c == 3 { grey(&g) } else { g };
            // one that has no GPU for it has none for the next, either
            let u = match engine.enlarge_shaded(&g) { Ok(u) => u, Err(e) => { o.sum.error = Some(e); break; } };
            if guard(&g, &u).bad.is_empty() {
                let f = (target / dpi).min(4.);
                let n = |v: usize| crate::img::round(v as f64 * f) as usize;
                let u = shrink(&u, n(g.w), n(g.h));
                o.kept.insert(*i, (o.shed.put(&u.px)?, u.w, u.h));
                o.sum.used.push(*i);
            } else { o.sum.refused.push(*i); }
            if !told(k + 1, todo.len()) { return Err("stopped".into()); }
        }
        Ok(o)
    }
}
impl<S: Source> Source for Finer<'_, S> {
    fn papers(&self) -> &[Paper] { self.from.papers() }
    fn picture(&self, i: usize) -> Res<Grey> { match self.kept.get(&i) { Some((at, w, h)) => Ok(Grey::of(*w, *h, 1, self.shed.get(*at)?)), None => self.from.picture(i) } }
    fn bits(&self, i: usize) -> bool { self.from.bits(i) }
    fn dots(&self, i: usize) -> Option<usize> { self.from.dots(i) }
}

/// A PNG of one value a dot, or blue, green, red; what can be seen through is not looked at.
pub fn read_png(p: &Path) -> Res<Grey> {
    let said = |e: String| format!("{}: {e}", p.display());
    let mut d = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(p).map_err(|e| said(err(e)))?));
    d.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = d.read_info().map_err(|e| said(err(e)))?;
    let mut b = vec![0; r.output_buffer_size().ok_or_else(|| said("too large".into()))?];
    let i = r.next_frame(&mut b).map_err(|e| said(err(e)))?;
    b.truncate(i.buffer_size());
    let (w, h, n) = (i.width as usize, i.height as usize, i.color_type.samples());
    Ok(if n < 3 { Grey::of(w, h, 1, b.chunks_exact(n).map(|q| q[0]).collect()) } else { Grey::of(w, h, 3, b.chunks_exact(n).flat_map(|q| [q[2], q[1], q[0]]).collect()) })
}
/// bits: 8, or 2 for four tones (grey only).
pub fn write_png(p: &Path, g: &Grey, bits: u8) -> Res<()> {
    let said = |e: String| format!("{}: {e}", p.display());
    let mut e = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(p).map_err(|e| said(err(e)))?), g.w as u32, g.h as u32);
    e.set_color(if g.c == 1 { png::ColorType::Grayscale } else { png::ColorType::Rgb });
    e.set_depth(if bits == 2 { png::BitDepth::Two } else { png::BitDepth::Eight });
    if bits == 2 { e.set_compression(png::Compression::High); e.set_filter(png::Filter::NoFilter); }
    let mut w = e.write_header().map_err(|e| said(err(e)))?;
    let b = if bits == 2 { crate::book::tones(g) } else if g.c == 3 { g.px.chunks_exact(3).flat_map(|q| [q[2], q[1], q[0]]).collect() } else { g.px.clone() };
    w.write_image_data(&b).and_then(|()| w.finish()).map_err(|e| said(err(e)))
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Lines of small signs: a box with a stroke across it.
    fn page(broken: bool) -> Grey {
        let (w, h) = (600, 500);
        let mut g = Grey::of(w, h, 1, vec![235; w * h]);
        for r in 0..8 { for k in 0..14 { let (x0, y0) = (40 + k * 36, 40 + r * 54); for y in 0..26 { for x in 0..26 {
            let on = !(3..23).contains(&x) || !(3..23).contains(&y) || (11..15).contains(&y) && !(broken && r == 3 && k == 5);
            if on { g.px[(y0 + y) * w + x0 + x] = 30; }
        } } } }
        g
    }
    #[test]
    fn a_stroke_that_is_gone_is_found() {
        let g = page(false);
        let t = guard(&g, &enlarge(&g, 2400, 2000));
        assert_eq!((t.glyphs, t.bad.len()), (112, 0), "{}", t.worst);
        let t = guard(&g, &page(true));
        assert_eq!(t.bad.len(), 1);
        assert!(t.bad[0].at[0].abs_diff(220) < 6 && t.bad[0].at[1].abs_diff(202) < 6, "{:?}", t.bad);
    }
    #[test]
    fn pictures_there_and_back() {
        let d = Desk::new().unwrap();
        let g = page(false);
        write_png(&d.0.join("a.png"), &g, 8).unwrap();
        assert!(read_png(&d.0.join("a.png")).unwrap() == g);
        write_png(&d.0.join("b.png"), &g, 2).unwrap();
        assert!(read_png(&d.0.join("b.png")).unwrap() == g.map(|v| if v == 235 { 255 } else { 0 }));
        let c = Grey::of(3, 1, 3, (0..9).collect());
        write_png(&d.0.join("c.png"), &c, 8).unwrap();
        assert!(read_png(&d.0.join("c.png")).unwrap() == c);
    }
}
