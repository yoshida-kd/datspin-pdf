//! Spreads scanned from above (the ScanSnap SV600 and its like): an open book on a black ground, its pages rising toward the spine,
//! hands holding it. Each page is made straight between its own upper and lower edge, column by column, which only moves dots; a
//! hand is made white where it is not on print. (Refolio's sv600.py, which has the scans that each number comes from.)
use crate::illum::flatten;
use crate::img::{blur_down, boxed, dilate, fit, fit_4, grey, mean_of, median, near, open, open_real, percentile, pieces, pieces_4, remap, round, rows, shrink, stretch_real, Blob, Curve, Grey, Img, Real};
use crate::layout::Side;
use crate::nlm::yellow;
use crate::rows::page_rows;

/// The outline is looked for on an eighth.
const SC: usize = 8;
const FOLD_GAP: i64 = 2;
/// Dots at 600 dpi of a finger's shadow, taken with the hand.
const RIM: f64 = 40.;
const REACH_INK: f64 = 2000.;
const GROUND_BAND: f64 = 64.;
const PRESS_BAND: f64 = 800.;
const CREASE_GAP: f64 = 6.;
const HAND_MIN: f64 = 200.;
const OUT_GAP: usize = 3;

/// One page of a spread: its columns (on an eighth), its upper and lower edge there, the height of the straight page in dots.
#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub a: i64, pub b: i64, pub top: Curve, pub bottom: Curve, pub h: usize, /** the page's spine is on its right */ pub spine_right: bool,
    /** x = a y + b: the crease, in dots of the scan */ pub crease: Option<(f64, f64)>,
    /** for each column from the spine: how far the edges turn in there */ pub cut_top: Vec<f64>, pub cut_bottom: Vec<f64>,
    pub press: Option<Press>,
}
/// Rows that a finger bends beside it: how far down each place of a grid is taken from.
#[derive(Clone, Debug, Default)]
pub struct Press { pub step: usize, pub x0: usize, pub dy: Real }

/// A spread on a black ground: each side of the picture's frame is black for a good part.
pub fn is_overhead(g: &Grey) -> bool {
    let s = shrink(g, 400, round(400. * g.h as f64 / g.w as f64).max(1) as usize);
    let b = round(0.04 * s.w.min(s.h) as f64).max(2) as usize;
    let dark = |x0, y0, x1, y1| { let c = s.cut(x0, y0, x1, y1); c.px.iter().filter(|v| **v < 40).count() as f64 / c.px.len() as f64 };
    dark(0, 0, s.w, b).min(dark(0, s.h - b, s.w, s.h)).min(dark(0, 0, b, s.h)).min(dark(s.w - b, 0, s.w, s.h)) >= 0.25
}
fn bright(b: &Grey) -> Grey { if b.c == 1 { b.clone() } else { Grey::of(b.w, b.h, 1, b.px.chunks_exact(3).map(|q| q[0].max(q[1]).max(q[2])).collect()) } }
/// Where the colour is that of skin.
fn skin(b: &Grey) -> Grey {
    if b.c == 1 { return Grey::new(b.w, b.h, 1); }
    let part = |v: i32| (v + (1 << 13)) >> 14;
    let m = b.px.chunks_exact(3).map(|q| {
        let [b, g, r] = [0, 1, 2].map(|i| i32::from(q[i]));
        let y = part(r * 4899 + g * 9617 + b * 1868);
        let (cr, cb) = (part((r - y) * 11682 + (128 << 14)), part((b - y) * 9241 + (128 << 14)));
        u8::from(cr > 140 && cr < 180 && cb > 85 && cb < 130 && b.max(g).max(r) > 60)
    }).collect();
    open(&Grey::of(b.w, b.h, 1, m), 5, 5)
}
fn both(a: &Grey, b: &Grey, f: impl Fn(u8, u8) -> bool) -> Grey { Grey::of(a.w, a.h, 1, a.px.iter().zip(&b.px).map(|(a, b)| u8::from(f(*a, *b))).collect()) }
/// What hangs together with the outside of the picture (where the mask is on), the frame counting as on.
fn from_outside(m: &Grey) -> Grey {
    let (w, h) = (m.w + 2, m.h + 2);
    let mut p = Grey::of(w, h, 1, vec![1; w * h]);
    for y in 0..m.h { p.px[(y + 1) * w + 1..][..m.w].copy_from_slice(m.row(y)); }
    let lab = pieces_4(&p).0;
    let out = lab.px[0];
    Grey::of(m.w, m.h, 1, (0..m.h).flat_map(|y| lab.row(y + 1)[1..=m.w].iter().map(move |l| u8::from(*l == out))).collect())
}
fn filled(m: &Grey) -> Grey { from_outside(&m.map(|v| 1 - v)).map(|v| 1 - v) }
/// The open book, the skin, and how bright it is.
fn book(small: &Grey) -> (Grey, Grey, Grey) {
    let (v, s) = (bright(small), skin(small));
    let (lab, b) = pieces(&both(&v, &s, |v, s| v > 110 || s > 0));
    let n = (1..b.len()).fold(0, |a, i| if a == 0 || b[i].area > b[a].area { i } else { a });
    (filled(&lab.map(|l| u8::from(n > 0 && l as usize == n))), s, v)
}
fn eighth(im: &Grey) -> Grey { shrink(im, im.w / SC, im.h / SC) }

