//! Straightening, and the record of each step that moves dots: a place on the scan and on the page can be told from each other.
//! (Refolio's geometry.py.)
use crate::illum::{ink, part};
use crate::img::{fit, median, open, pieces, sum_real, turn, warp, warp_near_rows, Affine, Grey, Real};
use std::thread;

/// Tables of a warp have a value every so many dots.
pub const STEP: f64 = 8.;

/// A printed upright rule: how far it leans (across for each dot down), how long, where.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule { pub lean: f64, pub long: usize, pub at: [usize; 4] }
/// How far the upright rules lean once the lines are level: a scan may be sheared, not only turned. None: no rules.
pub fn vertical_lean(g: &Grey) -> (Option<f64>, Vec<Rule>) {
    let (limit, scale, least) = (2f64, 2, 0.25);
    let m = ink(&part(g, scale));
    let (w, h) = (m.w as f64, m.h as f64);
    let (lab, b) = pieces(&open(&m, 1, (crate::img::round(h * 0.03) as usize).max(3)));
    let mut l: Vec<Rule> = b.iter().enumerate().skip(1).filter_map(|(i, b)| {
        let mid = b.x as f64 + b.w as f64 / 2.;
        if (b.h as f64) < least * h || b.w as f64 > b.h as f64 * limit.to_radians().tan() + 6. || !(0.08 * w < mid && mid < 0.92 * w) { return None; }
        let (mut ys, mut mids, mut wide) = (vec![], vec![], vec![]);
        for y in 0..b.h {
            let (mut n, mut s) = (0usize, 0usize);
            for (x, l) in lab.row(b.y + y)[b.x..b.x + b.w].iter().enumerate() { if *l as usize == i { n += 1; s += x; } }
            if n > 0 { ys.push(y as f64); mids.push(s as f64 / n as f64); wide.push(n as f64); }
        }
        let p = fit(&ys, &mids, true);
        let off = (ys.iter().zip(&mids).map(|(y, m)| (m - p[1] * y - p[2]).powi(2)).sum::<f64>() / ys.len() as f64).sqrt();
        if median(wide) > (0.004 * w).max(3.) || off > 1.5 { return None; }
        Some(Rule { lean: p[1], long: b.h, at: [b.x * scale, b.y * scale, (b.x + b.w) * scale, (b.y + b.h) * scale] })
    }).collect();
    l.sort_by(|a, b| a.lean.total_cmp(&b.lean).then(a.long.cmp(&b.long)).then(a.at.cmp(&b.at)));
    // the middle one by length
    let half = l.iter().map(|r| r.long).sum::<usize>() as f64 / 2.;
    let mut sum = 0.;
    let best = l.iter().find(|r| { sum += r.long as f64; sum >= half }).map(|r| r.lean);
    (best, l)
}
/// The turn (degrees, against the clock) that makes the lines of print level: the rows of ink stand out the most then.
pub fn estimate_skew(g: &Grey) -> f64 {
    let limit = 2f64;
    let m = ink(&part(g, 4));
    let (cx, cy) = (m.w as f64 / 2., m.h as f64 / 2.);
    let score = |a: f64| { let p = warp_near_rows(&m, &turn(cx, cy, a)); let d: Vec<f32> = p.windows(2).map(|q| { let d = q[1] as f32 - q[0] as f32; d * d }).collect(); sum_real(&d) };
    let best = |from: f64, to: f64, step: f64| -> f64 {
        // numpy's arange: its step is what is left of it after the first addition
        let (n, by) = (((to - from) / step).ceil() as usize, (from + step) - from);
        let l: Vec<f64> = (0..n).map(|i| from + i as f64 * by).collect();
        let cores = thread::available_parallelism().map_or(1, |c| c.get());
        let mut s = vec![0f32; n];
        thread::scope(|t| for (l, s) in l.chunks(n.div_ceil(cores)).zip(s.chunks_mut(n.div_ceil(cores))) { let score = &score; t.spawn(move || for (a, s) in l.iter().zip(s) { *s = score(*a); }); });
        // the first of those that are as good
        l[(0..n).fold(0, |a, i| if s[i] > s[a] { i } else { a })]
    };
    let a = best(-limit, limit + 1e-9, 0.1);
    best(a - 0.1, a + 0.1 + 1e-9, 0.02)
}
/// Turned about the middle, then sheared until upright rules are upright.
pub fn straighten_matrix(w: usize, h: usize, degrees: f64, shear: f64) -> Affine {
    let r = turn(w as f64 / 2., h as f64 / 2., degrees);
    let k = -shear * h as f64 / 2.;
    [[r[0][0] + shear * r[1][0], r[0][1] + shear * r[1][1], r[0][2] + shear * r[1][2] + k], r[1]]
}
pub fn straighten(g: &Grey, degrees: f64, shear: f64) -> (Grey, Affine) { let m = straighten_matrix(g.w, g.h, degrees, shear); (warp(g, &m, 255), m) }

