//! The line of a pen: steadied while it is drawn, as wide as the hand presses (or, with a mouse, as slowly as it goes), and
//! what an eraser leaves of it. Points in x, y, x, y ...; widths one a point.
use std::time::Instant;

/// Takes the tremble out of a moving point: strongly while it is slow, hardly when it is quick, so that the line does not
/// lag behind the hand (the 1 euro filter; Casiez, Roussel, Vogel 2012). In CSS pixels.
pub struct Steady { x: [f64; 2], v: [f64; 2], t: Instant }
impl Steady {
    pub fn new(x: f64, y: f64) -> Steady { Steady { x: [x, y], v: [0.; 2], t: Instant::now() } }
    pub fn step(&mut self, x: f64, y: f64) -> (f64, f64) { let dt = self.t.elapsed().as_secs_f64(); self.t = Instant::now(); self.after(x, y, dt) }
    pub fn after(&mut self, x: f64, y: f64, dt: f64) -> (f64, f64) {
        let dt = dt.clamp(0.001, 0.05);
        let part = |hz: f64| 1. / (1. + 1. / (std::f64::consts::TAU * hz * dt));
        let to = [x, y];
        for i in 0..2 { let v = (to[i] - self.x[i]) / dt; self.v[i] += (v - self.v[i]) * part(10.); }
        // chosen on kanji (2026-12-24): off the stroke by no more than the hand itself is, corners and hooks kept. Stronger
        // (2, 0.015, speed at 2) was smoother in long curves and took 4-9 % of the size off the corners of small ones
        let hz = 5. + 0.08 * self.v[0].hypot(self.v[1]);
        for i in 0..2 { self.x[i] += (to[i] - self.x[i]) * part(hz); }
        (self.x[0], self.x[1])
    }
    /// CSS pixels a second
    pub fn speed(&self) -> f64 { self.v[0].hypot(self.v[1]) }
}
/// A fountain pen's nib. down, over: how wide a line down the page and one across it are, in points; thin, wide: the shares
/// of that with no weight on the pen and with all of it.
pub struct Nib { pub code: &'static str, pub name: &'static str, down: f32, over: f32, thin: f32, wide: f32 }
/// down, over in millimetres
const fn nib(code: &'static str, name: &'static str, down: f32, over: f32, thin: f32, wide: f32) -> Nib { Nib { code, name, down: down * 72. / 25.4, over: over * 72. / 25.4, thin, wide } }
/// The common kinds of nibs, by their common names; no maker's special ones are added (the user's decision, 2026-12-24). As wide as
/// those of Pilot's Custom 74 (the user, 2026-12-29). Pilot gives no millimetres; a shop measured F 0.3, FM 0.4, M 0.45, B 0.55 and
/// EF "around 0.1" (yosekastationery.com), which is less than a dot of a screen: it is 0.2 here. Not measured: BB, music, stub, brush,
/// and how far each gives.
pub const NIBS: [Nib; 11] = [
    nib("ef", "極細", 0.2, 0.2, 0.6, 1.4),
    nib("f", "細字", 0.3, 0.3, 0.6, 1.4),
    nib("mf", "中細", 0.4, 0.4, 0.6, 1.4),
    nib("m", "中字", 0.45, 0.45, 0.6, 1.4),
    nib("b", "太字", 0.55, 0.55, 0.6, 1.4),
    nib("bb", "極太", 0.75, 0.75, 0.6, 1.4),
    nib("soft-f", "やわらかい細字", 0.3, 0.3, 0.4, 2.0),
    nib("soft-m", "やわらかい中字", 0.45, 0.45, 0.4, 1.8),
    nib("stub", "スタブ（縦太・横細）", 0.7, 0.35, 0.75, 1.25),
    nib("music", "楽譜用（縦特太・横細）", 0.9, 0.35, 0.75, 1.25),
    nib("brush", "筆（強弱が大きい）", 0.8, 0.8, 0.15, 2.2),
];
impl Nib {
    /// Over how long a piece of the line its direction is taken.
    pub fn reach(&self) -> f32 { self.down.max(1.) }
    /// The widest line it can give.
    pub fn most(&self) -> f32 { self.down.max(self.over) * self.wide }
    /// How wide it is, for telling the person.
    pub fn millimetres(&self) -> f32 { self.down * 25.4 / 72. }
    /// How hard it gives: what of a stroke's ends runs out thin without a pen's pressure.
    fn soft(&self) -> f32 { ((self.wide - self.thin - 0.4) / 1.4).clamp(0.1, 1.) }
    /// The widths along a line, from how it was pressed (0 to 1) and where it goes.
    pub fn widths(&self, p: &[f32], press: &[f32]) -> Vec<f32> {
        let n = p.len() / 2;
        // the direction over about the nib's own width: not every tremble turns it
        let reach = self.reach();
        let mut v: Vec<f32> = (0..n).map(|i| {
            let q = at(p, i);
            let a = (0..i).rev().map(|j| at(p, j)).find(|a| far(*a, q) >= reach).unwrap_or(at(p, 0));
            let b = (i + 1..n).map(|j| at(p, j)).find(|b| far(*b, q) >= reach).unwrap_or(at(p, n - 1));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let l = dx.hypot(dy);
            let w = if l > 0. { (self.down * dy / l).hypot(self.over * dx / l) } else { (self.down + self.over) / 2. };
            // one half: as wide as it is called
            let k = press.get(i).copied().unwrap_or(0.5).clamp(0., 1.);
            w * if k < 0.5 { self.thin + (1. - self.thin) * 2. * k } else { 1. + (self.wide - 1.) * (2. * k - 1.) }
        }).collect();
        for _ in 0..2 { let o = v.clone(); for i in 1..n.saturating_sub(1) { v[i] = (o[i - 1] + 2. * o[i] + o[i + 1]) / 4.; } }
        v
    }
    /// Pressing as a hand would, for one that cannot be felt (a mouse): lighter where it is quick, light at both ends.
    pub fn ends(&self, p: &[f32], press: &mut [f32]) {
        let n = p.len() / 2;
        if n < 3 { return; }
        let way: Vec<f32> = std::iter::once(0.).chain((1..n).scan(0., |s, i| { *s += far(at(p, i - 1), at(p, i)); Some(*s) })).collect();
        let all = way[n - 1];
        // set down quickly, lifted slowly
        let (a, b) = ((self.down * 1.5).min(all * 0.2).max(0.1), (self.down * (2. + 8. * self.soft())).min(all * 0.45).max(0.1));
        for i in 0..n { press[i] *= (0.45 + 0.55 * way[i] / a).min(1.) * (1. - self.soft() * 0.95 - 0.05 + (self.soft() * 0.95 + 0.05) * (all - way[i]) / b).min(1.); }
    }
}
/// How hard one usually presses, until it is known: tablets differ, and hands do more.
pub const HAND: f32 = 0.35;
/// A pen's pressure as this hand means it: one half is how it usually presses, one is as hard as it goes.
pub fn felt(p: f32, usual: f32) -> f32 {
    let (p, u) = (p.clamp(0., 1.), usual.clamp(0.12, 0.65));
    if p < u { 0.5 * p / u } else { 0.5 + 0.5 * ((p - u) / (1.4 * u).min(1. - u)).min(1.) }
}
/// How hard the pen is pressed, evened out. press: 0 to 1 as `felt`, None from a mouse, which presses less when it is quick.
pub fn weigh(last: f32, press: Option<f32>, speed: f64) -> f32 {
    let to = match press { Some(p) => p.clamp(0., 1.), None => (0.75 - speed as f32 / 1600.).clamp(0.2, 0.75) };
    last + (to - last) * if press.is_some() { 0.5 } else { 0.2 }
}
fn at(p: &[f32], i: usize) -> (f32, f32) { (p[2 * i], p[2 * i + 1]) }
fn far(a: (f32, f32), b: (f32, f32)) -> f32 { (a.0 - b.0).hypot(a.1 - b.1) }