/// On an eighth: the upper and lower edge of the sheet on top in each column (NaN: no book), the fold, and where a hand hides the
/// lower edge.
struct Outline { top: Vec<f64>, bottom: Vec<f64>, fold: usize, hid: Vec<bool> }
fn outline(im: &Grey) -> Option<Outline> {
    let (book, skin, v) = book(&eighth(im));
    let (w, h) = (book.w, book.h);
    let (mut top, mut bottom) = (vec![f64::NAN; w], vec![f64::NAN; w]);
    let vv = blur_down(&v);
    let (mut some, mut shade) = (Grey::new(w, 1, 1), Grey::new(w, 1, 1));
    for y in 0..h { for x in 0..w { some.px[x] |= book.px[y * w + x]; shade.px[x] |= skin.px[y * w + x]; } }
    let shade = dilate(&shade, 31, 1);
    for x in (0..w).filter(|x| some.px[*x] > 0) {
        let on = |y: &usize| book.px[y * w + x] > 0;
        let (a, z) = ((0..h).find(on)?, (0..h).rev().find(on)?);
        (top[x], bottom[x]) = (a as f64, z as f64);
        if z - a < 20 { continue; }
        let col: Vec<f32> = (a..=z).map(|y| vv.px[y * w + x]).collect();
        let half = col.len() / 2;
        let p = |c: &[f32]| percentile(c.iter().map(|v| f64::from(*v)).collect(), 80.) as f32;
        let whole = p(&col);
        // bright enough, or a hand: the first and the last six rows of it
        let run = |least: f32| { let ok: Vec<bool> = col.iter().enumerate().map(|(i, v)| *v >= 0.85 * least || skin.px[(a + i) * w + x] > 0).collect(); let l: Vec<usize> = (0..ok.len() - 5).filter(|i| ok[*i..i + 6].iter().all(|o| *o)).collect(); l.first().copied().zip(l.last().copied()) };
        let (up, low) = if shade.px[x] > 0 { (run(whole.min(p(&col[..=half]))), run(whole.min(p(&col[half..])))) } else { let r = run(whole); (r, r) };
        if let (Some(i), Some(j)) = (up, low) { (top[x], bottom[x]) = ((a + i.0) as f64, (a + j.1 + 5) as f64); }
    }
    let (x0, x1) = (some.px.iter().position(|v| *v > 0)?, some.px.iter().rposition(|v| *v > 0)?);
    // the cusp of the lower edge
    let d = ((x1 - x0) / 40).max(3);
    let (mut best, mut fold) = (-1., (x0 + x1) / 2);
    let wide = (x1 - x0) as f64;
    for x in (x0 as f64 + 0.3 * wide) as usize..(x0 as f64 + 0.7 * wide) as usize {
        if x < d || x + d >= w { continue; }
        let c = (bottom[x] - (bottom[x - d] + bottom[x + d]) / 2.).abs();
        if c > best { (best, fold) = (c, x); }
    }
    let near = dilate(&skin, 3, 3);
    let hid = bottom.iter().enumerate().map(|(x, b)| b.is_finite() && ((*b as usize).min(h - 1)..(*b as usize + 12).min(h)).any(|y| near.px[y * w + x] > 0)).collect();
    Some(Outline { top, bottom, fold, hid })
}
/// The crease: from where to where it is, and its line (x = a y + b).
type Crease = (i64, i64, f64, f64);
/// Rows of the page at the fold, and the columns about it: (x0, x1, from, to).
fn about(im: &Grey, o: &Outline) -> Option<(usize, usize, usize, usize)> {
    let cusp = o.fold * SC;
    let c = o.fold.min(o.top.len() - 1);
    if !(o.top[c].is_finite() && o.bottom[c].is_finite()) { return None; }
    let (a, b) = (o.top[c] as usize * SC, o.bottom[c] as usize * SC);
    let t = (b - a) / 10;
    (b - a >= 2 * t + 200).then_some((cusp.saturating_sub(400), im.w.min(cusp + 400), a + t, b - t))
}
/// The mean of rows a..b, summed in single precision.
fn profile(r: &Real, a: usize, b: usize) -> Vec<f32> { let mut s = vec![0f32; r.w]; for y in a..b { for (s, v) in s.iter_mut().zip(r.row(y)) { *s += v; } } s.iter().map(|s| s / (b - a) as f32).collect() }
fn crease_line(l: &[(f64, f64)], cusp: usize) -> Option<Crease> {
    if l.len() < 6 { return None; }
    let mid = median(l.iter().map(|l| l.0).collect());
    let l: Vec<&(f64, f64)> = l.iter().filter(|l| (l.0 - mid).abs() <= 60.).collect();
    if l.len() < 6 || (median(l.iter().map(|l| l.0).collect()) - cusp as f64).abs() > 120. { return None; }
    let (x, y): (Vec<f64>, Vec<f64>) = l.iter().map(|l| **l).unzip();
    let p = fit(&y, &x, true);
    let i = |f: fn(f64, f64) -> f64, s: f64| x.iter().copied().fold(s, f) as i64;
    Some((i(f64::min, f64::MAX), i(f64::max, f64::MIN), p[1], p[2]))
}
/// A long thin dark line at the fold.
fn crease(g: &Grey, o: &Outline) -> Option<Crease> {
    let (x0, x1, ya, yb) = about(g, o)?;
    let s = shrink(&g.cut(x0, ya, x1, yb), (x1 - x0) / 2, (yb - ya) / 2);
    let r = mean_of(&s, 1, 15);
    let wide = |g: &Real, k| boxed(g, k, 1, f32::MIN, f32::max);
    let mut q = wide(&r, 9);
    for (q, r) in q.px.iter_mut().zip(&r.px) { *q -= r; }
    let long = open_real(&wide(&q, 11), 1, (q.h / 8).max(15));
    for (q, l) in q.px.iter_mut().zip(&long.px) { *q = q.min(*l); }
    let l: Vec<(f64, f64)> = (0..10).filter_map(|i| {
        let p = profile(&q, i * q.h / 10, (i + 1) * q.h / 10);
        let k = (0..p.len()).fold(0, |a, k| if p[k] > p[a] { k } else { a });
        (p[k] >= 12.).then(|| ((x0 + 2 * k) as f64, (ya + (2 * i + 1) * q.h / 10) as f64))
    }).collect();
    crease_line(&l, o.fold * SC)
}
/// No line, but the two pages have different colours: a long step from yellow to blue.
fn colour_crease(b: &Grey, o: &Outline) -> Option<Crease> {
    if b.c != 3 { return None; }
    let (x0, x1, ya, yb) = about(b, o)?;
    let cusp = o.fold * SC;
    let s = shrink(&b.cut(x0, ya, x1, yb), (x1 - x0) / 2, (yb - ya) / 2);
    let y = mean_of(&yellow(&s), 3, 15);
    let mut d = Real::new(s.w, s.h, 1);
    for r in 0..s.h { let (o, y) = (&mut d.px[r * s.w..][..s.w], y.row(r)); for x in 4..s.w - 4 { o[x] = y[x + 4] - y[x - 4]; } }
    let (lo, hi) = (((cusp - 120).saturating_sub(x0)) / 2, ((cusp + 120 - x0) / 2).min(s.w));
    let l: Vec<(f64, f64, f32)> = (0..10).filter_map(|i| {
        let p = profile(&d, i * d.h / 10, (i + 1) * d.h / 10);
        let k = (lo..hi).fold(lo, |a, k| if p[k].abs() > p[a].abs() { k } else { a });
        (p[k].abs() >= 8.).then(|| ((x0 + 2 * k) as f64, (ya + (2 * i + 1) * d.h / 10) as f64, p[k].signum()))
    }).collect();
    if l.len() < 6 || l.iter().map(|l| l.2).sum::<f32>().abs() < l.len() as f32 - 1. { return None; }
    crease_line(&l.iter().map(|l| (l.0, l.1)).collect::<Vec<_>>(), cusp)
}
/// Each value the middle one of the k about it that are there.
fn smoothed(e: &[f64], k: usize) -> Vec<f64> { (0..e.len()).map(|x| median(e[x.saturating_sub(k / 2)..(x + k / 2 + 1).min(e.len())].iter().copied().filter(|v| v.is_finite()).collect())).collect() }
/// The columns of the sheet on top from the fold outwards, until its lower edge leaves its course.
fn columns(o: &Outline, start: i64, side: Side) -> Vec<usize> {
    let jump = 3.;
    let (top, bottom) = (smoothed(&o.top, 7), smoothed(&o.bottom, 7));
    let n = top.len() as i64;
    let xs: Vec<usize> = if side == Side::R { (start.max(0)..n).map(|x| x as usize).collect() } else { (0..=start.min(n - 1)).rev().map(|x| x as usize).collect() };
    let course = |e: &[f64], q: &[usize], x: usize| { let p = fit(&q.iter().map(|c| *c as f64).collect::<Vec<_>>(), &q.iter().map(|c| e[*c]).collect::<Vec<_>>(), true); p[1] * x as f64 + p[2] };
    let (mut out, mut seen): (Vec<usize>, Vec<usize>) = (vec![], vec![]);
    for x in xs {
        if !(top[x].is_finite() && bottom[x].is_finite()) { if out.len() > 40 { break; } continue; }
        if !o.hid[x] {
            // just so much is not a step: when it was, 4 mm of a page were lost (2023, the second sample)
            if seen.len() > 40 && (bottom[x] - course(&bottom, &seen[seen.len() - 8..], x)).abs() > jump + 1e-9 { break; }
            seen.push(x);
        }
        out.push(x);
    }
    // under a hand to the end: as long as the upper edge keeps its course
    if let Some(l) = seen.last().filter(|l| out.last() != Some(l)) {
        let k = out.iter().position(|x| x == l).unwrap() + 1;
        let q = &seen[seen.len().saturating_sub(8)..];
        let more = out[k..].iter().take_while(|x| top[**x].is_finite() && (top[**x] - course(&top, q, **x)).abs() <= 2. * jump).count();
        out.truncate(k + more);
    }
    out.sort_unstable();
    out
}
/// A curve through an edge; what lies off it is left out.
fn edge(e: &[f64], xs: &[usize]) -> Curve {
    let mut l: Vec<(f64, f64)> = xs.iter().filter(|x| e[**x].is_finite()).map(|x| (*x as f64, e[*x])).collect();
    let all = l.clone();
    let mut p = fit_4(&l);
    for _ in 0..3 {
        let off: Vec<f64> = all.iter().map(|l| (p.at(l.0) - l.1).abs()).collect();
        let most = (2.5 * median(off.clone())).max(2.);
        l = all.iter().zip(&off).filter(|(_, o)| **o <= most).map(|(l, _)| *l).collect();
        p = fit_4(&l);
    }
    p
}
/// v to so many places.
fn places(v: f64, n: usize) -> f64 { format!("{v:.n$}").parse().unwrap_or(v) }
/// The two pages of a spread; None: they were not found.
pub fn sheets(im: &Grey) -> Option<[Sheet; 2]> {
    let o = outline(im)?;
    let one;
    let g = if im.c == 1 { im } else { one = grey(im); &one };
    let cr = crease(g, &o).or_else(|| colour_crease(im, &o));
    let sc = SC as i64;
    // each page reaches to the far end of a crease that slants
    let (l, r) = cr.map_or((o.fold as i64 - FOLD_GAP, o.fold as i64 + FOLD_GAP), |c| ((c.1 + sc - 1).div_euclid(sc), c.0 / sc));
    let page = |side: Side, start: i64| -> Option<Sheet> {
        let xs = columns(&o, start, side);
        if xs.len() < 50 { return None; }
        let inset = (xs.len() / 60).max(2);
        let inner = &xs[inset..xs.len() - inset];
        let seen: Vec<usize> = inner.iter().copied().filter(|x| !o.hid[*x]).collect();
        if seen.len() < 5 { return None; }
        let (top, bottom) = (edge(&o.top, inner), edge(&o.bottom, &seen));
        let (a, b) = (xs[0] as i64, *xs.last().unwrap() as i64 + 1);
        let h = (median((a..b).map(|x| bottom.at(x as f64) - top.at(x as f64)).collect()) * SC as f64) as usize;
        // the corners at the spine, where the edges turn in
        let (st, sb) = (smoothed(&o.top, 3), smoothed(&o.bottom, 3));
        let cols: Vec<usize> = if side == Side::R { (a..b).take(40).map(|x| x as usize).collect() } else { (a..b).rev().take(40).map(|x| x as usize).collect() };
        let inward = |f: &dyn Fn(usize) -> f64| {
            let mut l: Vec<f64> = cols.iter().map(|&c| if st[c].is_finite() && sb[c].is_finite() && !o.hid[c] { places(f(c).clamp(0., 24.), 1) } else { 0. }).collect();
            let k = l.iter().position(|v| *v < 1.).unwrap_or(l.len());
            l[k..].fill(0.);
            l
        };
        let (cut_top, cut_bottom) = (inward(&|c| st[c] - top.at(c as f64)), inward(&|c| bottom.at(c as f64) - sb[c]));
        Some(Sheet { a, b, h, spine_right: side == Side::L, crease: cr.map(|c| (places(c.2, 6), places(c.3, 2))), cut_top, cut_bottom, top, bottom, press: None })
    };
    Some([page(Side::L, l)?, page(Side::R, r)?])
}

