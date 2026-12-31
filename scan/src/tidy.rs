//! What is left on a cleaned page that is neither paper nor print, made white: the scanner's ground, the edges of the book's other
//! pages, the page's own edge, the wedge at the spine. A dot of a glyph is never changed. (The second half of Refolio's layout.py,
//! which names the page each number comes from.)
use crate::img::{dilate, grey, mean, near, open, pieces, pieces_4, round, rows, shrink, Blob, Grey, Img};
use crate::layout::Side;
use crate::metrics::char_height;
use std::borrow::Cow;

/// Below this is a tab's ground; its glyphs are white.
const TAB_GREY: u8 = 230;
type Box4 = [i64; 4];
/// Left, top, width, height, dots.
type Mark = [i64; 5];

fn one(v: &Grey) -> Cow<'_, Grey> { if v.c == 1 { Cow::Borrowed(v) } else { Cow::Owned(grey(v)) } }
/// White where the mask is on; None: nothing was.
fn white(v: &Grey, m: &Grey) -> Option<Grey> {
    if m.px.iter().all(|m| *m == 0) { return None; }
    let mut o = v.clone();
    rows(&mut o.px, v.w * v.c, |y, r| for (d, m) in r.chunks_mut(v.c).zip(m.row(y)) { if *m > 0 { d.fill(255); } });
    Some(o)
}
fn on(m: &mut Grey, f: impl Fn(usize) -> bool + Sync) { let w = m.w; rows(&mut m.px, w, |y, r| for (x, d) in r.iter_mut().enumerate() { if f(y * w + x) { *d = 1; } }); }
/// Which pieces have a dot in the mask.
fn met(lab: &Img<u32>, n: usize, f: impl Fn(usize) -> bool) -> Vec<bool> { let mut o = vec![false; n]; for (i, l) in lab.px.iter().enumerate() { if f(i) { o[*l as usize] = true; } } o }
fn marks(b: &[Blob]) -> Vec<Mark> { b.iter().map(|b| [b.x as i64, b.y as i64, b.w as i64, b.h as i64, b.area as i64]).collect() }
fn below(g: &Grey, v: u8) -> Grey { g.map(|p| u8::from(p < v)) }
fn between(g: &Grey, a: u8, b: u8) -> Grey { g.map(|p| u8::from(p >= a && p < b)) }
fn or(v: f64, other: usize) -> f64 { if v == 0. { other as f64 } else { v } }
fn held(v: i64, n: usize) -> usize { v.clamp(0, n as i64 - 1) as usize }

/// Blocks with white glyphs in them: thumb tabs. mask: what is not white. rows: from where to where the print goes; a tab stands
/// beside it.
pub fn tabs(mask: &Grey, ch: f64, rows: Option<(f64, f64)>) -> Vec<Box4> {
    let k = round(ch / 4.).max(1) as usize | 1;
    pieces(&dilate(mask, k, k)).1.iter().skip(1).filter(|b| {
        let (w, h) = (b.w as f64, b.h as f64);
        if w < 1.5 * ch || h < 2. * ch || h > 12. * ch || rows.is_some_and(|r| { let m = b.y as f64 + h / 2.; !(r.0 <= m && m <= r.1) }) { return false; }
        let mut s = mask.cut(b.x, b.y, b.x + b.w, b.y + b.h);
        if (s.px.iter().filter(|v| **v > 0).count() as f64 / (w * h)) < 0.4 { return false; }
        // its edge is broken by the grain: closed over two dots
        for y in 0..b.h { for x in 0..b.w { let q = &mut s.px[y * b.w + x]; *q = u8::from(*q == 0 && x >= 2 && y >= 2 && x + 2 < b.w && y + 2 < b.h); } }
        pieces_4(&s).1.iter().skip(1).filter(|h| { let m = h.w.max(h.h) as f64; h.x > 0 && h.y > 0 && h.x + h.w < b.w && h.y + h.h < b.h && 0.6 * ch <= m && m <= 3. * ch }).count() >= 2
    }).map(|b| [b.x as i64, b.y as i64, (b.x + b.w) as i64, (b.y + b.h) as i64]).collect()
}

