//! The light: how bright the paper is at each place, and that divided out (the shadow of the binding, an uneven lamp). Every dot is
//! itself times a smooth gain, so no glyph can change. (Refolio's illum.py, which has the story of each number.)
use crate::img::{self, blackhat, blur, blur_real, close, dilate, rows, Grey, Img, Real};
use crate::nlm;

/// Paper to 245 when it is made even.
const PAPER: f32 = 245.;
/// The paper is looked at on a page of so many rows, whatever its resolution.
const PAPER_ROWS: f64 = 2500.;
/// The tone in the deep shadow: from which gain to which it is blended in; black and white there.
const SOFT: (f32, f32, f32, f32) = (1.3, 2.0, 60., 215.);
const NLM_WIN: (usize, usize) = (5, 7);
const FAST_SIGMA: f64 = 2.5;
const DEEP_SIGMA: f64 = 1.0;
const NEAR_MARGIN: f32 = 15.;
const NEAR_CONTRAST: f32 = 60.;
const NEAR_ROWS: usize = 2000;
/// Rows of a 600 dpi page: sizes in dots are given for one.
const TALL: f64 = 4941.;

/// glyph: how large one is, in dots; None: a sixtieth of the height. down: the brightest is looked for along the column.
pub fn background(g: &Grey, glyph: Option<f64>, down: bool) -> Grey {
    let k = glyph.filter(|c| *c > 0.).map_or((g.h / 60).max(15), |c| (c * 1.5) as usize);
    let k = k + 1 - k % 2;
    if down {
        let (kv, kh) = (2 * k + 1, (k / 6).max(3) | 1);
        return blur(&close(&close(g, 1, kv), kh, 1), kh as f64 / 2., k as f64 / 2.);
    }
    blur(&close(g, k, k), k as f64 / 2., k as f64 / 2.)
}
pub fn paper_bg(g: &Grey, glyph: Option<f64>) -> Grey {
    let s = g.h as f64 / PAPER_ROWS;
    if s <= 1.2 { return background(g, glyph, true); }
    let small = img::shrink(g, img::round(g.w as f64 / s) as usize, img::round(g.h as f64 / s) as usize);
    img::stretch(&background(&small, glyph.map(|c| c / s), true), g.w, g.h)
}
pub fn flatten(g: &Grey, glyph: Option<f64>, down: bool) -> Grey { let bg = background(g, glyph, down); two(g, &bg, |g, b| (f32::from(g) * (PAPER / f32::from(b).max(40.))).clamp(0., 255.) as u8) }
fn two<A: Copy + Default + Send + Sync, B: Copy + Default + Send + Sync, U: Copy + Default + Send + Sync>(a: &Img<A>, b: &Img<B>, f: impl Fn(A, B) -> U + Sync) -> Img<U> {
    let mut o = Img::new(a.w, a.h, a.c);
    let (n, c) = (a.w * a.c, a.c / b.c);
    rows(&mut o.px, n, |y, r| for (i, (d, p)) in r.iter_mut().zip(a.row(y)).enumerate() { *d = f(*p, b.row(y)[i / c]); });
    o
}
/// Where there is ink on the even page: 1.
pub fn ink(g: &Grey) -> Grey { flatten(g, None, false).map(|v| u8::from(v < 150)) }
/// The mean brightness of the paper down each column, without the head and the foot.
pub fn shadow_profile(g: &Grey) -> Vec<f64> {
    let bg = background(g, None, false);
    let (a, b) = ((0.1 * g.h as f64) as usize, (0.9 * g.h as f64) as usize);
    let mut s = vec![0u64; g.w];
    for y in a..b { for (s, v) in s.iter_mut().zip(bg.row(y)) { *s += u64::from(*v); } }
    s.into_iter().map(|s| s as f64 / (b - a) as f64).collect()
}
/// A quarter (or another part) of the size: enough to see glyphs.
pub fn part(g: &Grey, s: usize) -> Grey { img::shrink(g, g.w / s, g.h / s) }
/// The grey of the ink where the paper is bright; 0: too little ink to tell.
pub fn ink_level(g: &Grey, bg: &Grey) -> f32 {
    let mut n = [0u64; 256];
    for v in &bg.px { n[usize::from(*v)] += 1; }
    let top = 0.85f32 * img::percentile_u8(&n, 95.) as f32;
    let mut n = [0u64; 256];
    for (g, b) in g.px.iter().zip(&bg.px) { let b = f32::from(*b); if b > top && f32::from(*g) * 245. / b.max(40.) < 150. { n[usize::from(*g)] += 1; } }
    if n.iter().sum::<u64>() < 500 { 0. } else { img::percentile_u8(&n, 2.).min(100.) as f32 }
}
/// Paper to 245 and the ink where it is on bright paper; in the fold, where nothing can be told, only divided.
pub fn normalise(g: &Grey, bg: &Grey) -> Real {
    let (l, lo, hi) = (ink_level(g, bg), 40f32, 90f32);
    two(g, bg, |g, b| {
        let (g, b) = (f32::from(g), f32::from(b));
        let d = b - l;
        let off = l + (g - l) * (245. - l) / d.max(lo);
        let div = g * 245. / b.max(40.);
        let w = ((d - lo) / (hi - lo)).clamp(0., 1.);
        (w * off + (1. - w) * div).clamp(0., 255.)
    })
}
/// A page for people to read: paper white, ink black.
pub fn view(g: &Grey, glyph: Option<f64>) -> Grey { let bg = paper_bg(g, glyph); tone(&normalise(g, &bg), &bg.map(|b| PAPER / f32::from(b).max(40.))) }

