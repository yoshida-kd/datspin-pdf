//! Where a spread is parted: in the middle of the strip without print that is nearest to the fold, not at the darkest column, which
//! may lie on the first glyphs of a page. (Refolio's gutter.py.)
use crate::illum::{ink, part, shadow_profile};
use crate::img::{median, open, percentile, Grey};
use crate::metrics::{blobs, char_height, some};

const SCALE: usize = 4;
/// All in dots of the whole spread. fold: the darkest column; band: the strip it was taken from; shadow: how wide the dark is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Split { pub x: usize, pub fold: usize, pub band: Option<(usize, usize)>, pub shadow: usize }

pub fn find_split(g: &Grey) -> Split {
    let (tol, wide, least) = (0.004, 0.04, 6);
    let s = part(g, SCALE);
    let (w, h) = (s.w, s.h);
    let (lo, hi) = ((0.4 * w as f64) as usize, (0.6 * w as f64) as usize);
    let p = shadow_profile(&s);
    let prof: Vec<f64> = (0..w).map(|x| (x.saturating_sub(2)..(x + 3).min(w)).map(|i| p[i] * 0.2).sum()).collect();
    let fold = (lo..hi).fold(lo, |a, x| if prof[x] < prof[a] { x } else { a });
    let paper = percentile(prof.clone(), 90.);
    let dark = |x: usize| prof[x] < 0.85 * paper;
    let shadow = if dark(fold) { ((0..=fold).rev().take_while(|x| dark(*x)).count() + (fold + 1..w).take_while(|x| dark(*x)).count()) * SCALE } else { 0 };
    // print in each column, long upright lines left out
    let m = ink(&s);
    let tall = open(&m, 1, (h / 8).max(15));
    let (a, b) = ((0.1 * h as f64) as usize, (0.9 * h as f64) as usize);
    let mut cols = vec![0usize; w];
    for y in a..b { for ((c, m), t) in cols.iter_mut().zip(m.row(y)).zip(tall.row(y)) { *c += usize::from(*m & (1 - *t)); } }
    let most = (tol * (b - a) as f64).max(1.);
    let blank = |x: usize| cols[x] as f64 <= most;
    let (mut bands, mut x) = (vec![], lo);
    while x < hi {
        if !blank(x) { x += 1; continue; }
        let mut e = x;
        while e + 1 < w && blank(e + 1) { e += 1; }
        let mut s = x;
        while s > 0 && blank(s - 1) { s -= 1; }
        if e - s + 1 >= least { bands.push((s, e)); }
        x = e + 1;
    }
    // the one with the fold in it, else the nearest: a wide one counts as nearer
    let cost = |&(s, e): &(usize, usize)| (if s <= fold && fold <= e { 0. } else { fold.abs_diff(s).min(fold.abs_diff(e)) as f64 }) - 0.25 * (e - s) as f64;
    let Some((s, e)) = bands.into_iter().reduce(|a, b| if cost(&b) < cost(&a) { b } else { a }) else { return Split { x: fold * SCALE, fold: fold * SCALE, band: None, shadow } };
    // a very wide one is mostly the blank part of a page: the fold itself
    let x = if (e - s) as f64 > wide * w as f64 { fold.max(s + least / 2).min(e - least / 2) } else { (s + e) / 2 };
    Split { x: x * SCALE, fold: fold * SCALE, band: Some((s * SCALE, e * SCALE)), shadow }
}
/// The scans of a book whose split jumps away from those about them: to be looked at.
pub fn consistent(splits: &[f64], widths: &[f64]) -> Vec<usize> {
    let r: Vec<f64> = splits.iter().zip(widths).map(|(s, w)| s / w).collect();
    (0..r.len()).filter(|&i| { let near: Vec<f64> = r[i.saturating_sub(5)..i].iter().chain(&r[i + 1..(i + 6).min(r.len())]).copied().collect(); near.len() >= 3 && (r[i] - median(near)).abs() > 0.012 }).collect()
}
/// How many glyphs a split at x would cut, for each row of print near it.
pub fn crossing(g: &Grey, x: f64) -> f64 {
    let m = ink(&part(g, SCALE));
    let b = blobs(&m);
    let ch = some(char_height(&m, Some(&b)));
    let xs = x / SCALE as f64;
    let cut = b.iter().filter(|b| {
        let (w, h) = (b.w as f64, b.h as f64);
        let (l, r) = (xs - b.x as f64, (b.x + b.w) as f64 - xs);
        0.5 * ch <= h && h <= 2. * ch && 0.4 * ch <= w && w <= 3. * ch && b.area as f64 >= 0.1 * w * h && l >= 0.25 * w && r >= 0.25 * w
    }).count();
    let (a, e) = (((xs - 3. * ch) as i64).max(0) as usize, ((xs + 3. * ch) as usize).min(m.w));
    let on = (0..m.h).filter(|y| a < e && m.row(*y)[a..e].iter().any(|v| *v > 0)).count();
    cut as f64 / ((on as f64 / ch) as usize).max(1) as f64
}