/// One page of the spread, straight between its edges. s: dots of the picture for one of the scan that was looked at. What is not the
/// page is white.
pub fn rectify(im: &Grey, p: &Sheet, s: f64) -> Grey {
    let k = SC as f64 * s;
    let xs: Vec<f32> = (round(p.a as f64 * k)..round(p.b as f64 * k)).map(|x| x as f32).collect();
    let on = |c: &Curve| -> Vec<f64> { xs.iter().map(|x| c.at(f64::from(*x / k as f32)) * k).collect() };
    let (ts, bs) = (on(&p.top), on(&p.bottom));
    let (w, h) = (xs.len(), round(p.h as f64 * s) as usize);
    let mut my = Real::new(w, h, 1);
    let mut mx = Real::new(w, h, 1);
    rows(&mut my.px, w, |y, r| { let v = f64::from(y as f32 / (h.max(2) - 1) as f32); for ((d, t), b) in r.iter_mut().zip(&ts).zip(&bs) { *d = (t + v * (b - t)) as f32; } });
    rows(&mut mx.px, w, |_, r| r.copy_from_slice(&xs));
    let mut o = remap(im, &mx, &my, w, h, 255);
    // the black ground comes in at round corners: near the page's edges, where it is black
    let small = eighth(im);
    let (book, _, v) = book(&small);
    let ground = both(&book, &v, |b, v| b == 0 && v < 50).map(f32::from);
    let there = Larger::new(&ground, im.w, im.h);
    let band = round(GROUND_BAND * s).max(1) as usize;
    let gap = (CREASE_GAP * s) as f32;
    // the corners at the spine: how far in, for each column of the straight page
    let turned = |cut: &[f64]| -> Vec<f64> {
        xs.iter().map(|x| {
            let c = f64::from(*x / k as f32);
            let c = if p.spine_right { (p.b - 1) as f64 - c } else { c - p.a as f64 };
            let n = cut.len();
            let at = |i: usize| f64::from(cut[i] as f32);
            if n == 0 || c > (n - 1) as f64 { return 0.; }
            if c <= 0. { return at(0) * k; }
            let i = (c as usize).min(n - 1);
            (if i + 1 < n { at(i) + (at(i + 1) - at(i)) * (c - i as f64) } else { at(i) }) * k
        }).collect()
    };
    let (ct, cb) = (turned(&p.cut_top), turned(&p.cut_bottom));
    let c = o.c;
    rows(&mut o.px, w * c, |y, r| {
        let my = my.row(y);
        for (x, d) in r.chunks_mut(c).enumerate() {
            let (qx, qy) = (xs[x], my[x]);
            let near = y < band || y + band >= h || x < band || x + band >= w;
            let past = p.crease.is_some_and(|(a, b)| { let at = a as f32 * qy + (b * s) as f32; if p.spine_right { qx > at - gap } else { qx < at + gap } });
            let corner = ct[x] > 0. && f64::from(qy) < ts[x] + ct[x] || cb[x] > 0. && f64::from(qy) > bs[x] - cb[x];
            if past || corner || near && there.at(qx, qy) > 0.5 { d.fill(255); }
        }
    });
    match &p.press { Some(f) => unpress(&o, f, s), None => o }
}
/// A small picture as if it were stretched to w x h, looked at in single places; 1 outside.
struct Larger<'a> { g: &'a Real, xs: Vec<(usize, usize, f32)>, ys: Vec<(usize, usize, f32)>, w: i64, h: i64 }
impl<'a> Larger<'a> {
    fn new(g: &'a Real, w: usize, h: usize) -> Self {
        let at = |from: usize, to: usize| { let s = 1. / (to as f64 / from as f64); (0..to).map(|d| { let f = (d as f64 + 0.5) * s - 0.5; let i = f.floor(); if i < 0. { (0, 0, 0.) } else if i as usize >= from - 1 { (from - 1, from - 1, 0.) } else { (i as usize, i as usize + 1, (f - i) as f32) } }).collect() };
        Larger { g, xs: at(g.w, w), ys: at(g.h, h), w: w as i64, h: h as i64 }
    }
    fn dot(&self, x: i64, y: i64) -> f32 {
        if x < 0 || y < 0 || x >= self.w || y >= self.h { return 1.; }
        let ((a, b, t), (c, d, u)) = (self.xs[x as usize], self.ys[y as usize]);
        let f = |r: &[f32]| r[a] + (r[b] - r[a]) * t;
        let (p, q) = (f(self.g.row(c)), f(self.g.row(d)));
        p + (q - p) * u
    }
    /// Between four dots, in 32nds.
    fn at(&self, x: f32, y: f32) -> f32 {
        let f = |v: f32| (v * 32.).round_ties_even() as i64;
        let (x, y) = (f(x), f(y));
        let (ix, iy, tx, ty) = (x >> 5, y >> 5, (x & 31) as f32 / 32., (y & 31) as f32 / 32.);
        self.dot(ix, iy) * ((1. - ty) * (1. - tx)) + self.dot(ix + 1, iy) * ((1. - ty) * tx) + self.dot(ix, iy + 1) * (ty * (1. - tx)) + self.dot(ix + 1, iy + 1) * (ty * tx)
    }
}