/// The same for a page with colour: a marker stays yellow. fast: its grain stays, too.
pub fn view_colour(b: &Grey, fast: bool) -> Grey {
    let bg = paper_bg(&img::grey(b), None).map(|b| f32::from(b).max(40.));
    let mut n = two(b, &bg, |g, b| (f32::from(g) / b * 245.).clamp(0., 255.) as u8);
    if !fast { n = nlm::smooth_colour(&n, 12., NLM_WIN.0, NLM_WIN.1); }
    tone(&n.map(f32::from), &bg.map(|b| 245. / b))
}

/// The grain of the paper smoothed, the glyphs as they are. paper: away from the glyphs altogether. fast: without comparing pieces.
pub fn clean(g: &Grey, h: f64, glyph: Option<f64>, paper: bool, fast: bool) -> Grey {
    let bg = paper_bg(g, glyph).map(|b| f32::from(b).max(40.));
    let n = two(g, &bg, |g, b| (f32::from(g) / b * 245.).clamp(0., 255.) as u8);
    let t = bg.map(|b| ((245. / b - SOFT.0) / (SOFT.1 - SOFT.0)).clamp(0., 1.));
    let mut d = if fast { n.clone() } else { nlm::smooth(&n, h, NLM_WIN.0, NLM_WIN.1) };
    // in the deep shadow a plain blur keeps the shape of glyphs that are out of focus
    if let Some((x0, y0, x1, y1)) = extent(&t) {
        let (x0, y0, x1, y1) = (x0.saturating_sub(20), y0.saturating_sub(20), (x1 + 21).min(g.w), (y1 + 21).min(g.h));
        let s = DEEP_SIGMA * g.h as f64 / TALL;
        let dd = blur(&n.cut(x0, y0, x1, y1), s, s);
        rows(&mut d.px[y0 * g.w..y1 * g.w], g.w, |y, r| { let (t, dd) = (&t.row(y0 + y)[x0..x1], dd.row(y)); for ((d, t), q) in r[x0..x1].iter_mut().zip(t).zip(dd) { *d = (f32::from(*d) * (1. - t) + f32::from(*q) * t).round_ties_even() as u8; } });
    }
    if paper {
        let sm = if fast { blur(&n, FAST_SIGMA, FAST_SIGMA) } else { nlm::smooth(&n, 35., 7, 15) };
        let (keep, soft) = (glyph_area(&sm, &d, 6), blur(&sm, 3., 3.));
        rows(&mut d.px, g.w, |y, r| { let (k, a, b) = (keep.row(y), sm.row(y), soft.row(y)); for (x, d) in r.iter_mut().enumerate() { if k[x] == 0 { *d = a[x].max(b[x]); } } });
    }
    two(&d, &bg, |d, b| (f32::from(d) * b / 245.).clamp(0., 255.) as u8)
}
fn extent(t: &Real) -> Option<(usize, usize, usize, usize)> {
    let mut e: Option<(usize, usize, usize, usize)> = None;
    for y in 0..t.h { let r = t.row(y); if let Some(a) = r.iter().position(|v| *v != 0.) { let b = r.iter().rposition(|v| *v != 0.).unwrap(); let q = e.unwrap_or((a, y, b, y)); e = Some((q.0.min(a), q.1, q.2.max(b), y)); } }
    e
}
/// Glyphs and a margin about them on an even page; strong: smoothed hard, mild: as usual.
pub fn glyph_area(strong: &Grey, mild: &Grey, grow: usize) -> Grey {
    let bh = blackhat(strong, 41, 41);
    let a = img::sift(&two(&bh, strong, |b, s| u8::from(b > 22 || s < 170)), |b| b.area >= 10);
    let b = img::sift(&mild.map(|m| u8::from(m < 120)), |b| b.area >= 12);
    dilate(&two(&a, &b, |a, b| a | b), 2 * grow + 1, 2 * grow + 1)
}
fn curve(f: f32, lo: f32, hi: f32) -> u8 { (255. * ((f - lo) / (hi - lo)).clamp(0., 1.).powf(0.9)) as u8 }
/// f: the even page, one or three colours; gain: one for each place.
pub fn tone(f: &Real, gain: &Real) -> Grey {
    let (black, white, deep) = (70f32, 205f32, 80f32);
    let (g0, g1, sb, sw) = SOFT;
    let hi = gain.map(|g| white - deep * (g - 1.).clamp(0., 1.));
    let hard = two(f, &hi, |f, h| curve(f, black, h));
    let t = gain.map(|g| ((g - g0) / (g1 - g0)).clamp(0., 1.));
    if t.px.iter().all(|t| *t == 0.) { return hard; }
    let (w, h, c) = (f.w, f.h, f.c);
    let least = |r: &[f32]| r.iter().copied().fold(f32::MAX, f32::min);
    let ff = if c == 1 { f.clone() } else { Real::of(w, h, 1, f.px.chunks_exact(c).map(least).collect()) };
    let g = if c == 1 { hard.clone() } else { Grey::of(w, h, 1, hard.px.chunks_exact(c).map(|q| *q.iter().min().unwrap()).collect()) };
    let fb = blur_real(&ff, (h as f64 / 2500.).max(0.8));
    // glyphs: what the gentle curve is for; bare paper in the fold would only show its grain
    let mut dark = Grey::new(w, h, 1);
    rows(&mut dark.px, w, |y, r| { let (fb, hi, t, g) = (fb.row(y), hi.row(y), t.row(y), g.row(y)); for x in 0..w { r[x] = u8::from(fb[x] < hi[x] + NEAR_MARGIN && t[x] > 0. || g[x] < 128); } });
    let small = (img::round(20. * (h as f64 / TALL).powi(2)) as usize).max(4);
    let mut found = img::sift(&dark, |b| b.area >= small && !(b.h as f64 > h as f64 / 12. && (b.w as f64) < b.h as f64 / 6.));
    if h < NEAR_ROWS {
        let k = (h / 120).max(5) | 1;
        let paper = blur_real(&dilate_real(&fb, k), k as f64 / 2.);
        let mut faint = Grey::new(w, h, 1);
        rows(&mut faint.px, w, |y, r| { let (fb, p, t) = (fb.row(y), paper.row(y), t.row(y)); for x in 0..w { r[x] = u8::from(fb[x] < p[x] - NEAR_CONTRAST && t[x] > 0.); } });
        let more = img::sift(&faint, |b| { let m = b.w.max(b.h) as f64; b.area >= small && m <= h as f64 / 40. && m >= h as f64 / 300. });
        found = two(&found, &more, |a, b| a | b);
    }
    let k = (h / 150).max(9) | 1;
    let wb = blur_real(&dilate(&found, k, k).map(f32::from), k as f64 / 4.);
    let mut out = Grey::new(w, h, c);
    rows(&mut out.px, w * c, |y, r| {
        let (wb, t, hi, f, hard) = (wb.row(y), t.row(y), hi.row(y), f.row(y), hard.row(y));
        for x in 0..w { let m = if t[x] > 0. { wb[x] } else { 0. }; for q in x * c..(x + 1) * c {
            let soft = if m == 0. { 0 } else { curve(f[q], (1. - t[x]) * black + t[x] * sb, (1. - t[x]) * hi[x] + t[x] * sw) };
            r[q] = (m * f32::from(soft) + (1. - m) * f32::from(hard[q])) as u8;
        } }
    });
    out
}
fn dilate_real(g: &Real, k: usize) -> Real {
    let one = |g: &Real| { let mut o = Real::new(g.w, g.h, 1); rows(&mut o.px, g.w, |y, r| { let s = g.row(y); for (x, d) in r.iter_mut().enumerate() { *d = s[x.saturating_sub(k / 2)..(x + k / 2 + 1).min(g.w)].iter().copied().fold(f32::MIN, f32::max); } }); o };
    one(&one(g).turned()).turned()
}
/// All three colours the same: a grey scan read in colour.
pub fn is_grey(b: &Grey) -> bool { b.c == 1 || b.px.chunks_exact(3).all(|q| q[0] == q[1] && q[1] == q[2]) }
/// More colour than the tint of the paper: a marker, a figure.
pub fn has_colour(b: &Grey) -> bool {
    let s = img::shrink(b, img::round(b.w as f64 * 0.25) as usize, img::round(b.h as f64 * 0.25) as usize);
    let n = s.px.chunks_exact(3).filter(|q| { let (v, m) = (*q.iter().max().unwrap(), *q.iter().min().unwrap()); v > 80 && img::round(f64::from(v - m) * 255. / f64::from(v.max(1))) > 60 }).count();
    n as f64 / (s.w * s.h) as f64 > 0.002
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spine { Left, Right, None }
/// Where the paper is (left, top, right, bottom): the scanner's black and other pages' edges beside it are left out, never print.
/// margin: how much white there may be before the black begins (of the side).
pub fn page_box(g: &Grey, spine: Spine, margin: f64) -> (usize, usize, usize, usize) {
    let (frac, dark, pad, zone, ground) = (0.8, 50u8, 0.012, 0.25, 0.35);
    let (ww, hh) = (g.w, g.h);
    let s = if ww > 2000 { 4 } else { 1 };
    let small;
    let g = if s > 1 { small = img::shrink(g, ww / s, hh / s); &small } else { g };
    let (w, h) = (g.w, g.h);
    let k = (w / 60).max(9) | 1;
    let bh = blackhat(g, k, k);
    let part = |n: usize| ((0.1 * n as f64) as usize, (0.9 * n as f64) as usize);
    let ((r0, r1), (c0, c1)) = (part(h), part(w));
    let col: Vec<f64> = (0..w).map(|x| img::percentile((r0..r1).map(|y| f64::from(g.px[y * w + x])).collect(), 75.)).collect();
    let row: Vec<f64> = (0..h).map(|y| img::percentile(g.row(y)[c0..c1].iter().map(|v| f64::from(*v)).collect(), 75.)).collect();
    let paper = img::median(col[(0.3 * w as f64) as usize..(0.7 * w as f64) as usize].to_vec());
    let inkc: Vec<usize> = (0..w).map(|x| (r0..r1).filter(|y| bh.px[y * w + x] > dark).count()).collect();
    let inkr: Vec<usize> = (0..h).map(|y| bh.row(y)[c0..c1].iter().filter(|v| **v > dark).count()).collect();
    let edge = |prof: &[f64], ink: &[usize], first: bool| -> usize {
        let n = prof.len();
        let z = (zone * n as f64) as usize;
        let at = |i: usize| if first { i } else { n - 1 - i };
        let bright = |i: usize| prof[at(i)] >= frac * paper;
        let most = (margin * n as f64) as usize;
        let mut i = 0;
        while i < z.min(most) && bright(i) { i += 1; }
        let mut e = 0;
        if i < most && i < z { e = i; while e < z && !(e..(e + 3).min(z)).all(bright) { e += 1; } }
        if let Some(k) = (0..z).find(|&i| ink[at(i)] >= 8 && prof[at(i)] > ground * paper) { e = e.min(k); }
        if first { e } else { n - e }
    };
    let p = (pad * w as f64) as usize;
    let x0 = if spine == Spine::Left { 0 } else { edge(&col, &inkc, true).saturating_sub(p) };
    let x1 = if spine == Spine::Right { w } else { (edge(&col, &inkc, false) + p).min(w) };
    let (y0, y1) = (edge(&row, &inkr, true).saturating_sub(p), (edge(&row, &inkr, false) + p).min(h));
    (x0 * s, y0 * s, (x1 * s).min(ww), (y1 * s).min(hh))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_shadow_goes_and_the_ink_stays() {
        // paper that darkens to the right, black strokes on it
        let (w, h) = (400, 600);
        let mut g = Grey::new(w, h, 1);
        for y in 0..h { for x in 0..w { let paper = 240. - 120. * (x as f64 / w as f64).powi(3); g.px[y * w + x] = if y % 40 < 4 && x % 30 < 20 { 40 } else { paper as u8 }; } }
        let v = view(&g, None);
        let at = |x: usize, y: usize| v.px[y * w + x];
        assert!(at(25, 300) > 250 && at(385, 310) > 250, "{} {}", at(25, 300), at(385, 310));
        assert!(at(10, 322) < 30 && at(370, 322) < 60, "{} {}", at(10, 322), at(370, 322));
    }
}