/// The scanner's ground inside the page: the wedge where the page curls, bars along the edges.
pub fn clear_ground(v: &Grey) -> Option<Grey> {
    let (dark, share) = (110, 0.002);
    let g = one(v);
    let (w, h) = (g.w, g.h);
    let (fw, fh) = (w as f64, h as f64);
    let k = round(w.min(h) as f64 / 70.).max(9) as usize | 1;
    let d = below(&g, dark);
    // wider than any stroke, at the edge, and large
    let (lab, b) = pieces(&open(&d, k, k));
    let ends = |b: &Blob| b.y as f64 <= 0.03 * fh || (b.y + b.h) as f64 >= 0.97 * fh;
    let ok: Vec<bool> = b.iter().enumerate().map(|(i, b)| i > 0 && (b.x == 0 || b.x + b.w >= w || ends(b)) && b.area as f64 >= share * fh * fw).collect();
    let mut m = lab.map(|l| u8::from(ok[l as usize]));
    // all of the wedge: it runs out along the edge, thinner than that
    let e = (0.15 * fh) as usize;
    let mut band = d.clone();
    band.px[e * w..(h - e) * w].fill(0);
    let (lab, b) = pieces(&band);
    let seed = met(&lab, b.len(), |i| m.px[i] > 0);
    let ok: Vec<bool> = b.iter().enumerate().map(|(i, b)| i > 0 && (seed[i] || ends(b) && b.w as f64 >= fw / 10. && b.area as f64 / b.w as f64 <= 2. * k as f64)).collect();
    on(&mut m, |i| ok[lab.px[i] as usize]);
    if m.px.iter().any(|v| *v > 0) {
        // and its grey fringe
        let mut o = dilate(&m, 7, 7);
        for (a, z) in [(0, e), (h - e, h)] {
            let cut = |g: &Grey| g.cut(0, a, w, z);
            let (light, mut ring) = (between(&cut(&g), dark, 250), cut(&m));
            let dark = cut(&band);
            on_and(&mut ring, &dark);
            for _ in 0..8 { let more = dilate(&ring, k, k); on(&mut ring, |i| more.px[i] > 0 && light.px[i] > 0); }
            for (o, r) in o.px[a * w..z * w].iter_mut().zip(&ring.px) { *o |= *r; }
        }
        m = o;
    }
    // bars longer than a third of the side, at the edge
    for level in [false, true] {
        let line = if level { open(&d, w / 3, 1) } else { open(&d, 1, h / 3) };
        if line.px.iter().all(|v| *v == 0) { continue; }
        let (lab, b) = pieces(&line);
        let side = if level { h } else { w };
        let near = round(0.015 * side as f64) as usize;
        let ok: Vec<bool> = b.iter().enumerate().map(|(i, b)| { let (a, z) = if level { (b.y, b.y + b.h) } else { (b.x, b.x + b.w) }; i > 0 && (a <= near || z >= side - near) }).collect();
        on(&mut m, |i| ok[lab.px[i] as usize]);
    }
    white(v, &m)
}
fn on_and(m: &mut Grey, o: &Grey) { for (m, o) in m.px.iter_mut().zip(&o.px) { *m &= *o; } }