/// How a finger bends the rows beside it, from the rows themselves (g: a straight page, the hand white). None: it does not.
pub fn press(g: &Grey, hand: &Grey, scale: f64) -> Option<Press> {
    let (w, h) = (g.w, g.h);
    let on: Vec<bool> = (0..w).map(|x| (0..h).any(|y| hand.px[y * w + x] > 0)).collect();
    let (first, last) = (on.iter().position(|v| *v)?, on.iter().rposition(|v| *v)?);
    let (left, right) = (first == 0, last == w - 1);
    // from above or below, or across the page
    if left == right { return None; }
    let band = PRESS_BAND * scale;
    let tip = if left { last } else { first } as f64;
    let (ch, l) = page_rows(g);
    if ch == 0. { return None; }
    let xb = if left { tip + band } else { tip - band };
    let k: Vec<(f64, f64)> = l.iter().filter_map(|r| {
        let (x, y): (Vec<f64>, Vec<f64>) = r.glyphs.iter().filter(|g| g[3] - g[1] >= 0.8 * ch).map(|g| ((g[0] + g[2]) / 2., (g[1] + g[3]) / 2.)).filter(|m| if left { m.0 >= tip && m.0 < xb } else { m.0 <= tip && m.0 > xb }).unzip();
        let span = x.iter().copied().fold(f64::MIN, f64::max) - x.iter().copied().fold(f64::MAX, f64::min);
        (x.len() >= 3 && span >= band * 3. / 8.).then(|| (median(y.clone()), fit(&x, &y, true)[1]))
    }).collect();
    if k.len() < 3 { return None; }
    // print is level: what is left of a slope is the bend, if the rows agree on it
    let n = k.len() as f64;
    let mean = k.iter().map(|k| k.1).sum::<f64>() / n;
    let spread = (k.iter().map(|k| (k.1 - mean).powi(2)).sum::<f64>() / (n - 1.)).sqrt();
    let most = k.iter().map(|k| k.1.abs()).fold(0., f64::max);
    if mean.abs() / (spread / n.sqrt() + 1e-9) < 3. && most * band < 2. * 0.15 * ch { return None; }
    let step = round(32. * scale).max(8) as usize;
    let x0 = if left { 0 } else { ((tip - band) as i64).max(0) as usize };
    let x1 = if left { w.min((tip + band) as usize) } else { w };
    let (gw, gh) = ((x1 + step - x0).div_ceil(step), (h + step).div_ceil(step));
    let mut dy = vec![0f64; gw * gh];
    for (j, r) in dy.chunks_mut(gw).enumerate() {
        let y = (j * step) as f64;
        let (mut s, mut all) = (0., 0.);
        for k in &k { let v = (-0.5 * ((y - k.0) / (3. * ch)).powi(2)).exp(); s += v * k.1; all += v; }
        let slope = s / (all + 0.5);
        for (i, d) in r.iter_mut().enumerate() { let u = (x0 + i * step) as f64 - xb; *d = slope * if left { u.min(0.) } else { u.max(0.) }; }
    }
    if dy.iter().fold(0f64, |a, v| a.max(v.abs())) < 0.05 * ch { return None; }
    Some(Press { step, x0, dy: Real::of(gw, gh, 1, dy.iter().map(|v| places(v.clamp(-1.5 * ch, 1.5 * ch), 1) as f32).collect()) })
}
/// The rows beside a finger put back.
fn unpress(g: &Grey, f: &Press, s: f64) -> Grey {
    let (w, h, step) = (g.w, g.h, f.step as f64 * s);
    let n = |v: usize| round(v as f64 * step).max(1) as usize;
    let full = stretch_real(&f.dy.map(|v| v * s as f32), n(f.dy.w), n(f.dy.h));
    let a = round(f.x0 as f64 * s) as usize;
    let (mut mx, mut my) = (Real::new(w, h, 1), Real::new(w, h, 1));
    rows(&mut mx.px, w, |_, r| for (x, d) in r.iter_mut().enumerate() { *d = x as f32; });
    rows(&mut my.px, w, |y, r| { let l = full.row(y.min(full.h - 1)); for (x, d) in r.iter_mut().enumerate() { *d = y as f32 + if x >= a { l.get(x - a).copied().unwrap_or(0.) } else { 0. }; } });
    remap(g, &mx, &my, w, h, 255)
}

