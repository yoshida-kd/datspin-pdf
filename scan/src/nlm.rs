//! Grain smoothed by the mean of places that look alike (non-local means), in the whole numbers of OpenCV's fastNlMeansDenoising.
use crate::img::{mirror, Grey};
use std::thread;

/// h: how strong; template and search: the sizes of the piece that is compared and of the place it is looked for in, both odd.
pub fn smooth(g: &Grey, h: f64, template: usize, search: usize) -> Grey {
    if let Some(o) = crate::gpu::smooth(g, h, template, search) { return o; }
    // c values of a dot belong together: they are compared as one
    let (w, hh, th, sh, c) = (g.w, g.h, template / 2, search / 2, g.c);
    let edge = th + sh;
    // with its border
    let (ew, eh) = (w + 2 * edge, hh + 2 * edge);
    let mut e = vec![0u8; c * ew * eh];
    for y in 0..eh { let s = g.row(mirror(y as isize - edge as isize, hh)); for x in 0..ew { let m = mirror(x as isize - edge as isize, w); for q in 0..c { e[(q * eh + y) * ew + x] = s[m * c + q]; } } }
    let mult = f64::from(i32::MAX / (search * search * 255) as i32);
    let sq = template * template;
    let shift = usize::BITS - (sq - 1).leading_zeros();
    let real = f64::from(1u32 << shift) / sq as f64;
    let weight: Vec<i32> = (0..((65025 * c) as f64 / real + 1.) as usize).map(|d| { let v = (mult * (-(d as f64 * real) / (h * h * c as f64)).exp()).round_ties_even(); if v < 0.001 * mult { 0 } else { v as i32 } }).collect();
    // in small squares, so that all that is needed for one stays near the processor
    const SQUARE: (usize, usize) = (384, 48);
    let mut out = Grey::new(w, hh, c);
    let next = std::sync::Mutex::new(out.px.chunks_mut(SQUARE.1 * w * c).enumerate());
    let cores = thread::available_parallelism().map_or(1, |c| c.get()).min(hh.div_ceil(SQUARE.1)).max(1);
    thread::scope(|s| for _ in 0..cores { s.spawn(|| {
        let (dw, dh) = (SQUARE.0 + 2 * th, SQUARE.1 + 2 * th);
        let (mut cols, mut diff) = (vec![0i32; dw], vec![0i32; dw * dh]);
        let (mut est, mut all) = (vec![0u32; c * SQUARE.0 * SQUARE.1], vec![0u32; SQUARE.0 * SQUARE.1]);
        let mut sums = vec![0i32; SQUARE.0];
        loop {
            let Some((k, part)) = next.lock().unwrap().next() else { return };
            let (y0, n) = (k * SQUARE.1, part.len() / (w * c));
            for x0 in (0..w).step_by(SQUARE.0) {
                let m = SQUARE.0.min(w - x0);
                let dw = m + 2 * th;
                est.fill(0);
                all.fill(0);
                // one shift of the picture against itself at a time: the sums over the piece slide along
                for dy in 0..search { for dx in 0..search {
                    for y in 0..n + 2 * th {
                        let a = &e[(y0 + y + sh) * ew + x0 + sh..][..dw];
                        let b = &e[(y0 + y + dy) * ew + x0 + dx..][..dw];
                        for ((d, p), q) in diff[y * dw..][..dw].iter_mut().zip(a).zip(b) { let v = i32::from(*p) - i32::from(*q); *d = v * v; }
                        for q in 1..c {
                            let (a, b) = (&e[(q * eh + y0 + y + sh) * ew + x0 + sh..][..dw], &e[(q * eh + y0 + y + dy) * ew + x0 + dx..][..dw]);
                            for ((d, p), q) in diff[y * dw..][..dw].iter_mut().zip(a).zip(b) { let v = i32::from(*p) - i32::from(*q); *d += v * v; }
                        }
                    }
                    let cols = &mut cols[..dw];
                    cols.fill(0);
                    for y in 0..template - 1 { for (o, d) in cols.iter_mut().zip(&diff[y * dw..]) { *o += d; } }
                    for y in 0..n {
                        for (o, d) in cols.iter_mut().zip(&diff[(y + template - 1) * dw..]) { *o += d; }
                        let sums = &mut sums[..m];
                        sums.fill(0);
                        for j in 0..template { for (s, c) in sums.iter_mut().zip(&cols[j..]) { *s += c; } }
                        let b = &e[(y0 + y + th + dy) * ew + x0 + th + dx..][..m];
                        let (er, ar) = (&mut est[y * m..][..m], &mut all[y * m..][..m]);
                        for (((s, b), er), ar) in sums.iter().zip(b).zip(er).zip(ar) { let v = weight[(*s >> shift) as usize] as u32; *er += v * u32::from(*b); *ar += v; }
                        for q in 1..c {
                            let b = &e[(q * eh + y0 + y + th + dy) * ew + x0 + th + dx..][..m];
                            for ((s, b), er) in sums.iter().zip(b).zip(&mut est[(q * n + y) * m..][..m]) { *er += weight[(*s >> shift) as usize] as u32 * u32::from(*b); }
                        }
                        for (o, d) in cols.iter_mut().zip(&diff[y * dw..]) { *o -= d; }
                    }
                } }
                for q in 0..c { for y in 0..n { for ((o, e), a) in part[(y * w + x0) * c + q..].iter_mut().step_by(c).zip(&est[(q * n + y) * m..][..m]).zip(&all[y * m..]) { *o = ((e + a / 2) / a) as u8; } } }
            }
        }
    }); });
    out
}
/// A coloured page: how bright it is and what colour, each by itself.
pub fn smooth_colour(b: &Grey, h: f64, template: usize, search: usize) -> Grey {
    let n = b.w * b.h;
    let (mut light, mut hue) = (Grey::new(b.w, b.h, 1), Grey::new(b.w, b.h, 2));
    let tab = roots();
    for ((q, l), c) in b.px.chunks_exact(3).zip(&mut light.px).zip(hue.px.chunks_exact_mut(2)) { let v = to_lab(&tab, [q[0], q[1], q[2]]); *l = v[0]; c.copy_from_slice(&v[1..]); }
    let (light, hue) = (smooth(&light, h, template, search), smooth(&hue, h, template, search));
    let back = Back::new();
    let mut o = Grey::new(b.w, b.h, 3);
    for i in 0..n { o.px[i * 3..i * 3 + 3].copy_from_slice(&back.bgr([light.px[i], hue.px[2 * i], hue.px[2 * i + 1]])); }
    o
}
/// v / 2^n, to the nearest.
fn part(v: i64, n: u32) -> i64 { (v + (1 << (n - 1))) >> n }
/// The third root that Lab is made of, in 32768ths, for each 2040th.
fn roots() -> Vec<i64> {
    let mut t: Vec<i64> = (0..3072).map(|i| {
        let x = i as f32 * (1f32 / 2040.);
        let y = if x < 216f32 / 24389. { (f64::from(x) * f64::from(841f32 / 108.) + f64::from(16f32 / 116.)) as f32 } else { f64::from(x).cbrt() as f32 };
        (y * 32768.).round_ties_even() as i64
    }).collect();
    // half way between two: OpenCV's own root falls on the other side
    t[324] = 17745;
    t
}
/// Blue, green, red (as light, without a gamma) to Lab in bytes, in OpenCV's whole numbers.
fn to_lab(tab: &[i64], q: [u8; 3]) -> [u8; 3] { lab_of(tab, q.map(|v| i64::from(v) * 8)) }
/// The light of blue, green, red in 2040ths.
fn lab_of(tab: &[i64], [b, g, r]: [i64; 3]) -> [u8; 3] {
    let f = |k: [i64; 3]| tab[part(r * k[0] + g * k[1] + b * k[2], 12) as usize];
    let (x, y, z) = (f([1777, 1541, 778]), f([871, 2929, 296]), f([73, 448, 3575]));
    [296 * y - 1_336_935, 500 * (x - y) + (128 << 15), 200 * (y - z) + (128 << 15)].map(|v| part(v, 15).clamp(0, 255) as u8)
}
struct Back { y: Vec<(i64, i64)>, xz: Vec<i64> }
impl Back {
    const ONE: i64 = 1 << 14;
    const LEAST: i64 = -8145;
    fn new() -> Back {
        let one = Self::ONE;
        let y = (0..256).map(|i| {
            let l = f64::from(i) * 100. / 255.;
            let (y, f) = if i <= 20 { (l * 27. / 24389., l * (27. / 24389.) * (841. / 108.) + 16. / 116.) } else { let f = (l + 16.) / 116.; (f * f * f, f) };
            ((y * one as f64).round_ties_even() as i64, (f * one as f64).round_ties_even() as i64)
        }).collect();
        let xz = (0..one * 9 / 4).map(|i| { let i = i + Self::LEAST; if i <= 3390 { i * 108 / 841 - one * 16 / 116 * 108 / 841 } else { i * i / one * i / one } }).collect();
        Back { y, xz }
    }
    fn bgr(&self, q: [u8; 3]) -> [u8; 3] {
        let [l, a, b] = q.map(i64::from);
        let (y, f) = self.y[l as usize];
        let (da, db) = (((5 * a * 53687 + 128) >> 13) - 128 * Self::ONE / 500, ((b * 41943 + 16) >> 9) - 128 * Self::ONE / 200 + 1);
        let (x, z) = (self.xz[(f + da - Self::LEAST) as usize], self.xz[(f - db - Self::LEAST) as usize]);
        [[217, -836, 4715], [-3773, 7684, 185], [12615, -6296, -2223]].map(|k: [i64; 3]| (part(k[0] * x + k[1] * y + k[2] * z, 14).clamp(0, 4095) * 255 / 4096) as u8)
    }
}
/// How yellow (more) or blue (less) each dot is: Lab's b of a picture as screens show it.
pub fn yellow(b: &Grey) -> Grey {
    let tab = roots();
    let light: Vec<i64> = (0..256).map(|v| { let v = f64::from(v) / 255.; (2040. * if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }).round_ties_even() as i64 }).collect();
    Grey::of(b.w, b.h, 1, b.px.chunks_exact(3).map(|q| lab_of(&tab, [light[usize::from(q[0])], light[usize::from(q[1])], light[usize::from(q[2])]])[2]).collect())
}