/// The outer margin of a page of a spread, up to the print: the edges of the other pages show there as stripes. text: the block of
/// print, in dots of v.
pub fn clear_outer(v: &Grey, side: Side, text: Option<Box4>) -> Option<Grey> {
    let (dark, pad) = (160, 0.02);
    let t = text.filter(|_| side != Side::S)?;
    let g = one(v);
    let (w, h) = (g.w as i64, g.h as i64);
    let p = round(pad * w as f64);
    let left = side == Side::L;
    let mut limit = if left { t[0] - p } else { w - (t[2] + p) };
    let q = if w > 2000 { 4 } else { 1 };
    if limit < 2 * q { return None; }
    let small = shrink(&g, (w / q) as usize, (h / q) as usize);
    let (sw, sh, fq) = (small.w as i64, small.h as i64, q as f64);
    let m = below(&small, dark);
    let ch = or(char_height(&m, None), (h / q / 60).max(8) as usize);
    let x0 = if left { 0 } else { (w - limit) / q };
    let cut = |m: &Grey, a: i64, z: i64| m.cut(a.max(0) as usize, 0, z.min(sw) as usize, m.h);
    let band = if left { cut(&m, 0, limit / q) } else { cut(&m, x0, sw) };
    let (bw, bh) = (band.w as i64, band.h as i64);
    let tab: Vec<Mark> = tabs(&cut(&below(&small, TAB_GREY), x0, x0 + bw), ch, Some((t[1] as f64 / fq, t[3] as f64 / fq))).iter().map(|b| [b[0], b[1], b[2] - b[0], b[3] - b[1], 0]).collect();
    // specks and long lines are never glyphs
    let st: Vec<Mark> = marks(&pieces(&band).1[1..]).into_iter().filter(|s| s[3] as f64 >= 0.3 * ch && s[3] as f64 <= 3. * ch).collect();
    // grain: a mark in a light grey field
    let field = mean(&between(&small, dark, TAB_GREY), (2. * ch) as usize | 1);
    // x in the band
    let grey_at = |x: i64, y: i64| field.px[held(y, small.h) * small.w + x as usize] > 0.1;
    let by_text = |s: &Mark| if left { ((s[0] + s[2]) * q) as f64 >= t[0] as f64 - ch * fq } else { ((s[0] + x0) * q) as f64 <= t[2] as f64 + ch * fq };
    let grain: Vec<bool> = st.iter().map(|s| grey_at((s[0] + s[2] / 2).clamp(0, bw - 1) + x0, s[1] + s[3] / 2) && !by_text(s)).collect();
    let cy: Vec<f64> = st.iter().map(|s| s[1] as f64 + s[3] as f64 / 2.).collect();
    let partner: Vec<usize> = (0..st.len()).filter(|i| st[*i][2] as f64 >= 0.3 * ch && !grain[*i]).collect();
    let glyph = (0..st.len()).filter(|&i| {
        let s = &st[i];
        let edge = s[1] <= 1 || s[1] + s[3] >= bh - 1 || if left { s[0] <= 1 } else { s[0] + s[2] >= bw - 1 };
        if edge || grain[i] { return false; }
        // wide enough, beside the print; or in a row with another
        let beside = cy[i] * fq >= t[1] as f64 - ch * fq && cy[i] * fq <= t[3] as f64 + ch * fq;
        s[2] as f64 >= 0.6 * ch && beside || partner.iter().any(|&j| { let d = (st[j][0] - s[0]).abs() as f64; (cy[j] - cy[i]).abs() < 0.5 * ch && d > 0.2 * ch && d < 2. * ch })
    }).map(|i| st[i]).chain(tab.iter().copied());
    let reach = |s: &Mark, width: i64| if left { s[0] } else { width - (s[0] + s[2]) };
    if let Some(r) = glyph.map(|s| reach(&s, bw)).min() { limit = limit.min(r * q - p); }
    // nor past a printed frame that runs into the print
    let frame = marks(&pieces(&m).1[1..]).into_iter().filter(|f| {
        let (a, z) = (f[0] as f64, (f[0] + f[2]) as f64);
        let into = if left { z >= t[0] as f64 / fq + 2. * ch } else { a <= t[2] as f64 / fq - 2. * ch };
        let out = if left { a < limit as f64 / fq } else { z > sw as f64 - limit as f64 / fq };
        into && out && f[1] > 1 && f[1] + f[3] < sh - 1 && f[3] as f64 >= 3. * ch
    }).map(|f| reach(&f, sw)).min();
    if let Some(r) = frame { limit = limit.min(r * q - p); }
    // and no mark is cut in two
    let kj = ((ch / 3.) as usize).max(3) | 1;
    let more = (2. * ch) as i64;
    let from = if left { 0 } else { (x0 - more).max(0) };
    let wide = if left { cut(&m, 0, x0 + bw + more) } else { cut(&m, from, sw) };
    let js: Vec<Mark> = marks(&pieces(&dilate(&wide, kj, kj)).1[1..]).into_iter().map(|mut j| { if !left { j[0] -= x0 - from; } j })
        .filter(|j| j[3] as f64 <= 4. * ch && j[1] > 1 && j[1] + j[3] < bh - 1 && (!grey_at((j[0] + j[2] / 2 + x0).clamp(0, sw - 1), j[1] + j[3] / 2) || by_text(j))).collect();
    for _ in 0..20 {
        if limit <= 0 { break; }
        let at = if left { limit as f64 / fq } else { (w - limit) as f64 / fq - x0 as f64 };
        let Some(r) = js.iter().filter(|j| (j[0] as f64) < at && (j[0] + j[2]) as f64 > at).map(|j| reach(j, bw)).min() else { break };
        limit = (limit - 1).min(r * q - p);
    }
    if limit <= 0 { return None; }
    let mut o = v.clone();
    let c = v.c;
    let (a, z) = if left { (0, limit.min(w)) } else { ((w - limit).max(0), w) };
    for r in o.px.chunks_mut(v.w * c) { r[a as usize * c..z as usize * c].fill(255); }
    // a tab in it stays
    for s in &tab {
        let (a, z) = (((x0 + s[0]) * q).min(w) as usize * c, ((x0 + s[0] + s[2]) * q).min(w) as usize * c);
        for y in s[1] * q..((s[1] + s[3]) * q).min(h) { let n = y as usize * v.w * c; o.px[n + a..n + z].copy_from_slice(&v.px[n + a..n + z]); }
    }
    Some(o)
}