/// When the pen is lifted: the last unevenness goes, corners and ends stay where they are.
pub fn even(p: &mut Vec<f32>, times: usize) {
    let n = p.len() / 2;
    for _ in 0..times {
        let old = p.clone();
        for i in 1..n.saturating_sub(1) {
            let (a, b, c) = (at(&old, i - 1), at(&old, i), at(&old, i + 1));
            let (u, v) = ((b.0 - a.0, b.1 - a.1), (c.0 - b.0, c.1 - b.1));
            let cos = (u.0 * v.0 + u.1 * v.1) / (u.0.hypot(u.1) * v.0.hypot(v.1)).max(1e-6);
            if cos < 0.5 { continue; }
            p[2 * i] = (a.0 + 2. * b.0 + c.0) / 4.;
            p[2 * i + 1] = (a.1 + 2. * b.1 + c.1) / 4.;
        }
    }
}
/// Is it as good as a straight line? (held still at its end, it becomes one)
pub fn straight(p: &[f32]) -> bool {
    let n = p.len() / 2;
    if n < 2 { return false; }
    let (a, b) = (at(p, 0), at(p, n - 1));
    let l = far(a, b);
    l > 1. && (0..n).all(|i| { let q = at(p, i); (((q.0 - a.0) * (b.1 - a.1) - (q.1 - a.1) * (b.0 - a.0)).abs() / l) < 0.07 * l })
}

