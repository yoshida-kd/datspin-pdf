//! The few operations on pictures that are needed, with the results of OpenCV 4 (its rounding, its borders): the measures in the
//! rest of the program were tuned on those.
use std::thread;

/// Rows of values, `c` for each dot.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Img<T> { pub w: usize, pub h: usize, pub c: usize, pub px: Vec<T> }
pub type Grey = Img<u8>;
pub type Real = Img<f32>;
impl<T: Copy + Default + Send + Sync> Img<T> {
    pub fn new(w: usize, h: usize, c: usize) -> Self { Img { w, h, c, px: vec![T::default(); w * h * c] } }
    pub fn of(w: usize, h: usize, c: usize, px: Vec<T>) -> Self { assert_eq!(px.len(), w * h * c); Img { w, h, c, px } }
    pub fn row(&self, y: usize) -> &[T] { let n = self.w * self.c; &self.px[y * n..(y + 1) * n] }
    /// The same place of each, on all cores.
    pub fn map<U: Copy + Default + Send + Sync>(&self, f: impl Fn(T) -> U + Sync) -> Img<U> { let mut o = Img::new(self.w, self.h, self.c); let n = self.w * self.c; rows(&mut o.px, n, |y, r| for (d, s) in r.iter_mut().zip(self.row(y)) { *d = f(*s); }); o }
    pub fn cut(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> Self { Img { w: x1 - x0, h: y1 - y0, c: self.c, px: (y0..y1).flat_map(|y| self.row(y)[x0 * self.c..x1 * self.c].iter().copied()).collect() } }
    pub fn turned(&self) -> Self {
        assert_eq!(self.c, 1);
        let mut o = Img::new(self.h, self.w, 1);
        // in squares: a column of a large page is one miss of the cache after the other
        let (w, h) = (self.w, self.h);
        rows(&mut o.px, h * 64, |k, part| { let x0 = k * 64; for y0 in (0..h).step_by(64) { for (i, r) in part.chunks_mut(h).enumerate() { for y in y0..(y0 + 64).min(h) { r[y] = self.px[y * w + x0 + i]; } } } });
        o
    }
}
/// Every row (n values) of `px`, shared out among the cores.
pub fn rows<T: Send>(px: &mut [T], n: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    if n == 0 || px.is_empty() { return; }
    let all = px.len().div_ceil(n);
    let cores = thread::available_parallelism().map_or(1, |c| c.get()).min(all);
    if cores < 2 || px.len() < 40_000 { for (y, r) in px.chunks_mut(n).enumerate() { f(y, r); } return; }
    let each = all.div_ceil(cores);
    thread::scope(|s| for (k, part) in px.chunks_mut(each * n).enumerate() { let f = &f; s.spawn(move || for (i, r) in part.chunks_mut(n).enumerate() { f(k * each + i, r); }); });
}
/// Outside the picture: as in a mirror that stands on the last dot (BORDER_REFLECT_101).
pub fn mirror(i: isize, n: usize) -> usize { if n == 1 { return 0; } let m = 2 * (n as isize - 1); let k = i.rem_euclid(m); (if k >= n as isize { m - k } else { k }) as usize }
/// Half to even, as the processor does it.
pub fn round(v: f64) -> i64 { v.round_ties_even() as i64 }

// ---- the largest and smallest in a box
/// Of each run of k values about the place, over one row; outside there is nothing. (van Herk: three comparisons, however long k is.)
fn run<T: Copy>(src: &[T], out: &mut [T], k: usize, none: T, f: impl Fn(T, T) -> T, buf: &mut Vec<T>) {
    let (n, a) = (src.len(), k / 2);
    if k == 1 { out.copy_from_slice(src); return; }
    let m = (n + 2 * k).div_ceil(k) * k;
    buf.clear();
    buf.resize(3 * m, none);
    let (p, rest) = buf.split_at_mut(m);
    let (l, r) = rest.split_at_mut(m);
    p[a..a + n].copy_from_slice(src);
    for i in 0..m { l[i] = if i % k == 0 { p[i] } else { f(l[i - 1], p[i]) }; }
    for i in (0..m).rev() { r[i] = if i % k == k - 1 { p[i] } else { f(r[i + 1], p[i]) }; }
    for i in 0..n { out[i] = f(r[i], l[i + k - 1]); }
}
/// In a box of kw x kh about each dot (an even one reaches one further to the left and up): the most by `f`, `none` being less than all.
pub fn boxed<T: Copy + Default + Send + Sync>(g: &Img<T>, kw: usize, kh: usize, none: T, f: impl Fn(T, T) -> T + Copy + Sync) -> Img<T> {
    let across = |g: &Img<T>, k: usize| { if k == 1 { return g.clone(); } let mut o = Img::new(g.w, g.h, 1); rows(&mut o.px, g.w * 16, |j, part| { let mut b = vec![]; for (i, r) in part.chunks_mut(g.w).enumerate() { run(g.row(j * 16 + i), r, k, none, f, &mut b); } }); o };
    let o = across(g, kw);
    if kh == 1 { return o; }
    across(&o.turned(), kh).turned()
}
/// Dilated (big) or eroded.
pub fn box_of(g: &Grey, kw: usize, kh: usize, big: bool) -> Grey { if big { boxed(g, kw, kh, 0, u8::max) } else { boxed(g, kw, kh, 255, u8::min) } }
pub fn open_real(g: &Real, kw: usize, kh: usize) -> Real { boxed(&boxed(g, kw, kh, f32::MAX, f32::min), kw, kh, f32::MIN, f32::max) }
pub fn dilate(g: &Grey, kw: usize, kh: usize) -> Grey { box_of(g, kw, kh, true) }
pub fn open(g: &Grey, kw: usize, kh: usize) -> Grey { box_of(&box_of(g, kw, kh, false), kw, kh, true) }
pub fn close(g: &Grey, kw: usize, kh: usize) -> Grey { box_of(&box_of(g, kw, kh, true), kw, kh, false) }
/// How much darker than what is around it: thin dark strokes.
pub fn blackhat(g: &Grey, kw: usize, kh: usize) -> Grey { let mut o = close(g, kw, kh); rows(&mut o.px, g.w, |y, r| for (d, s) in r.iter_mut().zip(g.row(y)) { *d -= *s; }); o }

// ---- Gaussian
fn bell(n: usize, sigma: f64) -> Vec<f64> { let m = (n as f64 - 1.) / 2.; let v: Vec<f64> = (0..n).map(|i| (-0.5 / (sigma * sigma) * (i as f64 - m).powi(2)).exp()).collect(); let s: f64 = v.iter().sum(); v.into_iter().map(|x| x / s).collect() }
/// In 256ths that make 256 together, the error handed on from the edge to the middle.
fn bell_256(sigma: f64) -> Vec<u32> {
    let n = (round(sigma * 6. + 1.) | 1) as usize;
    let k = bell(n, sigma);
    let mut o = vec![0i64; n];
    let (mut err, mut sum) = (0., 0);
    for i in 0..n / 2 { let v = k[i] * 256. + err; let r = round(v); err = v - r as f64; (o[i], o[n - 1 - i]) = (r, r); sum += r; }
    o[n / 2] = 256 - 2 * sum;
    o.into_iter().map(|v| v as u32).collect()
}
/// Of bytes, in whole numbers.
pub fn blur(g: &Grey, sx: f64, sy: f64) -> Grey {
    let (kx, ky) = (bell_256(sx), bell_256(sy));
    let (w, h, c) = (g.w, g.h, g.c);
    let n = w * c;
    let mut t = Img::<u16>::new(w, h, c);
    let rx = kx.len() / 2;
    rows(&mut t.px, n, |y, r| {
        let s = g.row(y);
        // with the borders beside it
        let mut p = vec![0u8; n + 2 * rx * c];
        for i in 0..w + 2 * rx { let x = mirror(i as isize - rx as isize, w); p[i * c..(i + 1) * c].copy_from_slice(&s[x * c..(x + 1) * c]); }
        let mut sum = vec![0u32; n];
        for (j, k) in kx.iter().enumerate().filter(|k| *k.1 > 0) { for (d, v) in sum.iter_mut().zip(&p[j * c..]) { *d += k * u32::from(*v); } }
        for (d, v) in r.iter_mut().zip(&sum) { *d = *v as u16; }
    });
    let ry = ky.len() / 2;
    let mut o = Grey::new(w, h, c);
    rows(&mut o.px, n, |y, r| {
        let mut sum = vec![0x8000u32; n];
        for (j, k) in ky.iter().enumerate().filter(|k| *k.1 > 0) { let s = t.row(mirror(y as isize + j as isize - ry as isize, h)); for (d, v) in sum.iter_mut().zip(s) { *d += k * u32::from(*v); } }
        for (d, v) in r.iter_mut().zip(&sum) { *d = (*v >> 16) as u8; }
    });
    o
}
/// d = d + k * s, rounded once where the processor can (OpenCV does; the last digit decides where a sum of 1 is cut to a byte).
#[inline(always)]
fn add_all(d: &mut [f32], s: &[f32], k: f32) { for (d, s) in d.iter_mut().zip(s) { *d = s.mul_add(k, *d); } }
#[inline(always)]
fn add_both(d: &mut [f32], a: &[f32], b: &[f32], k: f32) { for ((d, a), b) in d.iter_mut().zip(a).zip(b) { *d = (a + b).mul_add(k, *d); } }
#[cfg(target_arch = "x86_64")]
mod fused {
    #[target_feature(enable = "avx2,fma")]
    pub fn all(d: &mut [f32], s: &[f32], k: f32) { super::add_all(d, s, k) }
    #[target_feature(enable = "avx2,fma")]
    pub fn both(d: &mut [f32], a: &[f32], b: &[f32], k: f32) { super::add_both(d, a, b, k) }
    pub fn here() -> bool { std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("fma") }
}
fn sum_all(d: &mut [f32], s: &[f32], k: f32) {
    #[cfg(target_arch = "x86_64")]
    {
        // SAFETY: the processor has been asked
        if fused::here() { return unsafe { fused::all(d, s, k) }; }
        for (d, s) in d.iter_mut().zip(s) { *d += s * k; }
    }
    #[cfg(not(target_arch = "x86_64"))]
    add_all(d, s, k)
}
fn sum_both(d: &mut [f32], a: &[f32], b: &[f32], k: f32) {
    #[cfg(target_arch = "x86_64")]
    {
        // SAFETY: the processor has been asked
        if fused::here() { return unsafe { fused::both(d, a, b, k) }; }
        for ((d, a), b) in d.iter_mut().zip(a).zip(b) { *d += (a + b) * k; }
    }
    #[cfg(not(target_arch = "x86_64"))]
    add_both(d, a, b, k)
}
/// Of real numbers: four sigmas far instead of three.
pub fn blur_real(g: &Real, sigma: f64) -> Real {
    let n = (round(sigma * 8. + 1.) | 1) as usize;
    let k: Vec<f32> = bell(n, sigma).into_iter().map(|v| v as f32).collect();
    let (w, h, a) = (g.w, g.h, n / 2);
    let mut t = Real::new(w, h, 1);
    if w == 1 { t.px.copy_from_slice(&g.px); } else { rows(&mut t.px, w, |y, r| {
        let s = g.row(y);
        let p: Vec<f32> = (0..w + 2 * a).map(|i| s[mirror(i as isize - a as isize, w)]).collect();
        // from the left to the right
        for (d, v) in r.iter_mut().zip(&p) { *d = k[0] * v; }
        for (j, k) in k.iter().enumerate().skip(1) { sum_all(r, &p[j..], *k); }
    }); }
    if h == 1 { return t; }
    let mut o = Real::new(w, h, 1);
    rows(&mut o.px, w, |y, r| {
        // from the middle outwards
        for (d, v) in r.iter_mut().zip(t.row(y)) { *d = k[a] * v; }
        for j in 1..=a { sum_both(r, t.row(mirror(y as isize + j as isize, h)), t.row(mirror(y as isize - j as isize, h)), k[a + j]); }
    });
    o
}

/// A little, up and down only: 1 4 6 4 1.
pub fn blur_down(g: &Grey) -> Real { let mut o = Real::new(g.w, g.h, 1); rows(&mut o.px, g.w, |y, r| for (d, k) in [(-2, 1f32), (-1, 4.), (0, 6.), (1, 4.), (2, 1.)] { for (r, v) in r.iter_mut().zip(g.row(mirror(y as isize + d, g.h))) { *r += f32::from(*v) * k / 16.; } }); o }

// ---- size
/// Each new dot the mean of those it covers (INTER_AREA, smaller only).
pub fn shrink(g: &Grey, w: usize, h: usize) -> Grey {
    let (sx, sy, c) = (g.w as f64 / w as f64, g.h as f64 / h as f64, g.c);
    let whole = |s: f64| (s - s.round()).abs() < f64::EPSILON;
    let mut o = Grey::new(w, h, c);
    if whole(sx) && whole(sy) {
        let (kx, ky) = (sx.round() as usize, sy.round() as usize);
        let (two, by) = (kx == 2 && ky == 2, 1. / (kx * ky) as f32);
        rows(&mut o.px, w * c, |y, r| for x in 0..w { for q in 0..c {
            let s: u32 = (0..ky).map(|j| { let l = g.row(y * ky + j); (0..kx).map(|i| u32::from(l[(x * kx + i) * c + q])).sum::<u32>() }).sum();
            r[x * c + q] = if two { ((s + 2) >> 2) as u8 } else { (s as f32 * by).round_ties_even() as u8 };
        } });
        return o;
    }
    let (tx, ty) = (shares(g.w, w, sx), shares(g.h, h, sy));
    rows(&mut o.px, w * c, |y, r| {
        let mut sum = vec![0f32; w * c];
        for (j, b) in &ty[y] {
            let (s, mut l) = (g.row(*j), vec![0f32; w * c]);
            for x in 0..w { for (i, a) in &tx[x] { for q in 0..c { l[x * c + q] += f32::from(s[i * c + q]) * a; } } }
            for (d, v) in sum.iter_mut().zip(&l) { *d += b * v; }
        }
        for (d, v) in r.iter_mut().zip(&sum) { *d = v.round_ties_even().clamp(0., 255.) as u8; }
    });
    o
}
/// Which old dots a new one covers, and how much of each.
fn shares(from: usize, to: usize, s: f64) -> Vec<Vec<(usize, f32)>> {
    (0..to).map(|d| {
        let (a, b) = (d as f64 * s, d as f64 * s + s);
        let cell = s.min(from as f64 - a);
        let (mut i0, mut i1) = (a.ceil() as usize, b.floor() as usize);
        i1 = i1.min(from - 1);
        i0 = i0.min(i1);
        let mut l = vec![];
        if i0 as f64 - a > 1e-3 { l.push((i0 - 1, ((i0 as f64 - a) / cell) as f32)); }
        for i in i0..i1 { l.push((i, (1. / cell) as f32)); }
        if b - i1 as f64 > 1e-3 { l.push((i1, ((b - i1 as f64).min(1.).min(cell) / cell) as f32)); }
        l
    }).collect()
}
/// Between the four nearest (INTER_LINEAR), in 2048ths.
pub fn stretch(g: &Grey, w: usize, h: usize) -> Grey {
    let c = g.c;
    // down the shares are kept at the edge and both rows are the same one: that rounds otherwise than one row with all of it
    let at = |from: usize, to: usize, down: bool| -> Vec<(usize, usize, i32, i32)> {
        let s = 1. / (to as f64 / from as f64);
        (0..to).map(|d| {
            let f = ((d as f64 + 0.5) * s - 0.5) as f32;
            let mut i = f.floor() as i64;
            let mut t = f - i as f32;
            let q = |v: f32| (v * 2048.).round_ties_even() as i32;
            if down { let row = |i: i64| i.clamp(0, from as i64 - 1) as usize; return (row(i), row(i + 1), q(1. - t), q(t)); }
            if i < 0 { (i, t) = (0, 0.); }
            if i >= from as i64 - 1 { (i, t) = (from as i64 - 1, 0.); }
            (i as usize, (i as usize + 1).min(from - 1), q(1. - t), q(t))
        }).collect()
    };
    let (tx, ty) = (at(g.w, w, false), at(g.h, h, true));
    let mut o = Grey::new(w, h, c);
    rows(&mut o.px, w * c, |y, r| {
        let (a, b, ka, kb) = ty[y];
        let (p, q) = (g.row(a), g.row(b));
        for x in 0..w { let (i, j, k0, k1) = tx[x]; for n in 0..c {
            let f = |l: &[u8]| i32::from(l[i * c + n]) * k0 + i32::from(l[j * c + n]) * k1;
            r[x * c + n] = ((((ka * (f(p) >> 4)) >> 16) + ((kb * (f(q) >> 4)) >> 16) + 2) >> 2) as u8;
        } }
    });
    o
}
/// Across, then down; each p + (q - p) t with one rounding, as the part of Intel's that OpenCV calls has it.
#[inline(always)]
fn lerp_all(r: &mut [f32], p: &[f32], q: &[f32], tx: &[(usize, usize, f32)], k: f32) {
    for (d, &(i, j, t)) in r.iter_mut().zip(tx) { let f = |l: &[f32]| (l[j] - l[i]).mul_add(t, l[i]); let (a, b) = (f(p), f(q)); *d = (b - a).mul_add(k, a); }
}
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
fn lerp_fused(r: &mut [f32], p: &[f32], q: &[f32], tx: &[(usize, usize, f32)], k: f32) { lerp_all(r, p, q, tx, k) }
fn lerp(r: &mut [f32], p: &[f32], q: &[f32], tx: &[(usize, usize, f32)], k: f32) {
    #[cfg(target_arch = "x86_64")]
    {
        // SAFETY: the processor has been asked
        if fused::here() { return unsafe { lerp_fused(r, p, q, tx, k) }; }
        for (d, &(i, j, t)) in r.iter_mut().zip(tx) { let f = |l: &[f32]| (l[j] - l[i]) * t + l[i]; let (a, b) = (f(p), f(q)); *d = (b - a) * k + a; }
    }
    #[cfg(not(target_arch = "x86_64"))]
    lerp_all(r, p, q, tx, k)
}
/// The same of real numbers.
pub fn stretch_real(g: &Real, w: usize, h: usize) -> Real {
    let at = |from: usize, to: usize| -> Vec<(usize, usize, f32)> {
        let s = 1. / (to as f64 / from as f64);
        (0..to).map(|d| { let f = (d as f64 + 0.5) * s - 0.5; let i = f.floor(); let t = (f - i) as f32; if i < 0. { (0, 0, 0.) } else if i as usize >= from - 1 { (from - 1, from - 1, 0.) } else { (i as usize, i as usize + 1, t) } }).collect()
    };
    let (tx, ty) = (at(g.w, w), at(g.h, h));
    // one row: OpenCV does that by itself, and rounds each product
    if g.h == 1 && h == 1 { return Real::of(w, 1, 1, tx.iter().map(|&(i, j, t)| g.px[i] * (1. - t) + g.px[j] * t).collect()); }
    let mut o = Real::new(w, h, 1);
    rows(&mut o.px, w, |y, r| {
        let (a, b, k) = ty[y];
        let (p, q) = (g.row(a), g.row(b));
        lerp(r, p, q, &tx, k);
    });
    o
}
/// Larger, each new dot the old one it lies on (INTER_NEAREST).
pub fn near(g: &Grey, w: usize, h: usize) -> Grey {
    let at = |from: usize, to: usize, i: usize| ((i as f64 * (1. / (to as f64 / from as f64))) as usize).min(from - 1);
    let xs: Vec<usize> = (0..w).map(|x| at(g.w, w, x)).collect();
    let mut o = Grey::new(w, h, 1);
    rows(&mut o.px, w, |y, r| { let s = g.row(at(g.h, h, y)); for (d, x) in r.iter_mut().zip(&xs) { *d = s[*x]; } });
    o
}
/// Larger, between 16 dots (INTER_CUBIC), the outermost carried on: down first, each product added with one rounding, then across in two
/// pairs, as the part of Intel's has it that OpenCV calls.
pub fn enlarge(g: &Grey, w: usize, h: usize) -> Grey {
    let c = g.c;
    let at = |from: usize, to: usize| -> Vec<([usize; 4], [f32; 4])> {
        let s = from as f64 / to as f64;
        (0..to).map(|d| {
            let f = (d as f64 + 0.5) * s - 0.5;
            let i = f.floor();
            let (t, a) = ((f - i) as f32, -0.75f32);
            let i = i as i64;
            ([-1, 0, 1, 2].map(|k| (i + k).clamp(0, from as i64 - 1) as usize),
             [((a * t - 2. * a) * t + a) * t, ((a + 2.) * t - (a + 3.)) * t * t + 1., ((-(a + 2.) * t + (2. * a + 3.)) * t - a) * t, (-a * t + a) * t * t])
        }).collect()
    };
    let (tx, ty) = (at(g.w, w), at(g.h, h));
    let mut o = Grey::new(w, h, c);
    rows(&mut o.px, w * c, |y, r| {
        let (i, k) = &ty[y];
        let mut l: Vec<f32> = g.row(i[0]).iter().map(|v| f32::from(*v) * k[0]).collect();
        for n in 1..4 { let s: Vec<f32> = g.row(i[n]).iter().map(|v| f32::from(*v)).collect(); sum_all(&mut l, &s, k[n]); }
        for (d, (i, k)) in r.chunks_mut(c).zip(&tx) { for (q, d) in d.iter_mut().enumerate() { let p = |n: usize| l[i[n] * c + q] * k[n]; *d = ((p(0) + p(1)) + (p(2) + p(3))).round_ties_even().clamp(0., 255.) as u8; } }
    });
    o
}
/// Blue, green, red to grey.
pub fn grey(b: &Grey) -> Grey { let mut o = Grey::new(b.w, b.h, 1); rows(&mut o.px, b.w, |y, r| for (d, q) in r.iter_mut().zip(b.row(y).chunks_exact(3)) { *d = ((u32::from(q[0]) * 3735 + u32::from(q[1]) * 19235 + u32::from(q[2]) * 9798 + 16384) >> 15) as u8; }); o }

// ---- what hangs together
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blob { pub x: usize, pub y: usize, pub w: usize, pub h: usize, pub area: usize, /** its middle, by weight */ pub cx: f64, pub cy: f64 }
/// Pieces of what is not 0, the corners count: the number of each dot's piece (0: none), and the pieces (0: the rest).
pub fn pieces(m: &Grey) -> (Img<u32>, Vec<Blob>) { joined(m, 1) }
/// The same where a corner does not join.
pub fn pieces_4(m: &Grey) -> (Img<u32>, Vec<Blob>) { joined(m, 0) }
fn joined(m: &Grey, corner: usize) -> (Img<u32>, Vec<Blob>) {
    let (w, h) = (m.w, m.h);
    fn top(up: &mut [u32], mut i: u32) -> u32 { while up[i as usize] != i { up[i as usize] = up[up[i as usize] as usize]; i = up[i as usize]; } i }
    // the runs of each row (from, to, number), joined with those above
    let mut up: Vec<u32> = vec![0];
    let mut runs: Vec<(u32, u32, u32)> = vec![];
    let mut first = Vec::with_capacity(h + 1);
    let mut above = 0..0;
    for y in 0..h {
        let start = runs.len();
        first.push(start);
        let r = m.row(y);
        let (mut x, mut k) = (0, above.start);
        while let Some(a) = r[x..].iter().position(|v| *v != 0).map(|n| x + n) {
            x = r[a..].iter().position(|v| *v == 0).map_or(w, |n| a + n);
            let mut l = 0;
            while k < above.end && runs[k].1 as usize + corner <= a { k += 1; }
            let mut i = k;
            while i < above.end && (runs[i].0 as usize) < x + corner {
                let t = top(&mut up, runs[i].2);
                if l == 0 { l = t; } else if t != l { let (lo, hi) = (l.min(t), l.max(t)); up[hi as usize] = lo; l = lo; }
                i += 1;
            }
            if l == 0 { l = up.len() as u32; up.push(l); }
            runs.push((a as u32, x as u32, l));
            if x == w { break; }
        }
        above = start..runs.len();
    }
    first.push(runs.len());
    let mut new = vec![0u32; up.len()];
    let mut n = 1;
    for i in 1..up.len() { let t = top(&mut up, i as u32) as usize; if t == i { new[i] = n; n += 1; } else { new[i] = new[t]; } }
    for r in &mut runs { r.2 = new[r.2 as usize]; }
    let mut lab = Img::<u32>::new(w, h, 1);
    rows(&mut lab.px, w, |y, d| for r in &runs[first[y]..first[y + 1]] { d[r.0 as usize..r.1 as usize].fill(r.2); });
    // left, top, right, bottom, dots, their sums across and down
    let mut b = vec![(usize::MAX, usize::MAX, 0, 0, 0, 0u64, 0u64); n as usize];
    let mut add = |l: u32, y: usize, a: usize, z: usize| { if a < z { let q = &mut b[l as usize]; let k = z - a; *q = (q.0.min(a), q.1.min(y), q.2.max(z), q.3.max(y + 1), q.4 + k, q.5 + ((a + z - 1) * k / 2) as u64, q.6 + (y * k) as u64); } };
    for y in 0..h {
        let mut x = 0;
        for r in &runs[first[y]..first[y + 1]] { add(0, y, x, r.0 as usize); add(r.2, y, r.0 as usize, r.1 as usize); x = r.1 as usize; }
        add(0, y, x, w);
    }
    (lab, b.into_iter().map(|q| if q.4 == 0 { Blob { x: 0, y: 0, w: 0, h: 0, area: 0, cx: 0., cy: 0. } } else { Blob { x: q.0, y: q.1, w: q.2 - q.0, h: q.3 - q.1, area: q.4, cx: q.5 as f64 / q.4 as f64, cy: q.6 as f64 / q.4 as f64 } }).collect())
}
/// The pieces that are wanted, as 1 (the rest 0).
pub fn sift(m: &Grey, want: impl Fn(&Blob) -> bool) -> Grey { let (lab, b) = pieces(m); let ok: Vec<u8> = b.iter().enumerate().map(|(i, b)| u8::from(i > 0 && want(b))).collect(); lab.map(|l| ok[l as usize]) }

// ---- turned
/// Two rows of three: where a dot goes.
pub type Affine = [[f64; 3]; 2];
/// By so many degrees about a place, against the clock.
pub fn turn(cx: f64, cy: f64, degrees: f64) -> Affine { let a = degrees * std::f64::consts::PI / 180.; let (c, s) = (a.cos(), a.sin()); [[c, s, (1. - c) * cx - s * cy], [-s, c, s * cx + (1. - c) * cy]] }
pub fn back(m: &Affine) -> Affine {
    let d = 1. / (m[0][0] * m[1][1] - m[0][1] * m[1][0]);
    let (a, b, c, e) = (m[1][1] * d, -m[0][1] * d, -m[1][0] * d, m[0][0] * d);
    [[a, b, -a * m[0][2] - b * m[1][2]], [c, e, -c * m[0][2] - e * m[1][2]]]
}
/// For each new dot the place it comes from, in 1024ths; more: added before it is cut.
struct Way { dx: Vec<i32>, dy: Vec<i32>, m: Affine, more: i32 }
impl Way {
    fn new(m: &Affine, w: usize, more: i32) -> Way { let m = back(m); let f = |k: f64| (0..w).map(|x| round(k * x as f64 * 1024.) as i32).collect(); Way { dx: f(m[0][0]), dy: f(m[1][0]), m, more } }
    fn row(&self, y: usize) -> (i32, i32) { let f = |r: &[f64; 3]| round((r[1] * y as f64 + r[2]) * 1024.) as i32 + self.more; (f(&self.m[0]), f(&self.m[1])) }
}
/// The nearest dot; 0 outside. Summed along each row at once: how much of it is on.
pub fn warp_near_rows(g: &Grey, m: &Affine) -> Vec<u32> {
    let way = Way::new(m, g.w, 512);
    (0..g.h).map(|y| { let (x0, y0) = way.row(y); way.dx.iter().zip(&way.dy).map(|(dx, dy)| { let (x, y) = ((x0 + dx) >> 10, (y0 + dy) >> 10); if x >= 0 && y >= 0 && (x as usize) < g.w && (y as usize) < g.h { u32::from(g.px[y as usize * g.w + x as usize]) } else { 0 } }).sum() }).collect()
}
/// Between 16 dots (INTER_CUBIC): the shares in 32768ths, for each 32nd of a dot down and across.
fn shares_16() -> &'static [[i32; 16]] {
    static T: std::sync::OnceLock<Vec<[i32; 16]>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        const A: f32 = -0.75;
        let one = |i: usize| -> [f32; 4] {
            let x = i as f32 / 32.;
            let a = ((A * (x + 1.) - 5. * A) * (x + 1.) + 8. * A) * (x + 1.) - 4. * A;
            let b = ((A + 2.) * x - (A + 3.)) * x * x + 1.;
            let c = ((A + 2.) * (1. - x) - (A + 3.)) * (1. - x) * (1. - x) + 1.;
            [a, b, c, 1. - a - b - c]
        };
        (0..1024).map(|k| {
            let (v, h) = (one(k / 32), one(k % 32));
            let mut t = [0i32; 16];
            for i in 0..4 { for j in 0..4 { t[i * 4 + j] = (v[i] * h[j] * 32768.).round_ties_even().clamp(-32768., 32767.) as i32; } }
            // they make 1 together: what is missing goes to the largest of the four in the middle, what is too much to the smallest
            let more = t.iter().sum::<i32>() - 32768;
            if more != 0 {
                let (mut lo, mut hi) = (10, 10);
                for i in 2..4 { for j in 2..4 { let q = i * 4 + j; if t[q] < t[lo] { lo = q; } else if t[q] > t[hi] { hi = q; } } }
                t[if more < 0 { hi } else { lo }] -= more;
            }
            t
        }).collect()
    })
}
/// The value at a place given in 32nds of a dot; `out` outside.
#[inline]
fn between_16(g: &Grey, table: &[[i32; 16]], fx: i32, fy: i32, out: u8, d: &mut [u8]) {
    let (w, h, c, edge) = (g.w as i32, g.h as i32, g.c, i32::from(out));
    let (sx, sy, t) = ((fx >> 5) - 1, (fy >> 5) - 1, &table[((fy & 31) * 32 + (fx & 31)) as usize]);
    if sx >= w || sx + 4 <= 0 || sy >= h || sy + 4 <= 0 { d.fill(out); return; }
    for (q, d) in d.iter_mut().enumerate() {
        let mut sum = 1 << 14;
        if sx >= 0 && sy >= 0 && sx + 4 <= w && sy + 4 <= h {
            for i in 0..4 { let l = &g.px[((sy as usize + i) * g.w + sx as usize) * c + q..]; for j in 0..4 { sum += i32::from(l[j * c]) * t[i * 4 + j]; } }
        } else {
            sum += edge * 32768;
            for i in 0..4 { for j in 0..4 { let (a, b) = (sx + j, sy + i); if a >= 0 && b >= 0 && a < w && b < h { sum += (i32::from(g.px[(b as usize * g.w + a as usize) * c + q]) - edge) * t[(i * 4 + j) as usize]; } } }
        }
        *d = (sum >> 15).clamp(0, 255) as u8;
    }
}
/// Moved as `m` says.
pub fn warp(g: &Grey, m: &Affine, out: u8) -> Grey {
    let (way, table) = (Way::new(m, g.w, 16), shares_16());
    let mut o = Grey::new(g.w, g.h, g.c);
    rows(&mut o.px, g.w * g.c, |y, r| { let (x0, y0) = way.row(y); for (x, d) in r.chunks_mut(g.c).enumerate() { between_16(g, table, (x0 + way.dx[x]) >> 5, (y0 + way.dy[x]) >> 5, out, d); } });
    o
}
/// Each new dot from the place that the two pictures give.
pub fn remap(g: &Grey, x: &Real, y: &Real, w: usize, h: usize, out: u8) -> Grey {
    let table = shares_16();
    let mut o = Grey::new(w, h, g.c);
    let f = |v: f32| (v * 32.).round_ties_even() as i32;
    rows(&mut o.px, w * g.c, |j, r| { let (x, y) = (x.row(j), y.row(j)); for (i, d) in r.chunks_mut(g.c).enumerate() { between_16(g, table, f(x[i]), f(y[i]), out, d); } });
    o
}
/// The mean of a square about each place.
pub fn mean(m: &Grey, k: usize) -> Real { mean_of(m, k, k) }
pub fn mean_of(m: &Grey, k: usize, kh: usize) -> Real {
    let (w, h, a, ah) = (m.w, m.h, k / 2, kh / 2);
    let mut t = Img::<u32>::new(w, h, 1);
    rows(&mut t.px, w, |y, r| { let s = m.row(y); let at = |i: isize| u32::from(s[mirror(i, w)]); let mut sum: u32 = (0..k).map(|i| at(i as isize - a as isize)).sum(); for (x, d) in r.iter_mut().enumerate() { *d = sum; sum = sum + at((x + k - a) as isize) - at(x as isize - a as isize); } });
    let mut o = Real::new(w, h, 1);
    let by = 1. / (k * kh) as f64;
    rows(&mut o.px, w, |y, r| { let mut sum = vec![0u32; w]; for j in 0..kh { for (s, v) in sum.iter_mut().zip(t.row(mirror(y as isize + j as isize - ah as isize, h))) { *s += v; } } for (d, s) in r.iter_mut().zip(sum) { *d = (f64::from(s) * by) as f32; } });
    o
}