/// The page's own edge as thin lines near the border: which dots they are.
pub fn edge_lines(v: &Grey, side: Side, text: Option<Box4>) -> Option<Grey> {
    let (dark, pad, edge) = (235, 0.012, 0.015);
    let t = text?;
    let g = one(v);
    let (w, h) = (g.w as i64, g.h as i64);
    let ch = or(char_height(&below(&g, 160), None), (g.h / 60).max(8));
    let (py, px) = (round(pad * h as f64), round(pad * w as f64));
    let mut m = below(&g, dark);
    let (a, z) = ((t[0] - px).clamp(0, w) as usize, (t[2] + px).clamp(0, w) as usize);
    for y in (t[1] - py).max(0)..(t[3] + py).min(h) { if a < z { m.px[y as usize * g.w + a..y as usize * g.w + z].fill(0); } }
    let (lab, b) = pieces(&m);
    let st = marks(&b);
    let thin = 0.15 * ch;
    let e = edge * w.min(h) as f64;
    let mut take = vec![false; st.len()];
    let mut bits = vec![];
    for (i, s) in st.iter().enumerate().skip(1) {
        let [x, y, bw, bh, area] = *s;
        // never at the spine
        let mut near = y.min(h - (y + bh));
        if side != Side::R { near = near.min(x); }
        if side != Side::L { near = near.min(w - (x + bw)); }
        if near as f64 > e { continue; }
        let least = bw.min(bh) as f64;
        // an L: both arms
        let long = if least > 2. * thin { bw + bh } else { bw.max(bh) };
        if area as f64 / long.max(1) as f64 > thin { continue; }
        if long as f64 >= 1.5 * ch { take[i] = true; } else if least <= 2. * thin { bits.push(i); }
    }
    // a broken line
    for level in [true, false] {
        let l: Vec<usize> = bits.iter().copied().filter(|i| (st[*i][2] >= st[*i][3]) == level).collect();
        let (along, across) = if level { (0, 1) } else { (1, 0) };
        let key = |i: usize| st[i][across] as f64 + st[i][across + 2] as f64 / 2.;
        for &i in &l {
            let same: Vec<usize> = l.iter().copied().filter(|j| (key(*j) - key(i)).abs() <= thin * 2.).collect();
            let (lo, hi) = (same.iter().map(|j| st[*j][along]).min().unwrap(), same.iter().map(|j| st[*j][along] + st[*j][along + 2]).max().unwrap());
            if same.len() >= 3 && (hi - lo) as f64 >= 3. * ch { take[i] = true; }
        }
    }
    Some(lab.map(|l| u8::from(take[l as usize])))
}
pub fn clear_edges(v: &Grey, side: Side, text: Option<Box4>) -> Option<Grey> { white(v, &edge_lines(v, side, text)?) }