/// Points this many away are not felt by the evening out of the line, the smoothing of the widths and of the curve.
const FELT: usize = 8;
/// The first point that may look different when more points come after these.
pub fn settled(p: &[f32], reach: f32) -> usize {
    let n = p.len() / 2;
    if n == 0 { return 0; }
    (0..n - 1).rev().find(|i| far(at(p, *i), at(p, n - 1)) >= reach).unwrap_or(0).saturating_sub(FELT)
}
/// The pieces of a line that are needed to draw a place as if the whole line were drawn: those `near` it, with as much at both
/// ends as is felt there.
pub fn runs(p: &[f32], reach: f32, near: impl Fn(&[f32]) -> bool) -> Vec<std::ops::Range<usize>> {
    let n = p.len() / 2;
    let mut out: Vec<std::ops::Range<usize>> = vec![];
    if n < 2 { return if n == 1 { vec![0..1] } else { out }; }
    for i in (0..n - 1).filter(|i| near(&p[2 * i..2 * i + 4])) {
        if out.last().is_some_and(|r| r.end > i + 1 + FELT) { continue; }
        let a = (0..i).rev().find(|j| far(at(p, *j), at(p, i)) >= reach).unwrap_or(0).saturating_sub(FELT);
        let b = ((i + 2..n).find(|j| far(at(p, *j), at(p, i + 1)) >= reach).unwrap_or(n - 1) + 1 + FELT).min(n);
        match out.last_mut() { Some(r) if r.end >= a => r.end = b.max(r.end), _ => out.push(a..b) }
    }
    out
}

