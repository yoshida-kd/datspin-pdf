//! The rows of print of a page, each with its glyphs, found from the glyphs themselves: a page that still bends, a name set wide or
//! print sunk in the shadow neither parts a row nor joins two. (The first half of Refolio's rows.py, which tells of each rule.)
use crate::illum::ink;
use crate::img::{fit, median, pieces, Grey};
use crate::metrics::{char_height, column_index};

const GAP: f64 = 2.5;
const JOIN_DY: f64 = 0.3;
const JOIN_GAP: f64 = 6.;
/// Left, top, right, bottom.
type Box4 = [f64; 4];
/// column: 0, 1, ... between printed rules; base: its line is y = a x² + b x + c.
#[derive(Clone, Debug, PartialEq)]
pub struct Row { pub column: i32, pub at: Box4, pub base: [f64; 3], pub glyphs: Vec<Box4> }

fn wide(a: &Box4, b: &Box4) -> Box4 { [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])] }
fn order(a: &Box4, b: &Box4) -> std::cmp::Ordering { a.iter().zip(b).map(|(a, b)| a.total_cmp(b)).find(|o| o.is_ne()).unwrap_or(std::cmp::Ordering::Equal) }
fn foot(l: &[Box4], ch: f64) -> f64 { let t: Vec<f64> = l.iter().filter(|g| g[3] - g[1] >= 0.8 * ch).map(|g| g[3]).collect(); median(if t.is_empty() { l.iter().map(|g| g[3]).collect() } else { t }) }
fn on(p: &[f64; 3], g: &Box4) -> f64 { let x = (g[0] + g[2]) / 2.; (p[0] * x + p[1]) * x + p[2] }
/// A parabola through the feet, a line through two, a level one through one.
fn line(t: &[Box4]) -> [f64; 3] {
    let (x, y): (Vec<f64>, Vec<f64>) = t.iter().map(|g| ((g[0] + g[2]) / 2., g[3])).unzip();
    let mut n: Vec<i64> = x.iter().map(|x| x.round_ties_even() as i64).collect();
    n.sort_unstable();
    n.dedup();
    match n.len() { 1 => [0., 0., median(y)], n => fit(&x, &y, n == 2) }
}
struct Found { glyphs: Vec<Box4>, at: Box4 }