pub type Point = (f64, f64);
/// For every STEP-th dot of a page the place it was taken from.
#[derive(Clone, Debug)]
pub struct Maps { pub x: Real, pub y: Real }
impl Maps {
    /// From the page to what it was made of; beyond the edge the last cell goes on.
    pub fn sample(&self, p: Point) -> Point {
        let (gx, gy) = (p.0 / STEP, p.1 / STEP);
        let (x0, y0) = (gx.floor().clamp(0., self.x.w as f64 - 2.), gy.floor().clamp(0., self.x.h as f64 - 2.));
        let (fx, fy, i) = (gx - x0, gy - y0, y0 as usize * self.x.w + x0 as usize);
        let f = |a: &Real| { let v = |k: usize| f64::from(a.px[k]); v(i) * (1. - fx) * (1. - fy) + v(i + 1) * fx * (1. - fy) + v(i + a.w) * (1. - fx) * fy + v(i + a.w + 1) * fx * fy };
        (f(&self.x), f(&self.y))
    }
    /// The other way, step by step: a warp is smooth and small.
    pub fn invert(&self, p: Point) -> Point { let mut q = p; for _ in 0..30 { let s = self.sample(q); let d = (s.0 - p.0, s.1 - p.1); q = (q.0 - d.0, q.1 - d.1); if d.0.abs().max(d.1.abs()) < 0.05 { break; } } q }
    /// The same for many, each as often as the slowest needs.
    pub fn invert_all(&self, want: &[Point]) -> Vec<Point> {
        let mut q = want.to_vec();
        for _ in 0..30 {
            let mut far = 0f64;
            for (q, p) in q.iter_mut().zip(want) { let s = self.sample(*q); let d = (s.0 - p.0, s.1 - p.1); *q = (q.0 - d.0, q.1 - d.1); far = far.max(d.0.abs()).max(d.1.abs()); }
            if far < 0.05 { break; }
        }
        q
    }
}
#[derive(Clone, Debug)]
pub enum Step { /** left, top, right, bottom */ Crop([i64; 4]), Affine(Affine), Warp(Maps) }
/// From the scan to a page, step by step.
#[derive(Clone, Debug, Default)]
pub struct Record { pub steps: Vec<Step> }
pub fn at(m: &Affine, p: Point) -> Point { (m[0][0] * p.0 + m[0][1] * p.1 + m[0][2], m[1][0] * p.0 + m[1][1] * p.1 + m[1][2]) }
impl Record {
    pub fn forward(&self, p: Point) -> Point { self.steps.iter().fold(p, |p, s| match s { Step::Crop(b) => (p.0 - b[0] as f64, p.1 - b[1] as f64), Step::Affine(m) => at(m, p), Step::Warp(w) => w.invert(p) }) }
    pub fn backward(&self, p: Point) -> Point { self.steps.iter().rev().fold(p, |p, s| match s { Step::Crop(b) => (p.0 + b[0] as f64, p.1 + b[1] as f64), Step::Affine(m) => at(&crate::img::back(m), p), Step::Warp(w) => w.sample(p) }) }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn there_and_back() {
        let f = |x: f64, y: f64| (x + 6. * (y / 90.).sin(), y + 4. * (x / 70.).cos());
        let mut m = Maps { x: Real::new(60, 80, 1), y: Real::new(60, 80, 1) };
        for j in 0..80 { for i in 0..60 { let q = f(i as f64 * STEP, j as f64 * STEP); m.x.px[j * 60 + i] = q.0 as f32; m.y.px[j * 60 + i] = q.1 as f32; } }
        let r = Record { steps: vec![Step::Crop([100, 50, 700, 900]), Step::Affine(straighten_matrix(600, 850, 0.7, 0.004)), Step::Warp(m)] };
        for p in [(150., 90.), (400., 500.), (560., 640.)] { let q = r.backward(r.forward(p)); assert!((q.0 - p.0).abs() < 0.1 && (q.1 - p.1).abs() < 0.1, "{p:?} {q:?}"); }
    }
}