/// All that is done to a page of a book after its light.
pub fn tidy(v: Grey, side: Side, text: Option<Box4>) -> Grey {
    let v = clear_ground(&v).unwrap_or(v);
    let v = clear_outer(&v, side, text).unwrap_or(v);
    clear_edges(&v, side, text).unwrap_or(v)
}

/// Where the print of a cleaned page is: its block, each glyph with another beside it, tabs. What was left of other pages is not
/// counted.
pub fn ink_box(v: &Grey, side: Side, text: Option<Box4>) -> Option<Box4> {
    let q = 4usize;
    let g = one(v);
    let (w, h) = (g.w, g.h);
    let small = shrink(&g.map(|v| if v < 128 { 255 } else { 0 }), (w / q).max(1), (h / q).max(1)).map(|v| u8::from(v > 0));
    let (sw, sh) = (small.w as i64, small.h as i64);
    let b = pieces(&small).1;
    let ch = or(char_height(&small, Some(&b[1..])), (h / q / 60).max(4));
    let t = text.map(|t| t.map(|v| v as f64 / q as f64));
    let light = below(&shrink(&g, small.w, small.h), TAB_GREY);
    let cand: Vec<Mark> = marks(&b[1..]).into_iter().filter(|s| {
        let [x, y, bw, bh, _] = *s;
        if y == 0 || y + bh >= sh { return false; }
        let mut outer = side == Side::L && x == 0 || side == Side::R && x + bw >= sw;
        if let (Some(t), false, false) = (t, side == Side::S, outer) {
            let beyond = if side == Side::L { ((x + bw) as f64) < t[0] - 2. * ch } else { x as f64 > t[2] + 2. * ch };
            outer = beyond && (((y + bh) as f64) < t[1] || y as f64 > t[3]);
        }
        bw.max(bh) as f64 >= 0.5 * ch && bw.min(bh) as f64 >= 0.35 * ch && bh as f64 <= 3. * ch && bw as f64 <= 8. * ch && !outer
    }).collect();
    let mid = |s: &Mark| s[1] as f64 + s[3] as f64 / 2.;
    let row = cand.iter().filter(|s| cand.iter().any(|c| { let gap = (c[0] - (s[0] + s[2])).max(s[0] - (c[0] + c[2])); (mid(c) - mid(s)).abs() < 0.5 * ch && gap > 0 && (gap as f64) < 2.5 * ch })).map(|s| [s[0], s[1], s[0] + s[2], s[1] + s[3]]);
    let all = tabs(&light, ch, None).into_iter().chain(row).map(|b| b.map(|v| v * q as i64)).chain(text);
    all.reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]).map(|b| [b[0], b[1], b[2].min(w as i64), b[3].min(h as i64)])
}

