//! Where the print is on a page, and one frame for all pages of a side: margins are settled once for a book. (Refolio's margins.py.)
use crate::illum::{flatten, part, Spine};
use crate::img::{mean, median, percentile, Blob, Grey};
use crate::metrics::{blobs, char_height, some};

const SCALE: usize = 4;
/// A broken line and no glyphs: narrow pieces, two or more of them higher than a glyph (at the paper's edge narrow ones are enough).
fn thin(l: &[Blob], ch: f64, at_edge: bool) -> bool { l.iter().filter(|b| b.w as f64 <= 0.8 * ch).count() as f64 / l.len() as f64 >= 0.7 && (at_edge || l.iter().filter(|b| b.h as f64 > 1.2 * ch).count() >= 2) }
/// The edges of the book's other pages beside this one, broken into pieces as high as glyphs: which of the pieces they are.
fn edge_strips(l: &[Blob], ch: f64, left: bool, width: usize) -> Vec<bool> {
    let mut out = vec![false; l.len()];
    if l.len() < 2 { return out; }
    for _ in 0..4 {
        // from the edge inwards
        let near = |b: &Blob| if left { b.x as i64 } else { -((b.x + b.w) as i64) };
        let far = |b: &Blob| if left { (b.x + b.w) as i64 } else { -(b.x as i64) };
        let mut live: Vec<usize> = (0..l.len()).filter(|i| !out[*i]).collect();
        live.sort_by_key(|i| near(&l[*i]));
        let mut reach = i64::MIN;
        let Some(k) = (0..live.len().saturating_sub(1)).find(|&i| { reach = reach.max(far(&l[live[i]])); (near(&l[live[i + 1]]) - reach) as f64 >= 2. * ch }).map(|i| i + 1) else { break };
        let first = near(&l[live[0]]);
        let at_edge = (if left { first } else { width as i64 + first }) as f64 <= 0.03 * width as f64;
        let strip: Vec<Blob> = live[..k].iter().map(|i| l[*i]).collect();
        let hair = strip.iter().filter(|b| b.w as f64 <= 0.3 * ch).count() as f64 / k as f64 >= 0.9;
        let most = if at_edge { 8. } else if hair { 6. } else { 2.5 };
        if (reach - first) as f64 > most * ch || k as f64 >= 0.2 * l.len() as f64 || !thin(&strip, ch, at_edge) { break; }
        for i in &live[..k] { out[*i] = true; }
    }
    out
}
/// The block of print (left, top, right, bottom), and how many pieces it rests on. outer: the page's outer side, where the edges
/// of other pages are left out.
pub fn text_box(g: &Grey, outer: Spine) -> (Option<[i64; 4]>, usize) {
    let flat = flatten(&part(g, SCALE), None, false);
    let (w, h) = (flat.w, flat.h);
    let m = flat.map(|v| u8::from(v < 150));
    let b = blobs(&m);
    let ch = some(char_height(&m, Some(&b)));
    let mut ok: Vec<Blob> = b.into_iter().filter(|b| b.h as f64 >= 0.3 * ch && b.h as f64 <= 3. * ch && b.w as f64 <= 4. * ch).collect();
    if outer != Spine::None {
        let left = outer == Spine::Left;
        let strip = edge_strips(&ok, ch, left, w);
        let mut i = 0;
        ok.retain(|_| { i += 1; !strip[i - 1] });
        // nor the grain of a shadow: specks in a light grey field
        let field = mean(&flat.map(|v| u8::from((150..230).contains(&v))), (2. * ch) as usize | 1);
        ok.retain(|b| {
            let (x, e) = (b.x as f64, (b.x + b.w) as f64);
            let near = if left { e <= 0.1 * w as f64 } else { x >= 0.9 * w as f64 };
            let sliver = (if left { w as f64 - e } else { x }) <= 0.3 * ch && b.w as f64 <= 0.4 * ch;
            !((near || sliver) && field.px[(b.y + b.h / 2).min(h - 1) * w + (b.x + b.w / 2).min(w - 1)] > 0.55)
        });
    }
    let n = ok.len();
    if n < 10 { return (None, n); }
    let p = |f: &dyn Fn(&Blob) -> usize, q: f64| (percentile(ok.iter().map(|b| f(b) as f64).collect(), q) * SCALE as f64) as i64;
    (Some([p(&|b| b.x, 1.), p(&|b| b.y, 1.), p(&|b| b.x + b.w, 99.), p(&|b| b.y + b.h, 99.)]), n)
}
/// The middle of the printed page number at the foot.
pub fn page_number(g: &Grey) -> Option<(f64, f64)> {
    let m = crate::illum::ink(&part(g, SCALE));
    let (w, h) = (m.w, m.h);
    let ch = some(char_height(&m, None));
    let y0 = ((1. - 0.08) * h as f64) as usize;
    let c: Vec<(f64, f64)> = blobs(&m.cut(0, y0, w, h)).iter().filter(|b| 0.3 * ch <= b.h as f64 && b.h as f64 <= 1.5 * ch && b.area >= 4 && 0.25 * w as f64 <= b.cx && b.cx <= 0.75 * w as f64).map(|b| (b.cx, b.cy + y0 as f64)).collect();
    if c.is_empty() { return None; }
    let mid = median(c.iter().map(|c| c.0).collect());
    let keep: Vec<&(f64, f64)> = c.iter().filter(|c| (c.0 - mid).abs() <= 4. * ch).collect();
    if keep.is_empty() { return Some((f64::NAN, f64::NAN)); }
    Some((keep.iter().map(|c| c.0).sum::<f64>() / keep.len() as f64 * SCALE as f64, median(keep.iter().map(|c| c.1).collect()) * SCALE as f64))
}
/// How far each page of a side is moved so that all page numbers stand at the same place.
pub fn book_offsets(n: &[Option<(f64, f64)>]) -> Vec<(f64, f64)> {
    let has: Vec<(f64, f64)> = n.iter().flatten().copied().collect();
    if has.is_empty() { return vec![(0., 0.); n.len()]; }
    let mid = (median(has.iter().map(|p| p.0).collect()), median(has.iter().map(|p| p.1).collect()));
    n.iter().map(|p| p.map_or((0., 0.), |p| (mid.0 - p.0, mid.1 - p.1))).collect()
}
/// One frame for all pages of a side: nearly all blocks of print are in it, with a little room.
pub fn book_box(l: &[[i64; 4]]) -> [i64; 4] {
    let p = |i: usize, q: f64| percentile(l.iter().map(|b| b[i] as f64).collect(), q);
    let (x0, y0, x1, y1) = (p(0, 10.), p(1, 10.), p(2, 90.), p(3, 90.));
    let (px, py) = (0.02 * (x1 - x0), 0.02 * (y1 - y0));
    [(x0 - px) as i64, (y0 - py) as i64, (x1 + px) as i64, (y1 + py) as i64]
}
