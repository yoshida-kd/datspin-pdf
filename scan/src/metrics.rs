//! Measures of what goes wrong in scans, and the lines of print. (Refolio's metrics.py.)
use crate::illum::{ink, part, shadow_profile, Spine};
use crate::img::{close, dilate, fit, median, open, percentile, pieces, Blob, Grey, Img};

/// The pieces of a mask of ink, without the rest.
pub fn blobs(m: &Grey) -> Vec<Blob> { let mut b = pieces(m).1; b.remove(0); b }
/// How high a glyph is; 0: there are none. A kanji is several pieces: they are joined first.
pub fn char_height(m: &Grey, known: Option<&[Blob]>) -> f64 {
    let own;
    let b = match known { Some(b) => b, None => { own = blobs(m); &own } };
    let hs: Vec<f64> = b.iter().filter(|b| b.area >= 6 && b.h >= 4).map(|b| b.h as f64).collect();
    if hs.is_empty() { return 0.; }
    let h0 = median(hs);
    let k = ((h0 * 0.5) as usize).max(3);
    let hs: Vec<f64> = blobs(&close(m, k, k)).iter().filter(|b| b.h as f64 >= h0 && b.w <= 4 * b.h).map(|b| b.h as f64).collect();
    if hs.is_empty() { h0 } else { median(hs) }
}
pub(crate) fn some(v: f64) -> f64 { if v == 0. { 8. } else { v } }
/// The share of the rows of print whose ink touches the page's edge at the spine: glyphs that a wrong split has cut.
pub fn edge_cut(g: &Grey, spine: Spine) -> f64 {
    let m = ink(&part(g, 4));
    let (w, h) = (m.w, m.h);
    let ch = some(char_height(&m, None));
    let d = ((ch * 0.15) as usize).max(2);
    let (lab, b) = pieces(&m);
    let ok: Vec<bool> = b.iter().enumerate().map(|(i, b)| i > 0 && b.h as f64 >= 0.3 * ch && b.h as f64 <= 2.5 * ch && b.w as f64 <= 3. * ch && b.area >= 4).collect();
    let (a, e) = ((0.05 * h as f64) as usize, (0.95 * h as f64) as usize);
    let strip = if spine == Spine::Left { 0..d } else { w - d..w };
    let cut = (a..e).filter(|y| lab.row(*y)[strip.clone()].iter().any(|l| ok[*l as usize])).count();
    let all = (a..e).filter(|y| m.row(*y).iter().any(|v| *v > 0)).count();
    cut as f64 / all.max(1) as f64
}
/// How dark the shadow of the binding is, and the share of the width it takes from the spine.
pub fn shadow(g: &Grey, spine: Spine) -> (f64, f64) {
    let p = shadow_profile(&part(g, 4));
    let paper = percentile(p.clone(), 90.);
    let dark = |v: &&f64| **v < 0.85 * paper;
    let k = if spine == Spine::Right { p.iter().rev().take_while(dark).count() } else { p.iter().take_while(dark).count() };
    (1. - p.iter().copied().fold(f64::MAX, f64::min) / paper, k as f64 / p.len() as f64)
}
/// Which column each x is in: printed rules part a page, and no line of print goes across one.
pub fn column_index(m: &Grey, ch: f64) -> Vec<i32> {
    let r = open(&dilate(m, 5, 1), 1, ((8. * ch) as usize).max(3));
    let mut on = vec![0i32; m.w];
    for y in 0..m.h { for (o, v) in on.iter_mut().zip(r.row(y)) { *o |= i32::from(*v); } }
    let (mut n, mut last) = (0, 0);
    on.into_iter().map(|o| { if o == 1 && last == 0 { n += 1; } last = o; n * 2 - o }).collect()
}
/// A glyph of a line: the middle across, its foot, width, height; ruby: joined to what is written small under it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph { pub x: f64, pub y: f64, pub w: f64, pub h: f64, pub ruby: bool }
fn glyph(b: &Blob) -> Glyph { Glyph { x: b.cx, y: (b.y + b.h) as f64, w: b.w as f64, h: b.h as f64, ruby: false } }
/// How lines are looked for. near: so far from the spine a glyph joined to its ruby is taken, too.
pub struct Look<'a> { pub spine: Spine, pub near: f64, pub gap: f64, pub columns: Option<&'a [i32]> }
impl Default for Look<'_> { fn default() -> Self { Look { spine: Spine::None, near: 0., gap: 2.5, columns: None } } }
/// The lines of print, of four glyphs at the least.
pub fn text_lines(b: &[Blob], width: usize, ch: f64, look: &Look) -> Vec<Vec<Glyph>> {
    let mut c: Vec<Glyph> = b.iter().filter(|b| { let (w, h) = (b.w as f64, b.h as f64); 0.5 * ch <= h && h <= 1.6 * ch && w <= 2. * ch }).map(glyph).collect();
    c.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)).then(a.w.total_cmp(&b.w)).then(a.h.total_cmp(&b.h)));
    let mut lines: Vec<Vec<Glyph>> = vec![];
    // lines whose end is too far to the left never grow again
    let mut live: Vec<usize> = vec![];
    for c in c {
        live.retain(|&i| c.x - lines[i].last().unwrap().x <= look.gap * ch);
        let mut best: Option<(usize, f64)> = None;
        for &i in &live {
            let e = lines[i].last().unwrap();
            let off = (c.y - e.y).abs();
            if !(c.x - e.x > 0. && off <= 0.35 * ch) || look.columns.is_some_and(|q| q[e.x as usize].div_euclid(2) != q[c.x as usize].div_euclid(2)) { continue; }
            if best.is_none_or(|b| off < b.1) { best = Some((i, off)); }
        }
        match best { Some((i, _)) => lines[i].push(c), None => { live.push(lines.len()); lines.push(vec![c]); } }
    }
    if look.spine != Spine::None {
        let (long, short): (Vec<_>, Vec<_>) = lines.into_iter().partition(|l| l.len() >= 3);
        lines = spine_ruby(long, short.into_iter().flatten().collect(), b, width, ch, look);
    }
    lines.retain(|l| l.len() >= 4);
    lines
}
/// The glyph nearest to the spine, joined to its ruby, fits no line by its foot: by its head it does.
fn spine_ruby(lines: Vec<Vec<Glyph>>, loose: Vec<Glyph>, b: &[Blob], width: usize, ch: f64, look: &Look) -> Vec<Vec<Glyph>> {
    let key = |g: &Glyph| ((g.x * 10.).round_ties_even() as i64, (g.y * 10.).round_ties_even() as i64);
    let had: std::collections::HashSet<(i64, i64)> = lines.iter().flatten().map(key).collect();
    let tall: Vec<Glyph> = b.iter().filter(|b| { let (w, h) = (b.w as f64, b.h as f64); 1.2 * ch < h && h <= 2. * ch && w <= 2. * ch }).map(glyph).chain(loose.into_iter().filter(|c| c.h > 1.2 * ch))
        .filter(|c| !had.contains(&key(c)) && c.w >= 0.6 * ch).collect();
    let right = look.spine == Spine::Right;
    lines.into_iter().map(|mut l| {
        let t: Vec<f64> = l.iter().filter(|g| g.h >= 0.8 * ch).map(|g| g.x).collect();
        let span = |v: &[f64]| v.iter().copied().fold(f64::MIN, f64::max) - v.iter().copied().fold(f64::MAX, f64::min);
        if t.len() < 3 || span(&t) < 4. * ch { return l; }
        let end = l.iter().copied().reduce(|a, b| if right && b.x > a.x || !right && b.x < a.x { b } else { a }).unwrap();
        let top = end.y - end.h;
        let hs: Vec<f64> = l.iter().filter(|g| g.h >= 0.8 * ch && g.h <= 1.2 * ch).map(|g| g.h).collect();
        let h = if hs.is_empty() { ch } else { median(hs) };
        let mut best: Option<(f64, Glyph)> = None;
        for c in &tall {
            let (gap, zone) = if right { (c.x - end.x, width as f64 - c.x) } else { (end.x - c.x, c.x) };
            if 0.5 * ch < gap && gap <= 2.5 * ch && zone <= look.near && (c.y - c.h - top).abs() <= 0.35 * ch && best.is_none_or(|b| gap < b.0) { best = Some((gap, *c)); }
        }
        if let Some((_, c)) = best { l.push(Glyph { y: c.y - c.h + h, h, ruby: true, ..c }); }
        l
    }).collect()
}
/// How far the lines of print bend, in heights of a glyph: 0 for a flat page.
pub fn curvature(g: &Grey) -> f64 {
    let m = ink(&part(g, 2));
    let b = blobs(&m);
    let ch = char_height(&m, Some(&b));
    if ch == 0. { return 0.; }
    let bends: Vec<f64> = text_lines(&b, m.w, ch, &Look::default()).iter().filter_map(|l| {
        let (x, y): (Vec<f64>, Vec<f64>) = l.iter().map(|g| (g.x, g.y)).unzip();
        let (a, e) = (x.iter().copied().fold(f64::MAX, f64::min), x.iter().copied().fold(f64::MIN, f64::max));
        if e - a < 6. * ch { return None; }
        let p = fit(&x, &y, false);
        let at = |x: f64| (p[0] * x + p[1]) * x + p[2];
        let (f, t) = (at(a), at(e));
        Some((0..20).map(|i| { let x = a + (e - a) * f64::from(i) / 19.; (at(x) - (f + (t - f) * (x - a) / (e - a))).abs() }).fold(0., f64::max) / ch)
    }).collect();
    if bends.is_empty() { 0. } else { median(bends) }
}
/// For those who need the numbers of the pieces, too.
pub fn labels(m: &Grey) -> (Img<u32>, Vec<Blob>) { pieces(m) }
