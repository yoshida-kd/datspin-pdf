//! The curl of a page near the spine made flat, the lines of print themselves being the grid it is measured with: lines that bend are
//! moved up or down, glyphs that the turned paper made narrow are widened. Both are smooth and small, and the picture is sampled
//! once. (Refolio's dewarp.py, which has the pages each number comes from.)
use crate::geometry::{Maps, STEP};
use crate::illum::{background, flatten, part, Spine};
use crate::img::{along, blur_real, fit, median, percentile, pieces, remap, round, stretch_real, Blob, Grey, Real};
use crate::metrics::{blobs, char_height, column_index, text_lines, Glyph, Look};

/// A line farther off its parabola (in glyphs) is two rows.
const FIT_RMS: f64 = 0.1;
/// Lines that end farther from the spine (of the width) are straight.
const FLAT_FROM: f64 = 0.5;
/// A line of three or four glyphs whose parabola turns back so far is straight.
const BULGE: f64 = 0.25;
/// So far off the lines above and below it a line is a wrong one.
const AGREE: f64 = 0.3;
/// How far up or down the bend of a line counts.
const NEARBY: (f64, f64) = (4., 8.);
const FAINT: f64 = 1.3;
const GLYPH_W: f64 = 1.15;
const SHORT_NEAR: f64 = 0.25;
/// So many glyphs in the shadow make the fit on it one to be trusted.
const FIT_MIN: usize = 20;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Method { #[default] Glyphs, Shade, Both }
#[derive(Clone, Copy, Debug)]
pub struct How { pub stretch: bool, pub method: Method, pub k: Option<f64>, pub k_min: f64, /** false: the lines are measured and not moved */ pub vertical: bool }
impl Default for How { fn default() -> Self { How { stretch: true, method: Method::Glyphs, k: None, k_min: 0., vertical: true } } }
/// What was found. (lengths in dots of the page)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Info { pub char_px: f64, pub lines: usize, pub stretch_max: f64, pub dy_max: f64, pub dy_measured: f64, pub faint: bool, pub k: f64, pub k_fit: f64, pub k_glyphs: usize, pub width_in: usize, pub width_out: usize }

/// For each column of the grid: where a line is, and how far off it is there.
type Samples = Vec<Vec<(f64, f64)>>;
struct Grid { spine: Spine, ch: f64, /** the page's width */ w: f64, gw: usize, gh: usize, sc: f64 }

/// Pieces of one glyph made one: its middle, its lowest foot.
fn whole_glyphs(l: &[Glyph], ch: f64) -> Vec<Glyph> {
    let mut l = l.to_vec();
    l.sort_by(|a, b| a.x.total_cmp(&b.x));
    let mut out: Vec<(f64, f64, f64, f64)> = vec![];
    for g in l {
        let (a, b) = (g.x - g.w / 2., g.x + g.w / 2.);
        match out.last_mut() { Some(q) if b.max(q.1) - q.0 <= GLYPH_W * ch => { (q.1, q.2, q.3) = (b.max(q.1), g.y.max(q.2), g.h.max(q.3)); } _ => out.push((a, b, g.y, g.h)) }
    }
    out.into_iter().map(|(a, b, y, h)| Glyph { x: (a + b) / 2., y, w: b - a, h, ruby: false }).collect()
}
fn at(p: &[f64; 3], x: f64) -> f64 { (p[0] * x + p[1]) * x + p[2] }
impl Grid {
    /// How far x is from the spine (x in the small picture).
    fn from_spine(&self, lo: f64, hi: f64) -> f64 { if self.spine == Spine::Right { self.w / self.sc - hi } else { lo } }
    /// One line's share; window: the only columns it may give something to.
    fn line(&self, l: &[Glyph], samples: &mut Samples, window: (f64, f64), joined: bool) {
        let (ch, all) = (self.ch, self.w / self.sc);
        let mut l: Vec<Glyph> = l.iter().filter(|g| g.h >= 0.8 * ch).copied().collect();
        if joined { l = whole_glyphs(&l, ch); }
        if l.len() < 3 { return; }
        let (x, y): (Vec<f64>, Vec<f64>) = l.iter().map(|g| (g.x, g.y)).unzip();
        let (lo, hi) = (x.iter().copied().fold(f64::MAX, f64::min), x.iter().copied().fold(f64::MIN, f64::max));
        let near = self.from_spine(lo, hi) <= SHORT_NEAR * all;
        if hi - lo < if near { 3. } else { 6. } * ch || l.len() < 4 && !near { return; }
        let mut p = fit(&x, &y, false);
        if l.len() < 5 && p[0] != 0. {
            let v = -p[1] / (2. * p[0]);
            if lo < v && v < hi && (at(&p, v) - along(v, &[lo, hi], &[at(&p, lo), at(&p, hi)])).abs() > BULGE * ch { p = fit(&x, &y, true); }
        }
        if (x.iter().zip(&y).map(|(x, y)| (y - at(&p, *x)).powi(2)).sum::<f64>() / x.len() as f64).sqrt() > FIT_RMS * ch { return; }
        let flat = self.from_spine(lo, hi) > FLAT_FROM * all;
        let foot = at(&p, if self.spine == Spine::Left { hi } else { lo });
        // one glyph beyond the line and not more
        let (a, b) = ((lo - ch).max(window.0), (hi + ch).min(window.1));
        for (gx, s) in samples.iter_mut().enumerate() {
            let xs = gx as f64 * STEP / self.sc;
            if a <= xs && xs <= b { let d = if flat { 0. } else { at(&p, xs) - foot }; if d.abs() <= 1.5 * ch { s.push((foot * self.sc, d * self.sc)); } }
        }
    }
    /// How far down each place of the page is taken from; and how many columns had lines.
    fn field(&self, lines: &[Vec<Glyph>], joined: bool) -> (Real, usize) {
        let (gw, gh, ch) = (self.gw, self.gh, self.ch);
        let mut samples: Samples = vec![vec![]; gw];
        let every = (f64::NEG_INFINITY, f64::INFINITY);
        for l in lines {
            if let Some(g) = l.iter().find(|g| g.ruby) {
                // the glyph that was taken for its head only bends the line's end at the spine
                let (end, rest) = if self.spine == Spine::Right { let c = g.x - 3. * ch; ((c, every.1), (every.0, c)) } else { let c = g.x + 3. * ch; ((every.0, c), (c, every.1)) };
                let plain: Vec<Glyph> = l.iter().filter(|g| !g.ruby).copied().collect();
                if plain.len() >= 4 { self.line(&plain, &mut samples, rest, joined); }
                self.line(l, &mut samples, end, joined);
            } else { self.line(l, &mut samples, every, joined); }
        }
        if joined { samples = agreeing(samples, AGREE * ch * self.sc); }
        let mut dy = Real::new(gw, gh, 1);
        let have: Vec<usize> = (0..gw).filter(|i| samples[*i].len() >= 2).collect();
        if have.is_empty() { return (dy, 0); }
        for gx in 0..gw {
            let from = if samples[gx].len() >= 2 { gx } else { *have.iter().min_by_key(|i| i.abs_diff(gx)).unwrap() };
            let s = sorted(&samples[from]);
            let (r, d): (Vec<f64>, Vec<f64>) = s.into_iter().unzip();
            for y in 0..gh { dy.px[y * gw + gx] = along(y as f64 * STEP, &r, &d) as f32; }
        }
        if joined { dy = self.nearby(&dy, &samples); }
        (blur_real(&dy, 3.), have.len())
    }
    /// Toward the spine, a place without lines near it takes what the column before it has.
    fn nearby(&self, dy: &Real, samples: &Samples) -> Real {
        let (gw, ch) = (self.gw, self.ch * self.sc);
        let mut out = dy.clone();
        let mut last: Option<usize> = None;
        for i in 0..gw {
            let gx = if self.spine == Spine::Right { i } else { gw - 1 - i };
            if let Some(l) = last {
                for y in 0..self.gh {
                    let far = samples[gx].iter().map(|s| (y as f64 * STEP - s.0).abs()).fold(f64::INFINITY, f64::min) / ch;
                    let t = ((far - NEARBY.0) / (NEARBY.1 - NEARBY.0)).clamp(0., 1.);
                    out.px[y * gw + gx] = ((1. - t) * f64::from(dy.px[y * gw + gx]) + t * f64::from(out.px[y * gw + l])) as f32;
                }
            }
            if last.is_some() || samples[gx].len() >= 2 { last = Some(gx); }
        }
        out
    }
}
fn sorted(s: &[(f64, f64)]) -> Vec<(f64, f64)> { let mut s = s.to_vec(); s.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))); s }
/// Without the lines that bend otherwise than those about them: the curl changes slowly down the page.
fn agreeing(samples: Samples, most: f64) -> Samples {
    let mut out = std::collections::HashSet::new();
    for s in &samples {
        let s = sorted(s);
        for (i, q) in s.iter().enumerate() {
            let by: Vec<f64> = s[i.saturating_sub(2)..i].iter().chain(&s[i + 1..(i + 3).min(s.len())]).map(|q| q.1).collect();
            if by.len() >= 3 && (q.1 - median(by)).abs() > most { out.insert(q.0.to_bits()); }
        }
    }
    samples.into_iter().map(|s| s.into_iter().filter(|q| !out.contains(&q.0.to_bits())).collect()).collect()
}
/// The lighter strokes, too; but what is too big among them to be a glyph as in the mask for normal print.
fn parted(thin: &Grey, m: &Grey, ch: f64) -> Grey {
    let (lab, b) = pieces(thin);
    let big: Vec<bool> = b.iter().enumerate().map(|(i, b)| i > 0 && (b.h as f64 > 1.6 * ch || b.w as f64 > 2. * ch)).collect();
    Grey::of(m.w, m.h, 1, lab.px.iter().zip(&m.px).zip(&thin.px).map(|((l, m), t)| if big[*l as usize] { *m } else { *t }).collect())
}
/// Is an even page printed so faintly that its strokes break up?
pub fn faint(flat: &Grey) -> bool {
    let (w, h) = (flat.w as f64, flat.h as f64);
    let (mut a, mut b) = (0usize, 0usize);
    for y in (0.1 * h) as usize..(0.9 * h) as usize { for v in &flat.row(y)[(0.15 * w) as usize..(0.85 * w) as usize] { a += usize::from(*v < 175); b += usize::from(*v < 150); } }
    a as f64 > FAINT * b.max(1) as f64
}
/// Where glyphs are and how wide for their height.
fn aspects(b: &[Blob], ch: f64, least: f64) -> Vec<(f64, f64)> { b.iter().filter(|b| { let (w, h) = (b.w as f64, b.h as f64); 0.7 * ch <= h && h <= 1.4 * ch && least * ch <= w && w <= 1.6 * ch }).map(|b| (b.cx, b.w as f64 / b.h as f64)).collect() }
fn whole(s: Vec<f32>, sc: usize) -> Vec<f32> { let w = s.len(); stretch_real(&Real::of(w, 1, 1, s), w * sc, 1).px }
/// How much each column is widened: by how much narrower its glyphs are than the page's.
fn by_glyphs(b: &[Blob], ch: f64, w: usize, spine: Spine, sc: usize) -> Vec<f32> {
    let (reach, most) = (0.25, 1.6);
    let ok = aspects(b, ch, 0.4);
    if ok.len() < 30 { return vec![1.; w * sc]; }
    let typical = median(ok.iter().map(|o| o.1).collect());
    let mut s = vec![1f32; w];
    let zone = if spine == Spine::Left { 0..(reach * w as f64) as usize } else { ((1. - reach) * w as f64) as usize..w };
    for x in zone {
        let near: Vec<f64> = ok.iter().filter(|o| (o.0 - x as f64).abs() <= 1.5 * ch).map(|o| o.1).collect();
        if near.len() >= 8 { s[x] = (typical / median(near)).clamp(1., most) as f32; }
    }
    whole(blur_real(&Real::of(w, 1, 1, s), 2. * ch).px, sc)
}
/// The same by the shadow, which goes as the paper turns away and is known in every column; its amount (k) from the glyphs in it.
/// Also k, and how many glyphs there were.
fn by_shade(small: &Grey, b: &[Blob], ch: f64, spine: Spine, sc: usize, k: Option<f64>) -> (Vec<f32>, f64, usize) {
    let (reach, most) = (0.3, 2.5);
    let (w, h) = (small.w, small.h);
    let bg = background(small, None, true);
    let (a, e) = ((0.12 * h as f64) as usize, (0.88 * h as f64) as usize);
    let prof: Vec<f64> = (0..w).map(|x| median((a..e).map(|y| f64::from(bg.px[y * w + x])).collect())).collect();
    let paper = percentile(prof.clone(), 90.) as f32;
    let u: Vec<f32> = prof.iter().enumerate().map(|(x, p)| { let far = if spine == Spine::Left { x as f64 > reach * w as f64 } else { (x as f64) < (1. - reach) * w as f64 }; if far { 0. } else { (paper / (*p as f32).max(1.) - 1.).max(0.) } }).collect();
    let made = |k: f64| whole(u.iter().map(|u| (1. + k as f32 * u).clamp(1., most)).collect(), sc);
    if let Some(k) = k { return (made(k), k, 0); }
    let ok = aspects(b, ch, 0.2);
    if ok.len() < 30 { return (vec![1.; w * sc], 0., 0); }
    let at = |o: &(f64, f64)| u[(o.0 as usize).min(w - 1)];
    let flat: Vec<f64> = ok.iter().filter(|o| at(o) == 0.).map(|o| o.1).collect();
    let typical = median(if flat.len() >= 20 { flat } else { ok.iter().map(|o| o.1).collect() });
    let l: Vec<f64> = ok.iter().filter(|o| at(o) > 0.2).map(|o| (typical / o.1 - 1.) / f64::from(at(o))).collect();
    let n = l.len();
    if n < 8 { return (vec![1.; w * sc], 0., n); }
    let k = median(l).clamp(0., 1.);
    (made(k), k, n)
}
/// Where each dot of the flat page is taken from. None: there is no print to measure with.
pub fn measure(g: &Grey, spine: Spine, how: &How) -> (Option<Maps>, Info) {
    let sc = 2;
    let small = part(g, sc);
    let flat = flatten(&small, None, false);
    let m = flat.map(|v| u8::from(v < 150));
    let b = blobs(&m);
    let ch = char_height(&m, Some(&b));
    let mut info = Info { char_px: ch * sc as f64, stretch_max: 1., width_in: g.w, width_out: g.w, ..Info::default() };
    if ch == 0. { return (None, info); }
    let near = SHORT_NEAR * small.w as f64;
    info.faint = faint(&flat);
    let lines = if info.faint {
        let thin = flat.map(|v| u8::from(v < 175));
        let columns = column_index(&thin, ch);
        text_lines(&blobs(&parted(&thin, &m, ch)), m.w, ch, &Look { spine, near, gap: 3.6, columns: Some(&columns) })
    } else { text_lines(&b, m.w, ch, &Look { spine, near, ..Look::default() }) };
    let grid = |n: usize| n.div_ceil(STEP as usize) + 1;
    let q = Grid { spine, ch, w: g.w as f64, gw: grid(g.w), gh: grid(g.h), sc: sc as f64 };
    let (mut dy, n) = q.field(&lines, info.faint);
    let largest = |d: &Real| f64::from(d.px.iter().fold(0f32, |a, v| a.max(v.abs())));
    (info.lines, info.dy_measured) = (n, largest(&dy));
    if !how.vertical { dy.px.fill(0.); }
    let mut s = match (how.stretch, how.method) {
        (false, _) => vec![1.; g.w],
        (_, Method::Glyphs) => by_glyphs(&b, ch, small.w, spine, sc),
        (_, Method::Shade) => { let r = by_shade(&small, &b, ch, spine, sc, how.k); info.k = r.1; r.0 }
        (_, Method::Both) => {
            // the larger: the shadow reaches the last glyphs, the glyphs help where the fit on the shadow fails
            let one = by_glyphs(&b, ch, small.w, spine, sc);
            let mut two = by_shade(&small, &b, ch, spine, sc, how.k);
            (info.k_fit, info.k_glyphs) = (two.1, two.2);
            if how.k.is_none() && two.1 < how.k_min && two.2 < FIT_MIN { two = by_shade(&small, &b, ch, spine, sc, Some(how.k_min)); }
            info.k = two.1;
            one.into_iter().zip(two.0).map(|(a, b)| a.max(b)).collect()
        }
    };
    s.resize(g.w, 1.);
    // where each edge of a column goes, summed in single precision as numpy does
    let mut sum = 0f32;
    let edges: Vec<f64> = std::iter::once(0.).chain(s.iter().map(|v| { sum += v; f64::from(sum) })).collect();
    let out = round(edges[g.w]) as usize;
    (info.stretch_max, info.dy_max, info.width_out) = (f64::from(s.iter().copied().fold(0., f32::max)), largest(&dy), out);
    let from: Vec<f64> = (0..=g.w).map(|i| i as f64).collect();
    let gwo = grid(out);
    let xin: Vec<f32> = (0..gwo).map(|i| along(i as f64 * STEP, &edges, &from) as f32).collect();
    let cols: Vec<f64> = (0..q.gw).map(|i| i as f64 * STEP).collect();
    let mut maps = Maps { x: Real::new(gwo, q.gh, 1), y: Real::new(gwo, q.gh, 1) };
    for r in 0..q.gh {
        let d: Vec<f64> = dy.row(r).iter().map(|v| f64::from(*v)).collect();
        for (i, x) in xin.iter().enumerate() { maps.x.px[r * gwo + i] = *x; maps.y.px[r * gwo + i] = (r as f64 * STEP + f64::from(along(f64::from(*x), &cols, &d) as f32)) as f32; }
    }
    (Some(maps), info)
}
/// The flat page out of a picture (grey or colour) that is s times as large as the one that was measured; width and height of the
/// page at the measured size.
pub fn apply(g: &Grey, maps: &Maps, (w, h): (usize, usize), s: f64) -> Grey {
    let (gw, gh) = (maps.x.w, maps.x.h);
    let (sw, sh) = (round((gw - 1) as f64 * STEP * s) as usize + 1, round((gh - 1) as f64 * STEP * s) as usize + 1);
    let (w, h) = (round(w as f64 * s) as usize, round(h as f64 * s) as usize);
    let f = |m: &Real| stretch_real(&if s == 1. { m.clone() } else { m.map(|v| v * s as f32) }, sw, sh);
    remap(g, &f(&maps.x), &f(&maps.y), w.min(sw), h.min(sh), 255)
}
/// The same tables with the lines where they were.
pub fn level(maps: &Maps) -> Maps { let mut m = maps.clone(); let w = m.y.w; for (y, r) in m.y.px.chunks_mut(w).enumerate() { r.fill((y as f64 * STEP) as f32); } m }