// ---- measures
fn between(a: f64, b: f64, t: f64) -> f64 { if t >= 0.5 { b - (b - a) * (1. - t) } else { a + (b - a) * t } }
/// As numpy's: between the two nearest.
pub fn percentile(mut v: Vec<f64>, p: f64) -> f64 { if v.is_empty() { return f64::NAN; } let at = p / 100. * (v.len() - 1) as f64; let i = at.floor() as usize; let (_, a, rest) = v.select_nth_unstable_by(i, f64::total_cmp); let a = *a; if at == i as f64 { return a; } between(a, rest.iter().copied().fold(f64::MAX, f64::min), at - i as f64) }
pub fn median(mut v: Vec<f64>) -> f64 { if v.is_empty() { return f64::NAN; } let n = v.len(); let (l, m, _) = v.select_nth_unstable_by(n / 2, f64::total_cmp); if n % 2 == 1 { *m } else { (*m + l.iter().copied().fold(f64::MIN, f64::max)) / 2. } }
/// The same of bytes, by counting.
pub fn percentile_u8(count: &[u64; 256], p: f64) -> f64 { let n: u64 = count.iter().sum(); let at = p / 100. * (n - 1) as f64; let nth = |k: u64| { let mut s = 0; (0..256).find(|&i| { s += count[i]; s > k }).unwrap_or(255) as f64 }; let i = at.floor(); if at == i { nth(i as u64) } else { between(nth(i as u64), nth(i as u64 + 1), at - i) } }
/// Numbers of single precision summed as numpy does it, in halves: the last digit decides between two angles that are as good.
pub fn sum_real(v: &[f32]) -> f32 {
    let n = v.len();
    if n < 8 { return v.iter().sum(); }
    if n > 128 { let k = n / 2 - n / 2 % 8; return sum_real(&v[..k]) + sum_real(&v[k..]); }
    let mut r: [f32; 8] = v[..8].try_into().unwrap();
    let mut c = v[8..].chunks_exact(8);
    for q in &mut c { for (r, q) in r.iter_mut().zip(q) { *r += q; } }
    ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7])) + c.remainder().iter().sum::<f32>()
}
/// The parabola (a x² + b x + c) nearest to the points; two: a straight line (a = 0).
pub fn fit(x: &[f64], y: &[f64], two: bool) -> [f64; 3] {
    // about their middle and in their own measure: the numbers stay small
    let n = x.len() as f64;
    let m = x.iter().sum::<f64>() / n;
    let s = x.iter().map(|x| (x - m).abs()).fold(0., f64::max).max(1e-12);
    let k = if two { 2 } else { 3 };
    let mut a = [[0f64; 4]; 3];
    for (x, y) in x.iter().zip(y) { let u = (x - m) / s; let p = [1., u, u * u]; for i in 0..k { for j in 0..k { a[i][j] += p[i] * p[j]; } a[i][3] += p[i] * y; } }
    for i in 0..k {
        let q = (i..k).max_by(|&p, &q| a[p][i].abs().total_cmp(&a[q][i].abs())).unwrap();
        a.swap(i, q);
        for j in 0..k { if j != i && a[i][i] != 0. { let f = a[j][i] / a[i][i]; for l in i..4 { a[j][l] -= f * a[i][l]; } } }
    }
    let c: Vec<f64> = (0..3).map(|i| if i < k && a[i][i] != 0. { a[i][3] / a[i][i] } else { 0. }).collect();
    let (q, l) = (c[2] / (s * s), c[1] / s);
    [q, l - 2. * q * m, c[0] - l * m + q * m * m]
}
/// A curve of the fourth degree, about its middle and in its own measure.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Curve { pub mid: f64, pub unit: f64, pub c: [f64; 5] }
impl Curve { pub fn at(&self, x: f64) -> f64 { let u = (x - self.mid) / self.unit; self.c.iter().rev().fold(0., |a, c| a * u + c) } }
pub fn fit_4(l: &[(f64, f64)]) -> Curve {
    let (lo, hi) = l.iter().fold((f64::MAX, f64::MIN), |a, l| (a.0.min(l.0), a.1.max(l.0)));
    let (mid, unit) = ((lo + hi) / 2., ((hi - lo) / 2.).max(1e-9));
    let mut a = [[0f64; 6]; 5];
    for (x, y) in l { let u = (x - mid) / unit; let mut p = [1f64; 5]; for i in 1..5 { p[i] = p[i - 1] * u; } for i in 0..5 { for j in 0..5 { a[i][j] += p[i] * p[j]; } a[i][5] += p[i] * y; } }
    for i in 0..5 {
        let q = (i..5).max_by(|&p, &q| a[p][i].abs().total_cmp(&a[q][i].abs())).unwrap();
        a.swap(i, q);
        for j in 0..5 { if j != i && a[i][i] != 0. { let f = a[j][i] / a[i][i]; for k in i..6 { a[j][k] -= f * a[i][k]; } } }
    }
    Curve { mid, unit, c: std::array::from_fn(|i| if a[i][i] != 0. { a[i][5] / a[i][i] } else { 0. }) }
}
/// The value at x of a line through points that go to the right; beyond them the first or the last.
pub fn along(x: f64, xs: &[f64], ys: &[f64]) -> f64 {
    let n = xs.len();
    if x < xs[0] { return ys[0]; }
    if x >= xs[n - 1] { return ys[n - 1]; }
    let j = xs.partition_point(|v| *v <= x) - 1;
    if xs[j] == x { ys[j] } else { (ys[j + 1] - ys[j]) / (xs[j + 1] - xs[j]) * (x - xs[j]) + ys[j] }
}