/// The points of a line close together (at most `step` apart), with widths where it has them.
fn dense(p: &[f32], v: &[f32], step: f32) -> (Vec<(f32, f32)>, Vec<f32>) {
    let n = p.len() / 2;
    let (mut out, mut w) = (vec![], vec![]);
    for i in 0..n {
        let b = at(p, i);
        if i > 0 {
            let a = at(p, i - 1);
            let k = (far(a, b) / step).ceil().max(1.) as usize;
            for j in 1..k { let f = j as f32 / k as f32; out.push((a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)); if !v.is_empty() { w.push(v[i - 1] + (v[i] - v[i - 1]) * f); } }
        }
        out.push(b);
        if !v.is_empty() { w.push(v[i]); }
    }
    (out, w)
}
/// What is left of a line after a round eraser went from a to b. None: it was not touched.
pub fn rub(p: &[f32], v: &[f32], w: f32, a: (f32, f32), b: (f32, f32), r: f32) -> Option<Vec<(Vec<f32>, Vec<f32>)>> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = dx * dx + dy * dy;
    let near = |q: (f32, f32), by: f32| { let f = if l > 0. { (((q.0 - a.0) * dx + (q.1 - a.1) * dy) / l).clamp(0., 1.) } else { 0. }; far(q, (a.0 + f * dx, a.1 + f * dy)) < by };
    let (d, dv) = dense(p, v, (r / 4.).clamp(0.2, 1.5));
    // the round end of what is left must not reach into the eraser
    let gone: Vec<bool> = d.iter().enumerate().map(|(i, q)| near(*q, r + dv.get(i).copied().unwrap_or(w) / 2.)).collect();
    if !gone.contains(&true) { return None; }
    let mut out = vec![];
    let mut i = 0;
    while i < d.len() {
        if gone[i] { i += 1; continue; }
        let j = (i..d.len()).find(|j| gone[*j]).unwrap_or(d.len());
        let long: f32 = d[i..j].windows(2).map(|q| far(q[0], q[1])).sum();
        // crumbs go too, but not a dot that was not touched
        if long > w * 0.3 { out.push((d[i..j].iter().flat_map(|q| [q.0, q.1]).collect(), if dv.is_empty() { vec![] } else { dv[i..j].to_vec() })); }
        i = j;
    }
    Some(out)
}
/// The same for a box over words (x, y, w, h, 1 when it runs down): what is left along the line.
pub fn rub_box(q: [f32; 5], a: (f32, f32), b: (f32, f32), r: f32) -> Option<Vec<[f32; 5]>> {
    let down = q[4] != 0.;
    let (x0, x1, y0, y1) = (a.0.min(b.0) - r, a.0.max(b.0) + r, a.1.min(b.1) - r, a.1.max(b.1) + r);
    if x1 < q[0] || x0 > q[0] + q[2] || y1 < q[1] || y0 > q[1] + q[3] { return None; }
    let (from, long, c0, c1) = if down { (q[1], q[3], y0, y1) } else { (q[0], q[2], x0, x1) };
    let piece = |s: f32, l: f32| if down { [q[0], s, q[2], l, 1.] } else { [s, q[1], l, q[3], 0.] };
    let mut out = vec![];
    if c0 - from > 1. { out.push(piece(from, c0 - from)); }
    if from + long - c1 > 1. { out.push(piece(c1, from + long - c1)); }
    Some(out)
}
/// Fewer points for the same line and widths (Douglas-Peucker, the width as a third way to differ).
pub fn thin(p: &[f32], v: &[f32], by: f32) -> (Vec<f32>, Vec<f32>) {
    let n = p.len() / 2;
    let mut keep = vec![false; n];
    (keep[0], keep[n - 1]) = (true, true);
    let mut todo = vec![(0, n - 1)];
    while let Some((a, b)) = todo.pop() {
        let (pa, pb) = (at(p, a), at(p, b));
        let (dx, dy) = (pb.0 - pa.0, pb.1 - pa.1);
        let l = dx.hypot(dy);
        let mut worst = (by, None);
        for k in a + 1..b {
            let q = at(p, k);
            let (ex, ey) = (q.0 - pa.0, q.1 - pa.1);
            let mut d = if l > 0. { (ex * dy - ey * dx).abs() / l } else { ex.hypot(ey) };
            if !v.is_empty() { let f = (k - a) as f32 / (b - a) as f32; d = d.max((v[k] - v[a] - (v[b] - v[a]) * f).abs() / 2.); }
            if d > worst.0 { worst = (d, Some(k)); }
        }
        if let Some(k) = worst.1 { keep[k] = true; todo.push((a, k)); todo.push((k, b)); }
    }
    let r = |v: f32| (v * 100.).round() / 100.;
    ((0..n).filter(|k| keep[*k]).flat_map(|k| [r(p[2 * k]), r(p[2 * k + 1])]).collect(), if v.is_empty() { vec![] } else { (0..n).filter(|k| keep[*k]).map(|k| r(v[k])).collect() })
}
#[cfg(test)]
mod tests {
    use super::*;
    /// The end of a line drawn alone is as wide as in the whole line; and nothing before `settled` changes with new points.
    #[test]
    fn pieces_are_as_the_whole() {
        let p: Vec<f32> = (0..400).flat_map(|i| { let t = i as f32 * 0.05; [200. + 90. * t.cos() + 0.4 * (t * 31.).sin(), 200. + 70. * (t * 1.7).sin()] }).collect();
        let press: Vec<f32> = (0..400).map(|i| 0.5 + 0.4 * (i as f32 * 0.3).sin()).collect();
        for n in &NIBS {
            let all = n.widths(&p, &press);
            for end in [2usize, 9, 40, 200, 399] {
                let s = settled(&p[..2 * end], n.reach());
                let part = n.widths(&p[..2 * end], &press[..end]);
                for i in 0..s { assert!((part[i] - all[i]).abs() < 1e-4, "{} {end} {i}", n.code); }
                // and so it is with the line evened out while it is drawn
                let (mut q, mut whole) = (p[..2 * end].to_vec(), p.clone());
                even(&mut q, 2);
                even(&mut whole, 2);
                let (s, a, b) = (settled(&q, n.reach()), n.widths(&q, &press[..end]), n.widths(&whole, &press));
                for i in 0..s { assert!((a[i] - b[i]).abs() < 1e-4 && far(at(&q, i), at(&whole, i)) < 1e-4, "{} {end} {i}", n.code); }
            }
            let hit = |q: &[f32]| q[0] > 200. && q[0] < 215. && q[1] > 180. && q[1] < 260.;
            let l = runs(&p, n.reach(), hit);
            assert!(!l.is_empty() && l.windows(2).all(|w| w[0].end < w[1].start));
            for i in (0..399).filter(|i| hit(&p[2 * i..2 * i + 4])) {
                let r = l.iter().find(|r| r.contains(&i) && r.contains(&(i + 1))).expect("in a piece");
                let v = n.widths(&p[2 * r.start..2 * r.end], &press[r.clone()]);
                for j in [i, i + 1] { assert!((v[j - r.start] - all[j]).abs() < 1e-4, "{} {j}", n.code); }
            }
        }
        assert_eq!((runs(&[1., 2.], 0., |_| true), runs(&[], 0., |_| true)), (vec![0..1], vec![]));
    }
    #[test]
    fn a_trembling_hand_is_steadied_and_not_left_behind() {
        // 125 points a second along a sine, whole pixels and a tremble
        let (mut s, mut raw, mut out, mut lag) = (Steady::new(0., 300.), 0f64, 0f64, 0f64);
        let good = |t: f64| (t * 400., 300. + 80. * (t * 5.).sin());
        let mut last: Vec<(f64, f64)> = vec![]; let mut lr: Vec<(f64, f64)> = vec![];
        for i in 1..250 {
            let t = f64::from(i) * 0.008;
            let g = good(t);
            let shake = f64::from([1, -1, 0, 1, 0, -1, -1, 1][i as usize % 8]) * 0.7;
            let r = ((g.0 + shake).round(), (g.1 - shake).round());
            let q = s.after(r.0, r.1, 0.008);
            last.push(q); lr.push(r);
            if i > 20 { lag = lag.max((q.0 - g.0).hypot(q.1 - g.1)); }
        }
        // unevenness: how far each point is off the middle of its neighbours
        let mut own = 0f64;
        let g: Vec<(f64, f64)> = (1..250).map(|i| good(f64::from(i) * 0.008)).collect();
        for (l, e) in [(&last, &mut out), (&lr, &mut raw), (&g, &mut own)] { for w in l.windows(3).skip(20) { *e += (w[1].0 - (w[0].0 + w[2].0) / 2.).hypot(w[1].1 - (w[0].1 + w[2].1) / 2.); } }
        println!("unevenness {raw:.1} -> {out:.1} (the curve's own {own:.1}), lag {lag:.1} px");
        // own: of the curve itself
        assert!(out - own < (raw - own) * 0.8 && lag < 3.5, "{raw} {out} {lag}");
    }
    #[test]
    fn a_small_corner_stays_a_corner() {
        // a stroke of a kanji 48 px large: right, then down, 330 px a second, 240 points a second
        let mut s = Steady::new(0., 0.);
        let mut p = vec![0., 0.];
        let way = |d: f64| if d < 30. { (d, 0.) } else { (30., d - 30.) };
        for i in 1..=44 { let q = way(f64::from(i) * 1.375); let r = s.after(q.0, q.1, 1. / 240.); p.extend([r.0 as f32, r.1 as f32]); }
        even(&mut p, 2);
        let off = (0..p.len() / 2).map(|i| far(at(&p, i), (30., 0.))).fold(f32::MAX, f32::min);
        assert!(off < 1.3, "{off} px off the corner");
    }
    #[test]
    fn a_line_keeps_its_shape_with_fewer_points() {
        let p: Vec<f32> = (0..=100).flat_map(|i| [i as f32, if i < 50 { 0. } else { (i - 50) as f32 }]).collect();
        assert_eq!(thin(&p, &[], 0.15).0, [0., 0., 50., 0., 100., 50.]);
        assert_eq!(thin(&[3., 4.], &[1.], 0.15), (vec![3., 4.], vec![1.]));
        let v: Vec<f32> = (0..=100).map(|i| if i < 30 { 1. } else { 3. }).collect();
        assert!(thin(&p, &v, 0.15).1.len() > 3);
    }
    #[test]
    fn an_eraser_leaves_two_ends() {
        let l = rub(&[0., 0., 100., 0.], &[], 2., (50., -5.), (50., 5.), 4.).unwrap();
        assert_eq!(l.len(), 2);
        let (a, b) = (l[0].0[l[0].0.len() - 2], l[1].0[0]);
        assert!((44. ..=45.01).contains(&a) && (54.99..56.).contains(&b), "{a} {b}");
        assert!(rub(&[0., 0., 100., 0.], &[], 2., (50., 20.), (60., 20.), 4.).is_none());
        assert!(rub(&[0., 0., 5., 0.], &[1., 2.], 2., (2., 0.), (3., 0.), 9.).unwrap().is_empty());
        assert_eq!(rub_box([0., 0., 100., 10., 0.], (50., 5.), (50., 5.), 5.).unwrap(), [[0., 0., 45., 10., 0.], [55., 0., 45., 10., 0.]]);
    }
    #[test]
    fn nibs_differ_as_they_should() {
        let nib = |c: &str| NIBS.iter().find(|n| n.code == c).unwrap();
        let mid = |c: &str, p: &[f32], w: f32| { let v = nib(c).widths(p, &vec![w; p.len() / 2]); v[v.len() / 2] };
        let (down, over) = ([0., 0., 0., 10., 0., 20., 0., 30.], [0., 0., 10., 0., 20., 0., 30., 0.]);
        assert!(mid("stub", &down, 0.5) > 1.8 * mid("stub", &over, 0.5) && mid("f", &down, 0.5) == mid("f", &over, 0.5));
        let give = |c: &str| mid(c, &down, 1.) / mid(c, &down, 0.);
        assert!(give("brush") > 8. && give("soft-f") > 4. && (2. ..2.5).contains(&give("f")));
    }
    #[test]
    fn a_light_hand_and_a_heavy_one_write_alike() {
        for u in [0.15, 0.35, 0.6] {
            assert_eq!((felt(0., u), felt(u, u), felt(1., u)), (0., 0.5, 1.));
            // a third more or less than usual is seen
            let f = |p: f32| { let l = [0., 0., 0., 10., 0., 20.]; NIBS[1].widths(&l, &[felt(p, u); 3])[1] };
            assert!(f(u * 1.33) > 1.08 * f(u) && f(u * 0.67) < 0.9 * f(u), "{u}");
        }
    }
    #[test]
    fn nearly_straight() { assert!(straight(&[0., 0., 50., 2., 100., 0.])); assert!(!straight(&[0., 0., 50., 30., 100., 0.])); }
}