/// How high a glyph is (0: there are none), and the rows from the top down.
pub fn page_rows(g: &Grey) -> (f64, Vec<Row>) {
    let m = ink(g);
    let (lab, b) = pieces(&m);
    let ch = char_height(&m, Some(&b[1..]));
    if ch == 0. { return (0., vec![]); }
    let (mut comps, mut parts): (Vec<Box4>, Vec<Box4>) = (vec![], vec![]);
    for (i, b) in b.iter().enumerate().skip(1) {
        let mut h = b.h;
        if b.w as f64 > 2. * ch { continue; }
        if h as f64 > 1.6 * ch && h as f64 <= 2.4 * ch {
            // joined to the small print under it: parted where it is thinnest
            let (lo, hi) = ((0.8 * ch) as usize, (h - 1).min((1.4 * ch) as usize));
            if hi <= lo { continue; }
            let dots = |y: usize| lab.row(b.y + y)[b.x..b.x + b.w].iter().filter(|l| **l as usize == i).count();
            h = (lo..hi).min_by_key(|y| dots(*y)).unwrap();
        }
        let q = [b.x as f64, b.y as f64, (b.x + b.w) as f64, (b.y + h) as f64];
        let h = h as f64;
        if h < ch && b.w as f64 >= 0.5 * ch { parts.push(q); } else if 0.5 * ch <= h && h <= 1.6 * ch { comps.push(q); }
    }
    // parts one above another make one glyph
    parts.sort_by(|a, b| a[1].total_cmp(&b[1]));
    let mut stacks: Vec<Box4> = vec![];
    for p in parts {
        match stacks.iter_mut().find(|q| p[2].min(q[2]) - p[0].max(q[0]) >= 0.5 * (p[2] - p[0]).min(q[2] - q[0]) && p[1] >= q[3] && p[1] - q[3] <= 0.3 * ch && p[3] - q[1] <= 1.2 * ch) {
            Some(q) => *q = [p[0].min(q[0]), q[1], p[2].max(q[2]), p[3]],
            None => stacks.push(p),
        }
    }
    comps.extend(stacks.iter().filter(|q| 0.5 * ch <= q[3] - q[1] && q[3] - q[1] <= 1.6 * ch));
    comps.sort_by(order);
    let col = column_index(&m, ch);
    let at = |x: f64| col[(x as i64).clamp(0, col.len() as i64 - 1) as usize].div_euclid(2);
    // chains from the left to the right
    let mut chains: Vec<Vec<Box4>> = vec![];
    for c in comps {
        let mut best: Option<(usize, f64)> = None;
        for (i, p) in chains.iter().enumerate() {
            let l = p.last().unwrap();
            let off = (c[3] - l[3]).abs();
            if l[2] <= c[0] && c[0] - l[2] <= GAP * ch && off <= 0.35 * ch && at(l[2]) == at(c[0]) && best.is_none_or(|b| off < b.1) { best = Some((i, off)); }
        }
        match best { Some((i, _)) => chains[i].push(c), None => chains.push(vec![c]) }
    }
    chains.sort_by(|a, b| a[0][0].total_cmp(&b[0][0]));
    let mut rows: Vec<(f64, Vec<Box4>)> = vec![];
    for p in chains {
        let (y, a) = (foot(&p, ch), p[0][0]);
        let mut best: Option<(usize, f64)> = None;
        for (i, r) in rows.iter().enumerate() {
            let z = r.1.last().unwrap()[2];
            let off = (r.0 - y).abs();
            if z <= a && a <= z + JOIN_GAP * ch && off <= JOIN_DY * ch && at(z) == at(a) && best.is_none_or(|b| off < b.1) { best = Some((i, off)); }
        }
        match best { Some((i, _)) => { rows[i].1.extend(p); rows[i].0 = foot(&rows[i].1, ch); } None => rows.push((y, p)) }
    }
    // rows that lie beside each other are one, the best pair first
    let mut kept: Vec<Found> = rows.into_iter().map(|(_, glyphs)| Found { at: glyphs.iter().copied().reduce(|a, b| wide(&a, &b)).unwrap(), glyphs }).collect();
    let score = |p: &Found, q: &Found| -> Option<f64> {
        let (a, b) = (&p.at, &q.at);
        let lap = (a[3].min(b[3]) - a[1].max(b[1])) / (a[3] - a[1]).min(b[3] - b[1]).max(1.);
        let gap = a[0].max(b[0]) - a[2].min(b[2]);
        let tall = a[3].max(b[3]) - a[1].min(b[1]);
        let one = if q.glyphs.len() < p.glyphs.len() { q } else { p };
        let w = one.at[2] - one.at[0];
        let piece = one.glyphs.len() == 1 && (-gap >= 0.5 * w || w < 0.5 * ch && gap <= 0.25 * ch);
        if lap < 0.5 || tall > 1.3 * ch && !piece || gap > JOIN_GAP * ch || at(a[2].min(b[2])) != at(a[0].max(b[0])) || at(a[0]) != at(b[0]) { return None; }
        Some(lap - ((a[1] + a[3]) - (b[1] + b[3])).abs() / (2. * ch))
    };
    loop {
        let mut best: Option<(f64, usize, usize)> = None;
        for i in 0..kept.len() { for j in i + 1..kept.len() { if let Some(v) = score(&kept[i], &kept[j]) { if best.is_none_or(|b| v > b.0) { best = Some((v, i, j)); } } } }
        let Some((_, i, j)) = best else { break };
        let q = kept.remove(j);
        kept[i].at = wide(&kept[i].at, &q.at);
        kept[i].glyphs.extend(q.glyphs);
    }
    // a flat stroke in the height of a row
    for q in stacks.iter().filter(|q| q[3] - q[1] < 0.5 * ch) {
        let cy = (q[1] + q[3]) / 2.;
        if let Some(k) = kept.iter_mut().find(|k| { let b = &k.at; b[1] <= cy && cy <= b[3] && q[0].max(b[0]) - q[2].min(b[2]) <= GAP * ch && at(q[0]) == at(b[0]) }) { k.glyphs.push(*q); k.at = wide(&k.at, q); }
    }
    let mut out: Vec<Row> = kept.into_iter().filter_map(|k| {
        let mut g = k.glyphs;
        g.sort_by(order);
        let full: Vec<Box4> = g.iter().filter(|g| { let h = g[3] - g[1]; h >= 0.8 * ch && h <= 1.25 * ch }).copied().collect();
        let t = if full.is_empty() { g.clone() } else { full };
        let mut p = line(&t);
        if t.len() >= 3 {
            let near: Vec<Box4> = t.iter().filter(|g| (on(&p, g) - g[3]).abs() <= 0.15 * ch).copied().collect();
            if near.len() >= 2 { p = line(&near); }
        }
        // small print under the line
        g.retain(|g| g[1] <= on(&p, g) + 0.1 * ch);
        for g in &mut g { g[3] = g[3].min(on(&p, g) + 0.25 * ch); }
        let all = g.iter().copied().reduce(|a, b| wide(&a, &b))?;
        Some(Row { column: at(g[0][0]), at: all, base: p, glyphs: g })
    }).collect();
    out.sort_by(|a, b| (a.at[1] + a.at[3]).total_cmp(&(b.at[1] + b.at[3])).then(a.at[0].total_cmp(&b.at[0])));
    (ch, out)
}