/// How far each dot is from the nearest that is on, by steps to the side (1), aslant (1.4) and as a knight's (2.1969).
fn distance(m: &Grey) -> Real {
    let (w, h) = (m.w, m.h);
    let n = w + 4;
    let far = 1e9f32;
    let mut t = vec![far; n * (h + 4)];
    let (b, c) = (1.4f32, 2.1969f32);
    for y in 0..h { for x in 0..w {
        let i = (y + 2) * n + x + 2;
        t[i] = if m.px[y * w + x] > 0 { 0. } else { (t[i - 2 * n - 1].min(t[i - 2 * n + 1]).min(t[i - n - 2]).min(t[i - n + 2]) + c).min(t[i - n - 1].min(t[i - n + 1]) + b).min(t[i - n].min(t[i - 1]) + 1.) };
    } }
    for y in (0..h).rev() { for x in (0..w).rev() {
        let i = (y + 2) * n + x + 2;
        if t[i] > 1. { t[i] = t[i].min(t[i + 2 * n - 1].min(t[i + 2 * n + 1]).min(t[i + n - 2]).min(t[i + n + 2]) + c).min(t[i + n - 1].min(t[i + n + 1]) + b).min(t[i + n].min(t[i + 1]) + 1.); }
    } }
    Real::of(w, h, 1, (0..h).flat_map(|y| t[(y + 2) * n + 2..][..w].iter().copied()).collect())
}
/// The hand on a page in colour: where it is with its shadow, and how far from the nearest print (0: on it; infinite: there is none).
/// scale: dots for one at 600 dpi.
pub fn hand(b: &Grey, scale: f64) -> Option<(Grey, f64)> {
    if b.c != 3 { return None; }
    let (w, h) = (b.w, b.h);
    let q = shrink(b, (w / 4).max(1), (h / 4).max(1));
    let (lab, l) = pieces(&skin(&q));
    // it comes in from outside: the picture's edge, or the white beyond the page's own
    let white = Grey::of(q.w, q.h, 1, q.px.chunks_exact(3).map(|p| u8::from(p.iter().all(|v| *v >= 250))).collect());
    let k = 2 * OUT_GAP + 1;
    let mut out = dilate(&from_outside(&white), k, k);
    for y in 0..q.h { for x in 0..q.w { if y < OUT_GAP || x < OUT_GAP || y + OUT_GAP >= q.h || x + OUT_GAP >= q.w { out.px[y * q.w + x] = 1; } } }
    let mut ok = vec![false; l.len()];
    for (l, o) in lab.px.iter().zip(&out.px) { if *o > 0 { ok[*l as usize] = true; } }
    for (i, p) in l.iter().enumerate() { ok[i] &= i > 0 && p.area as f64 >= HAND_MIN * scale * scale; }
    if !ok.contains(&true) { return None; }
    let skin = near(&filled(&lab.map(|l| u8::from(ok[l as usize]))), w, h);
    let mut g = grey(b);
    for (g, s) in g.px.iter_mut().zip(&skin.px) { if *s > 0 { *g = 255; } }
    let ink = flatten(&g, None, false).map(|v| u8::from(v < 110));
    let from_skin = distance(&skin);
    let rim = (RIM * scale) as f32;
    // print: dark marks that reach out of the finger's shadow and do not touch the edge
    let (lab, l): (Img<u32>, Vec<Blob>) = pieces(&ink);
    let mut far = vec![false; l.len()];
    for ((l, d), i) in lab.px.iter().zip(&from_skin.px).zip(&ink.px) { if *i > 0 && *d > rim { far[*l as usize] = true; } }
    for (i, p) in l.iter().enumerate() { far[i] &= i > 0 && p.x > 0 && p.y > 0 && p.x + p.w < w && p.y + p.h < h; }
    let printed = lab.map(|l| u8::from(far[l as usize]));
    let mut clear = f64::INFINITY;
    for (d, p) in from_skin.px.iter().zip(&printed.px) { if *p > 0 { clear = clear.min(f64::from(*d)); } }
    if clear.is_finite() && past_print(&skin, &printed, &from_skin, rim, round(3. * RIM * scale), REACH_INK * scale * scale) { clear = 0.; }
    let from_ink = distance(&printed);
    let mut m = skin;
    for ((m, a), b) in m.px.iter_mut().zip(&from_skin.px).zip(&from_ink.px) { if *a <= rim && *a < b / 2. { *m = 1; } }
    Some((m, clear))
}
/// Does the hand reach past where the print beside it begins? Then it hides some.
fn past_print(skin: &Grey, printed: &Grey, from_skin: &Real, rim: f32, band: i64, need: f64) -> bool {
    let (w, h) = (skin.w as i64, skin.h as i64);
    let (mut x0, mut x1, mut y0, mut y1) = (w, -1, h, -1);
    for y in 0..h { for x in 0..w { if skin.px[(y * w + x) as usize] > 0 { (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y)); } } }
    // print beside the hand and short of its tip, seen from each side
    let mut n = [0usize; 4];
    for y in 0..h { for x in 0..w {
        let i = (y * w + x) as usize;
        if printed.px[i] == 0 || from_skin.px[i] <= rim { continue; }
        if y >= y0 - band && y <= y1 + band { n[0] += usize::from(x < x1); n[1] += usize::from(x > x0); }
        if x >= x0 - band && x <= x1 + band { n[2] += usize::from(y < y1); n[3] += usize::from(y > y0); }
    } }
    [x0 == 0, x1 == w - 1, y0 == 0, y1 == h - 1].iter().zip(n).any(|(from, n)| *from && n as f64 >= need)
}
/// The page with the hand in the colour of the paper around it, for measuring its light only.
pub fn without_hand(b: &Grey, hand: &Grey) -> Grey {
    let ring = both(&dilate(hand, 61, 61), hand, |r, m| r > 0 && m == 0);
    if ring.px.iter().all(|r| *r == 0) { return b.clone(); }
    let paper: Vec<u8> = (0..b.c).map(|q| median(b.px.chunks_exact(b.c).zip(&ring.px).filter(|(_, r)| **r > 0).map(|(p, _)| f64::from(p[q])).collect()) as u8).collect();
    let mut o = b.clone();
    for (d, m) in o.px.chunks_exact_mut(b.c).zip(&hand.px) { if *m > 0 { d.copy_from_slice(&paper); } }
    o
}