/// The margin at the spine of a page that was cut out of a spread before: the grain and the wedge that the shadow left, from beyond
/// the last print of each row.
pub fn clear_spine(v: &Grey, side: Side, text: Option<Box4>) -> Option<Grey> {
    let (dark, pad, lean) = (160, 0.7, 0.1f32);
    let t = text.filter(|_| side != Side::S)?;
    let g = one(v);
    let q = if g.w > 2000 { 2usize } else { 1 };
    // with the spine on the right
    let flip = side == Side::R;
    let mut small = shrink(&g, g.w / q, g.h / q);
    if flip { small = flipped(&small); }
    let (sw, sh, iq) = (small.w as i64, small.h as i64, q as i64);
    let end = (if flip { g.w as i64 - t[0] } else { t[2] }).div_euclid(iq);
    let m = below(&small, dark);
    let (lab, b) = pieces(&m);
    let n = b.len();
    let ch = or(char_height(&m, Some(&b[1..])), (small.h / 60).max(8));
    let st = marks(&b);
    let f = |v: i64| v as f64;
    let e = round(0.2 * ch).max(2);
    let (w_, h_) = (sw, sh);
    let at_edge = |s: &[i64]| s[0] <= e || s[1] <= e || s[0] + s[2] >= w_ - e || s[1] + s[3] >= h_ - e;
    // a piece of the streak along the spine
    let streak = |s: &[i64]| f(s[2]) <= 0.4 * ch && s[3] >= 3 * s[2] && (f(s[0] + s[2]) >= f(w_) - 0.5 * ch || f(s[0] + s[2]) >= f(w_) - ch && f(s[0]) > f(end) + 2. * ch);
    let size = |s: &[i64]| f(s[3]) >= 0.3 * ch && f(s[3]) <= 3. * ch && f(s[2]) >= 0.25 * ch && f(s[2]) <= 4. * ch;
    let (tb0, tb1) = (t[1].div_euclid(iq), t[3].div_euclid(iq));
    // the wedge as one grey patch
    let (llab, lb) = pieces(&below(&small, 230));
    let far = (2. * ch).max(0.03 * f(sh));
    let wl: Vec<bool> = marks(&lb).iter().enumerate().map(|(i, l)| i > 0 && (f(l[1]) <= far || f(l[1] + l[3]) >= f(sh) - far)
        && (f(l[0] + l[2]) >= f(sw) - far && f(l[4]) > ch * ch || f(l[0] + l[2]) >= f(sw) - 0.3 * ch && f(l[4]) > 0.2 * ch * ch)).collect();
    let mut light = vec![0usize; n];
    for (l, p) in lab.px.iter().zip(&llab.px) { if *l > 0 { light[*l as usize] = *p as usize; } }
    let field = mean(&between(&small, dark, TAB_GREY), (2. * ch) as usize | 1);
    let grey_at = |s: &[i64]| field.px[held(s[1] + s[3] / 2, small.h) * small.w + held(s[0] + s[2] / 2, small.w)];
    let (mut sized, mut printed, mut corner) = (vec![false; n], vec![false; n], vec![false; n]);
    for i in 1..n {
        let s = &st[i];
        let [x, y, bw, bh, area] = *s;
        let sparse = f(area) < 0.3 * f(bw) * f(bh);
        let edge = at_edge(s);
        corner[i] = wl[light[i]] && (y + bh <= tb0 || y >= tb1 || sparse && (y < tb0 || y + bh > tb1));
        sized[i] = size(s) && !edge && !streak(s) && !corner[i];
        let wedge = (y + bh <= tb0 && f(y) <= 2. * ch || y >= tb1 && f(y + bh) >= f(sh) - 2. * ch) && sparse;
        let big = (f(bh) > 3. * ch || f(bw) > 4. * ch) && !edge && f(x + bw) <= f(end) + 0.5 * ch && !wedge && !corner[i];
        printed[i] = sized[i] && grey_at(s) <= lean || big;
    }
    let mid = |s: &[i64]| f(s[1]) + f(s[3]) / 2.;
    // along the row, out to the spine
    let follows = |s: &[i64], p: &[i64]| (mid(p) - mid(s)).abs() < 0.8 * ch && f(s[0] - (p[0] + p[2])) < 2.5 * ch && s[0] + s[2] > p[0];
    let mut src: Vec<usize> = (1..n).filter(|i| printed[*i]).collect();
    for _ in 0..50 {
        let add: Vec<usize> = (1..n).filter(|&i| sized[i] && !printed[i] && f(st[i][3]) >= 0.5 * ch && f(st[i][2]) >= 0.5 * ch && src.iter().any(|p| follows(&st[i], &st[*p]))).collect();
        if add.is_empty() { break; }
        for i in &add { printed[*i] = true; }
        // what was there before has been asked
        src = add;
    }
    // a glyph that the block's edge runs through
    for i in 1..n { let s = &st[i]; printed[i] |= sized[i] && s[0] < end && s[0] + s[2] > end && s[1] >= tb0 && s[1] + s[3] <= tb1; }
    let mut keep = lab.map(|l| u8::from(printed[l as usize]));
    let mut boxes: Vec<[i64; 4]> = (1..n).filter(|i| printed[*i]).map(|i| [st[i][0], st[i][1], st[i][2], st[i][3]]).collect();
    // light print: thin pieces, joined over a third of a glyph
    let kj = ((ch / 3.) as usize).max(3) | 1;
    let (jlab, jb) = pieces(&dilate(&m, kj, kj));
    let jn = jb.len();
    let half = (kj / 2) as i64;
    let js: Vec<[i64; 4]> = marks(&jb).iter().map(|j| [j[0] + half, j[1] + half, (j[2] - 2 * half).max(1), (j[3] - 2 * half).max(1)]).collect();
    let has = met(&jlab, jn, |i| keep.px[i] > 0);
    let core = met(&jlab, jn, |i| corner[lab.px[i] as usize]);
    let (mut gsized, mut gprint, mut glike, mut gedge) = (vec![false; jn], vec![false; jn], vec![false; jn], vec![false; jn]);
    for i in 1..jn {
        let s = &js[i];
        gedge[i] = at_edge(s) || core[i] || streak(s);
        let free = !gedge[i] && !has[i];
        gsized[i] = size(s) && free;
        gprint[i] = gsized[i] && grey_at(s) <= lean;
        glike[i] = f(s[3]) >= 0.5 * ch && f(s[3]) <= 3. * ch && f(s[2]) >= 0.15 * ch && f(s[2]) <= 4. * ch && free && grey_at(s) <= 0.2;
    }
    // three or more side by side: a running head on grey paper
    let mut cand: Vec<usize> = (1..jn).filter(|&i| { let s = &js[i]; let (w, h) = (f(s[2]), f(s[3])); gsized[i] && h >= 0.7 * ch && w >= 0.5 * ch && h <= 2. * ch && w <= 2. * ch && s[0] + s[2] <= end && grey_at(s) <= 0.3 }).collect();
    cand.sort_by_key(|i| js[*i][0]);
    for &i in &cand {
        let mut run = vec![i];
        for &j in &cand {
            let l = &js[*run.last().unwrap()];
            if js[j][0] > l[0] && (mid(&js[j]) - mid(&js[i])).abs() < 0.3 * ch && f(js[j][0] - (l[0] + l[2])) < 1.5 * ch { run.push(j); }
        }
        if run.len() >= 3 { for i in run { gprint[i] = true; } }
    }
    let mut src: Vec<[i64; 4]> = boxes.iter().copied().chain((1..jn).filter(|i| gprint[*i]).map(|i| js[i])).collect();
    for _ in 0..50 {
        let add: Vec<usize> = (1..jn).filter(|&i| glike[i] && !gprint[i] && src.iter().any(|p| follows(&js[i], p))).collect();
        if add.is_empty() { break; }
        for i in &add { gprint[*i] = true; }
        src = add.iter().map(|i| js[*i]).collect();
    }
    // a glyph far out on the line of others, in the shadow
    if !boxes.is_empty() {
        let line: Vec<f64> = boxes.iter().map(|b| mid(b)).chain((1..jn).filter(|i| gprint[*i]).map(|i| mid(&js[i]))).collect();
        for i in 1..jn {
            let s = &js[i];
            let square = |v: i64| f(v) >= 0.7 * ch && f(v) <= 1.5 * ch;
            if gsized[i] && square(s[2]) && square(s[3]) && !gprint[i] && grey_at(s) <= 0.2 && line.iter().any(|l| (l - mid(s)).abs() < 0.3 * ch) { gprint[i] = true; }
        }
    }
    if gprint.contains(&true) {
        on(&mut keep, |i| gprint[jlab.px[i] as usize] && m.px[i] > 0);
        boxes.extend((1..jn).filter(|i| gprint[*i]).map(|i| js[i]));
    }
    // patches of the wedge without print in them: all of them, or what is above or below the block
    let close = dilate(&keep, 5, 5);
    let kept = met(&lab, n, |i| keep.px[i] > 0);
    let outside = |y: i64| y < tb0 || y >= tb1;
    let w = small.w;
    let mut bad = met(&llab, lb.len(), |i| close.px[i] > 0);
    let mut bad_out = met(&llab, lb.len(), |i| close.px[i] > 0 && outside((i / w) as i64));
    for i in (1..n).filter(|i| sized[*i] && !kept[*i]) { bad[light[i]] = true; if outside((mid(&st[i]) as i64).clamp(0, sh - 1)) { bad_out[light[i]] = true; } }
    let mut wipe = Grey::new(small.w, small.h, 1);
    on(&mut wipe, |i| { let l = llab.px[i] as usize; wl[l] && (!bad[l] || !bad_out[l] && outside((i / w) as i64)) });
    if wipe.px.iter().any(|v| *v > 0) { let k = (ch / 2.) as usize | 1; let more = dilate(&wipe, k, k); on(&mut wipe, |i| more.px[i] > 0 && small.px[i] < 255); }
    if !boxes.is_empty() {
        // of each row: where its print ends
        let mut right = vec![-1i64; small.h];
        for b in &boxes { for y in ((f(b[1]) - 1.5 * ch) as i64).max(0)..((f(b[1] + b[3]) + 1.5 * ch) as i64).min(sh) { let r = &mut right[y as usize]; *r = (*r).max(b[0] + b[2]); } }
        let (r0, r1) = (((f(tb0) - ch) as i64).max(0), ((f(tb1) + ch) as i64).min(sh));
        let mut inside: Vec<bool> = right.iter().enumerate().map(|(y, r)| *r >= 0 || (r0..r1).contains(&(y as i64))).collect();
        // a last line in the shadow just past the block
        for i in (1..jn).filter(|i| !gedge[*i] && has[*i]) {
            let s = &js[i];
            if s[1] < r1 && s[1] + s[3] > r0 && (s[1] < r0 || s[1] + s[3] > r1) && f(s[3]) <= 6. * ch && f(s[0] + s[2]) <= f(end) + 0.5 * ch { for y in s[1].max(0)..(s[1] + s[3]).min(sh) { inside[y as usize] = true; } }
        }
        let (a, z) = (round(pad * ch), round(0.3 * ch));
        let start: Vec<i64> = right.iter().zip(&inside).map(|(r, i)| (if *i { (r + a).max(end + z) } else { sw / 2 }).min(sw)).collect();
        on(&mut wipe, |i| (i % w) as i64 >= start[i / w]);
    }
    for (d, k) in wipe.px.iter_mut().zip(&keep.px) { if *k > 0 { *d = 0; } }
    // at full size, never next to print
    if wipe.px.iter().all(|v| *v == 0) { return None; }
    if flip { (wipe, keep) = (flipped(&wipe), flipped(&keep)); }
    let mut full = near(&wipe, g.w, g.h);
    let by = dilate(&near(&keep, g.w, g.h), 2 * q + 1, 2 * q + 1);
    for (d, k) in full.px.iter_mut().zip(&by.px) { if *k > 0 { *d = 0; } }
    white(v, &full)
}
fn flipped(g: &Grey) -> Grey { let mut o = g.clone(); for r in o.px.chunks_mut(g.w) { r.reverse(); } o }
