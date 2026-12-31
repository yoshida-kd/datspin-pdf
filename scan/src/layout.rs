//! From scans to the pages of a book: spreads parted, each page straightened and trimmed, and all of them put on one size of paper.
//! First every scan is looked at by itself (analyse); then the whole book is planned: one size, one scale, and the print at the same
//! place on every page of a side; then the pages are made (cut, the light, tidy::tidy, put). Only geometry and the smooth gain
//! of the light touch the dots. (Refolio's layout.py, which has the pages each number comes from.)
use crate::dewarp::{self, How, Method};
use crate::geometry::{estimate_skew, straighten, straighten_matrix, vertical_lean, Maps, Point};
use crate::gutter::{consistent, find_split, Split};
use crate::illum::{page_box, Spine};
use crate::img::{enlarge, grey, median, round, rows, shrink, Affine, Grey};
use crate::margins::{page_number, text_box};
use crate::sv600;

const MM: f64 = 25.4;
/// Paper, upright, in mm.
pub const SIZES: [(&str, f64, f64); 8] = [("a6", 105., 148.), ("b6", 128., 182.), ("a5", 148., 210.), ("b5", 182., 257.), ("a4", 210., 297.), ("b4", 257., 364.), ("a3", 297., 420.), ("letter", 215.9, 279.4)];
/// Of these the smallest that the pages fit in is taken by itself.
const AUTO: usize = 7;
/// For a book scanned from above, whose size is known only roughly: the nearest of these.
const OVERHEAD: [&str; 4] = ["a6", "a5", "a4", "a3"];
/// Wider than this for its height: two pages side by side.
pub const SPREAD_ASPECT: f64 = 1.15;
/// A page whose print is farther from where the book has it (of the paper) stays where it is.
const ALIGN_LIMIT: f64 = 0.04;
/// Print of fewer pieces does not place its page.
const SPARSE: usize = 60;
/// Degrees; less is left alone.
const SKEW_MIN: f64 = 0.05;
/// The curl is made flat where lines move by so many glyphs (the second: on faint print), or glyphs are so much squeezed.
const DEWARP: (f64, f64, f64) = (0.3, 0.2, 1.1);
/// Dots: a hand this near to print is told of.
pub const HAND_ON_PRINT: f64 = 2.;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Side { L, R, /** a page by itself */ #[default] S }
impl Side {
    pub fn spine(self) -> Spine { match self { Side::L => Spine::Right, Side::R => Spine::Left, Side::S => Spine::None } }
    fn outer(self) -> Spine { match self { Side::L => Spine::Left, Side::R => Spine::Right, Side::S => Spine::None } }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Choice { #[default] Auto, On, Off }
/// The curl of a page and the tables that make it flat.
#[derive(Clone, Debug)]
pub struct Curl { /** in glyphs */ pub dy: f64, pub stretch: f64, pub size: (usize, usize), /** false: its lines stay as they are */ pub vertical: bool, pub maps: Maps }
/// One page on a scan. x0, x1: its columns there; then turned and sheared, made flat, and cut to `paper`. text: the block of print on
/// that; marks: how many pieces it rests on.
#[derive(Clone, Debug, Default)]
pub struct Part {
    pub side: Side, pub x0: usize, pub x1: usize, pub angle: f64, pub shear: f64, pub paper: [i64; 4], pub text: Option<[i64; 4]>, pub marks: usize,
    pub curl: Option<Curl>, /** width and height of the paper before it was made flat */ pub flat: (i64, i64),
    /** scanned from above: where it lies there */ pub sheet: Option<sv600::Sheet>, /** dots between a hand on the page and the nearest print */ pub hand: Option<f64>,
    /** all that is printed, when it is known: it stays on the paper */ pub ink: Option<[i64; 4]>,
}
#[derive(Clone, Debug, Default)]
pub struct Scan { pub w: usize, pub h: usize, pub spread: bool, pub split: Option<Split>, pub overhead: bool, pub parts: Vec<Part> }
#[derive(Clone, Copy, Debug)]
pub struct Ask { pub split: Choice, /** most scans of the book are spreads */ pub spreads: bool, pub dewarp: Choice, /** the picture is one page of a spread already */ pub side: Option<Side>, pub deskew: bool, /** white beside the paper before the scanner's black begins, of the side */ pub margin: f64 }
impl Default for Ask { fn default() -> Self { Ask { split: Choice::Auto, spreads: true, dewarp: Choice::Auto, side: None, deskew: true, margin: 0.03 } } }

/// Turned as the page is shown: by so many degrees with the clock.
pub fn orient(g: Grey, degrees: i32) -> Grey {
    let k = degrees.div_euclid(90).rem_euclid(4);
    if k == 0 { return g; }
    let (w, h, c) = (g.w, g.h, g.c);
    let mut o = if k == 2 { Grey::new(w, h, c) } else { Grey::new(h, w, c) };
    let n = o.w * c;
    rows(&mut o.px, n, |y, r| for (x, d) in r.chunks_mut(c).enumerate() {
        let (sx, sy) = match k { 1 => (y, h - 1 - x), 2 => (w - 1 - x, h - 1 - y), _ => (w - 1 - y, x) };
        d.copy_from_slice(&g.px[(sy * w + sx) * c..][..c]);
    });
    o
}
/// Two pages side by side, or one lying on its side? Two page numbers or a shadow say the first, one number in the middle the second;
/// else what the book is.
pub fn is_spread(g: &Grey, s: &Split, spreads: bool) -> bool {
    let half = |a, b| page_number(&g.cut(a, 0, b, g.h)).is_some();
    if half(0, s.x) && half(s.x, g.w) { return true; }
    let w = g.w as f64;
    if page_number(g).is_some_and(|n| (n.0 - w / 2.).abs() < 0.05 * w) { return false; }
    s.shadow as f64 / w > 0.02 || spreads
}
/// So many places behind the point.
fn short(v: f64, n: usize) -> f64 { format!("{v:.n$}").parse().unwrap_or(v) }

/// g: one scan as it is shown.
pub fn analyse(g: &Grey, ask: &Ask) -> Scan {
    let (w, h) = (g.w, g.h);
    let split = if ask.side.is_none() && (ask.split == Choice::On || ask.split == Choice::Auto && w as f64 / h as f64 > SPREAD_ASPECT) { Some(find_split(g)).filter(|s| ask.split == Choice::On || is_spread(g, s, ask.spreads)) } else { None };
    let halves = match (&split, ask.side) { (Some(s), _) => vec![(Side::L, 0, s.x), (Side::R, s.x, w)], (_, side) => vec![(side.unwrap_or(Side::S), 0, w)] };
    let parts = halves.into_iter().map(|(side, x0, x1)| {
        let mut img = g.cut(x0, 0, x1, h);
        let (mut a, mut sh) = (0., 0.);
        if ask.deskew {
            // a long level rule says it better than the lines of print
            a = vertical_lean(&img.turned()).0.map_or_else(|| estimate_skew(&img), |l| l.atan().to_degrees());
            if a.abs() < SKEW_MIN { a = 0.; }
            let turned = (a != 0.).then(|| straighten(&img, a, 0.).0);
            if let Some(l) = vertical_lean(turned.as_ref().unwrap_or(&img)).0.filter(|l| l.abs() >= SKEW_MIN.to_radians().tan()) { sh = -l; }
            if sh != 0. { img = straighten(&img, a, sh).0; } else if let Some(t) = turned { img = t; }
        }
        let spine = side.spine();
        let first = page_box(&img, spine, ask.margin);
        let (mut b, mut curl) = (first, None);
        if side != Side::S && ask.dewarp != Choice::Off {
            let (maps, i) = dewarp::measure(&img, spine, &How { method: Method::Both, k_min: 0.5, ..How::default() });
            let dy = i.dy_max / i.char_px.max(1.);
            let bent = dy >= if i.faint { DEWARP.1 } else { DEWARP.0 };
            if let Some(maps) = maps.filter(|_| ask.dewarp == Choice::On || bent || i.stretch_max >= DEWARP.2) {
                // lines are moved only where they can be seen to bend
                let vertical = ask.dewarp == Choice::On || bent;
                let maps = if vertical { maps } else { dewarp::level(&maps) };
                img = dewarp::apply(&img, &maps, (i.width_out, img.h), 1.);
                curl = Some(Curl { dy: short(dy, 3), stretch: short(i.stretch_max, 3), size: (img.w, img.h), vertical, maps });
                b = page_box(&img, spine, ask.margin);
            }
        }
        let (text, marks) = text_box(&img.cut(b.0, b.1, b.2, b.3), side.outer());
        let i = |v: usize| v as i64;
        Part { side, x0, x1, angle: short(a, 3), shear: short(sh, 5), paper: [i(b.0), i(b.1), i(b.2), i(b.3)], text, marks, curl, flat: (i(first.2) - i(first.0), i(first.3) - i(first.1)), ..Part::default() }
    }).collect();
    Scan { w, h, spread: split.is_some(), split, overhead: false, parts }
}

/// A spread scanned from above (grey or colour): each page made straight, then looked at. None: the pages were not found.
pub fn analyse_overhead(im: &Grey, dewarp: Choice) -> Option<Scan> {
    let one;
    let g = if im.c == 1 { im } else { one = grey(im); &one };
    let parts = sv600::sheets(im)?.into_iter().zip([Side::L, Side::R]).map(|(mut sheet, side)| {
        let mut hand = None;
        if im.c == 3 {
            if let Some((m, far)) = sv600::hand(&sv600::rectify(im, &sheet, 1.), 1.) {
                hand = Some(short(far.min(1e6), 1));
                // rows that a finger bends are put back first
                let mut page = sv600::rectify(g, &sheet, 1.);
                for (d, m) in page.px.iter_mut().zip(&m.px) { if *m > 0 { *d = 255; } }
                sheet.press = sv600::press(&page, &m, 1.);
            }
        }
        let mut p = analyse(&sv600::rectify(g, &sheet, 1.), &Ask { side: Some(side), dewarp, ..Ask::default() }).parts.remove(0);
        (p.sheet, p.hand) = (Some(sheet), hand);
        p
    }).collect();
    Some(Scan { w: im.w, h: im.h, spread: true, split: None, overhead: true, parts })
}

/// A size of paper by its name; None: there is none.
fn size_of(name: &str) -> Option<(&'static str, f64, f64)> { SIZES.iter().find(|s| s.0.eq_ignore_ascii_case(name)).copied() }
/// The paper for pages of these sizes (mm), and how much they are made larger or smaller for it. None: the smallest they fit in, as they are.
pub fn choose_size(pages: &[(f64, f64)], size: Option<&str>) -> (&'static str, (f64, f64), f64) {
    let (pw, ph) = if pages.is_empty() { (210., 297.) } else { middle(pages) };
    let lying = |s: (&'static str, f64, f64)| (s.0, if pw > ph { (s.2, s.1) } else { (s.1, s.2) });
    let (name, s) = match size.and_then(size_of) {
        Some(s) => lying(s),
        None => {
            if let Some((n, s)) = SIZES[..AUTO].iter().map(|s| lying(*s)).find(|(_, s)| pw <= s.0 * 1.01 && ph <= s.1 * 1.01) { return (n, s, 1.); }
            lying(SIZES[AUTO - 1])
        }
    };
    (name, s, (s.0 / pw).min(s.1 / ph))
}
fn middle(p: &[(f64, f64)]) -> (f64, f64) { (median(p.iter().map(|p| p.0).collect()), median(p.iter().map(|p| p.1).collect())) }
fn overhead_size(pages: &[(f64, f64)]) -> &'static str {
    let (pw, ph) = middle(pages);
    let off = |n: &str| { let s = size_of(n).unwrap(); (ph / if pw > ph { s.1 } else { s.2 }).ln().abs() };
    OVERHEAD.into_iter().reduce(|a, b| if off(b) < off(a) { b } else { a }).unwrap()
}

/// Where a page of the book goes. scale: dots of the paper for one of the scan; at: where the page's upper left corner comes.
#[derive(Clone, Debug, PartialEq)]
pub struct Place { /** which scan, and which of its parts */ pub scan: usize, pub part: usize, pub side: Side, pub scale: f64, pub at: (i64, i64), pub canvas: (usize, usize), /** the paper in points */ pub paper: (f64, f64) }
#[derive(Clone, Debug, PartialEq)]
pub struct Book { pub size: &'static str, pub mm: (f64, f64), pub dpi: f64, pub scale: f64, /** scans whose split jumps away from the others': to be looked at */ pub odd_splits: Vec<usize>, /** pages (of the result) with a hand on the print */ pub hands: Vec<usize> }
#[derive(Clone, Copy, Debug)]
pub struct Want<'a> { /** None: found from the pages */ pub size: Option<&'a str>, pub dpi_most: f64, /** the right page comes first */ pub from_right: bool }
impl Default for Want<'_> { fn default() -> Self { Want { size: None, dpi_most: 400., from_right: false } } }

/// dpis: of each scan. The pages in the order they are read.
pub fn plan(scans: &[Scan], dpis: &[f64], want: &Want) -> (Vec<Place>, Book) {
    let parts: Vec<(usize, usize, &Part)> = scans.iter().enumerate().flat_map(|(i, s)| s.parts.iter().enumerate().map(move |(k, p)| (i, k, p))).collect();
    let mm = |v: i64, i: usize| v as f64 / dpis[i] * MM;
    let paper: Vec<(f64, f64)> = parts.iter().map(|(i, _, p)| (mm(p.paper[2] - p.paper[0], *i), mm(p.paper[3] - p.paper[1], *i))).collect();
    // the size is chosen on the pages as they were scanned: a page made flat is wider
    let scanned: Vec<(f64, f64)> = parts.iter().zip(&paper).map(|((i, _, p), q)| (mm(p.flat.0, *i), q.1)).collect();
    let above = parts.iter().filter(|p| p.2.sheet.is_some()).count() * 2 > parts.len();
    let size = want.size.or_else(|| above.then(|| overhead_size(&scanned)));
    let (name, (sw, sh), f) = choose_size(&scanned, size);
    let dpi = want.dpi_most.min(median(dpis.to_vec()) * f);
    let canvas = (round(sw / MM * dpi), round(sh / MM * dpi));
    let placed = |p: &Part| p.text.filter(|_| p.marks >= SPARSE);
    // of each side: where the block of print is (its middle across, its top), the paper, and from the spine: the start of the
    // lines and the width of the block. The outer edge of the paper is not the book's, the spine is
    let e = if want.from_right { 2 } else { 0 };
    let start = |p: &Part, t: &[i64; 4], j: usize| mm(t[e], parts[j].0) - if p.side == Side::R { 0. } else { paper[j].0 };
    let of = |side: Side| {
        let js: Vec<usize> = (0..parts.len()).filter(|j| parts[*j].2.side == side).collect();
        let l: Vec<(usize, [i64; 4])> = js.iter().filter_map(|&j| placed(parts[j].2).map(|t| (j, t))).collect();
        let text = (!l.is_empty()).then(|| middle(&l.iter().map(|(j, t)| ((t[0] + t[2]) as f64 / 2. / dpis[parts[*j].0] * MM, mm(t[1], parts[*j].0))).collect::<Vec<_>>()));
        let across = (side != Side::S && !l.is_empty()).then(|| (median(l.iter().map(|(j, t)| start(parts[*j].2, t, *j)).collect()), median(l.iter().map(|(j, t)| mm(t[2] - t[0], parts[*j].0)).collect())));
        (text, middle(&js.iter().map(|j| paper[*j]).collect::<Vec<_>>()), across)
    };
    let sides = [of(Side::L), of(Side::R), of(Side::S)];
    let mut pages: Vec<Place> = parts.iter().enumerate().map(|(j, (i, k, p))| {
        let dots = dpis[*i] / MM;
        let (pw, ph) = paper[j];
        let (mut x, mut y) = ((sw - pw * f) / 2., (sh - ph * f) / 2.);
        let (tmed, pmed, across) = &sides[p.side as usize];
        let at = |t: &[i64; 4], n: usize| t[n] as f64 / dots;
        if let (Some(t), Some(tmed)) = (placed(p), tmed) {
            let (bx, by) = ((sw - pmed.0 * f) / 2., (sh - pmed.1 * f) / 2.);
            let tx = bx + (tmed.0 - (t[0] + t[2]) as f64 / 2. / dots) * f;
            let ty = by + (tmed.1 - at(&t, 1)) * f;
            if let Some((a0, width)) = across {
                let d = start(p, &t, j) - a0;
                let d = if (d * f).abs() <= ALIGN_LIMIT * sw { 0. } else { d };
                let edge = (sw - width * f) / 2. + if e == 2 { width * f } else { 0. };
                x = edge + d * f - at(&t, e) * f;
            } else if (tx - x).abs() <= ALIGN_LIMIT * sw { x = tx; }
            if (ty - y).abs() <= ALIGN_LIMIT * sh { y = ty; }
            // the print stays on the paper
            let (x0, x1, y0, y1) = (x + at(&t, 0) * f, x + at(&t, 2) * f, y + at(&t, 1) * f, y + at(&t, 3) * f);
            x += (-x0).max(0.) - (x1 - sw).max(0.);
            y += (-y0).max(0.) - (y1 - sh).max(0.);
        }
        let mut r = dpi * f / dpis[*i];
        if let Some(t) = p.text {
            // too large for it: this page is made smaller
            let (tw, th) = ((t[2] - t[0]) as f64 / dots * f, (t[3] - t[1]) as f64 / dots * f);
            let q = 1f64.min(0.98 * sw / tw).min(0.98 * sh / th);
            if q < 1. {
                let fq = f * q;
                x = (sw - tw * q) / 2. - at(&t, 0) * fq;
                y = (y + at(&t, 1) * (f - fq)).max(0.01 * sh - at(&t, 1) * fq).min(0.99 * sh - at(&t, 3) * fq);
                r *= q;
            }
        }
        let mut to = (x / MM * dpi, y / MM * dpi);
        if let Some(ink) = &p.ink { (r, to) = keep_ink(ink, r, to, canvas); }
        Place { scan: *i, part: *k, side: p.side, scale: r, at: (round(to.0), round(to.1)), canvas: (canvas.0 as usize, canvas.1 as usize), paper: (sw / MM * 72., sh / MM * 72.) }
    }).collect();
    if want.from_right { pages.sort_by_key(|p| (p.scan, p.side == Side::L)); }
    let l: Vec<(usize, f64, f64)> = scans.iter().enumerate().filter_map(|(i, s)| s.split.map(|q| (i, q.x as f64, s.w as f64))).collect();
    let odd = if l.len() >= 4 { consistent(&l.iter().map(|l| l.1).collect::<Vec<_>>(), &l.iter().map(|l| l.2).collect::<Vec<_>>()).into_iter().map(|k| l[k].0).collect() } else { vec![] };
    let hands = pages.iter().enumerate().filter(|(_, p)| scans[p.scan].parts[p.part].hand.is_some_and(|h| h <= HAND_ON_PRINT)).map(|(j, _)| j).collect();
    (pages, Book { size: name, mm: (sw, sh), dpi, scale: f, odd_splits: odd, hands })
}
/// Every mark stays on the paper: the page is moved, or made smaller about the middle of its marks.
fn keep_ink(ink: &[i64; 4], mut r: f64, at: (f64, f64), canvas: (i64, i64)) -> (f64, (f64, f64)) {
    let k = ink.map(|v| v as f64);
    let one = |a: f64, z: f64, c: f64| (c - 2. * 0.004 * c) / (r * (z - a)).max(1.);
    let (cw, ch) = (canvas.0 as f64, canvas.1 as f64);
    let q = 1f64.min(one(k[0], k[2], cw)).min(one(k[1], k[3], ch));
    let (mut x, mut y) = at;
    if q < 1. { let (cx, cy) = ((k[0] + k[2]) / 2., (k[1] + k[3]) / 2.); (x, y) = (x + r * cx - r * q * cx, y + r * cy - r * q * cy); r *= q; }
    let shift = |p: f64, a: f64, z: f64, c: f64| p + ((0.004 * c - (r * a + p)).max(0.) - (r * z + p - (c - 0.004 * c)).max(0.));
    (r, (shift(x, k[0], k[2], cw), shift(y, k[1], k[3], ch)))
}

/// One page out of a scan (grey or colour) that is s times as large as the one that was looked at.
pub fn cut(g: &Grey, p: &Part, s: f64) -> Grey {
    let n = |v: f64| round(v * s) as usize;
    let mut o = match &p.sheet { Some(f) => sv600::rectify(g, f, s), None => g.cut(n(p.x0 as f64), 0, n(p.x1 as f64).min(g.w), g.h) };
    if p.angle != 0. || p.shear != 0. { o = straighten(&o, p.angle, p.shear).0; }
    if let Some(c) = &p.curl { o = dewarp::apply(&o, &c.maps, c.size, s); }
    let b = p.paper.map(|v| n(v as f64));
    o.cut(b[0], b[1], b[2].min(o.w), b[3].min(o.h))
}
/// The page (from cut, after its light) on the paper of the book.
pub fn put(g: Grey, p: &Place, s: f64) -> Grey {
    let r = p.scale / s;
    let n = |v: usize| round(v as f64 * r).max(1) as usize;
    let g = if (r - 1.).abs() <= 1e-3 { g } else if r < 1. { shrink(&g, n(g.w), n(g.h)) } else { enlarge(&g, n(g.w), n(g.h)) };
    let (cw, ch) = p.canvas;
    let mut o = Grey::of(cw, ch, g.c, vec![255; cw * ch * g.c]);
    let span = |at: i64, from: usize, to: usize| { let (a, d) = ((-at).max(0) as usize, at.max(0) as usize); (a, d, from.saturating_sub(a).min(to.saturating_sub(d))) };
    let ((sx, dx, w), (sy, dy, h)) = (span(p.at.0, g.w, cw), span(p.at.1, g.h, ch));
    if w > 0 { for y in 0..h { let d = ((dy + y) * cw + dx) * g.c; o.px[d..d + w * g.c].copy_from_slice(&g.row(sy + y)[sx * g.c..(sx + w) * g.c]); } }
    o
}

/// Where the places of a scan are on the paper. None for a page that was made flat: `onto` tells each place then.
pub fn page_map(p: &Part, at: &Place, h: usize) -> Option<Affine> {
    if p.curl.is_some() || p.sheet.is_some() { return None; }
    let m = straighten_matrix(p.x1 - p.x0, h, p.angle, p.shear);
    let r = at.scale;
    let row = |i: usize, box_: i64, to: i64| [m[i][0] * r, m[i][1] * r, (m[i][2] - m[i][0] * p.x0 as f64 - box_ as f64) * r + to as f64];
    Some([row(0, p.paper[0], at.at.0), row(1, p.paper[1], at.at.1)])
}
/// For every STEP-th dot of the scan (from 0 to the first at its edge or beyond) its place on the paper, for a page that was made flat:
/// rows of points, and how many are in one.
pub fn page_grid(p: &Part, at: &Place, (w, h): (usize, usize)) -> Option<(Vec<Point>, usize)> {
    let c = p.curl.as_ref()?;
    let (nx, ny) = ((w + GRID).div_ceil(GRID), (h + GRID).div_ceil(GRID));
    let m = straighten_matrix(p.x1 - p.x0, h, p.angle, p.shear);
    let want: Vec<Point> = (0..ny).flat_map(|y| (0..nx).map(move |x| (x, y))).map(|(x, y)| crate::geometry::at(&m, ((x * GRID) as f64 - p.x0 as f64, (y * GRID) as f64))).collect();
    let mut g = c.maps.invert_all(&want);
    // beyond the scan the stretch at the spine would go on too far: the cell before it goes on instead
    let on = |a: Point, b: Point| (2. * a.0 - b.0, 2. * a.1 - b.1);
    if (nx - 1) * GRID + 1 > w && nx > 2 { for y in 0..ny { let i = y * nx + nx - 1; g[i] = on(g[i - 1], g[i - 2]); } }
    if (ny - 1) * GRID + 1 > h && ny > 2 { for i in (ny - 1) * nx..ny * nx { g[i] = on(g[i - nx], g[i - 2 * nx]); } }
    for q in &mut g { *q = ((q.0 - p.paper[0] as f64) * at.scale + at.at.0 as f64, (q.1 - p.paper[1] as f64) * at.scale + at.at.1 as f64); }
    Some((g, nx))
}
/// Dots of the scan between two points of page_grid.
pub const GRID: usize = 32;
/// The affine that is nearest to a grid.
pub fn nearest_affine(g: &[Point], nx: usize) -> Affine {
    let (n, ny) = (g.len() as f64, g.len() / nx);
    let place = |i: usize| ((i % nx * GRID) as f64, (i / nx * GRID) as f64);
    let mid = (((nx - 1) * GRID) as f64 / 2., ((ny - 1) * GRID) as f64 / 2.);
    let (mut vx, mut vy) = (0., 0.);
    for i in 0..g.len() { let q = place(i); vx += (q.0 - mid.0).powi(2); vy += (q.1 - mid.1).powi(2); }
    let row = |f: &dyn Fn(&Point) -> f64| {
        let m = g.iter().map(f).sum::<f64>() / n;
        let (mut a, mut b) = (0., 0.);
        for (i, p) in g.iter().enumerate() { let q = place(i); a += (q.0 - mid.0) * (f(p) - m); b += (q.1 - mid.1) * (f(p) - m); }
        let (a, b) = (a / vx, b / vy);
        [a, b, m - a * mid.0 - b * mid.1]
    };
    [row(&|p| p.0), row(&|p| p.1)]
}
/// A place of the scan on the paper (not of one scanned from above).
pub fn onto(p: &Part, at: &Place, h: usize, q: Point) -> Point {
    let m = straighten_matrix(p.x1 - p.x0, h, p.angle, p.shear);
    let mut q = crate::geometry::at(&m, (q.0 - p.x0 as f64, q.1));
    if let Some(c) = &p.curl { q = c.maps.invert(q); }
    ((q.0 - p.paper[0] as f64) * at.scale + at.at.0 as f64, (q.1 - p.paper[1] as f64) * at.scale + at.at.1 as f64)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_book_on_one_paper() {
        // A5 pages at 300 dpi whose print wanders by a few dots, and a title page
        let page = |side, dx: i64, marks| Part { side, x1: 1748, paper: [0, 0, 1748, 2480], flat: (1748, 2480), text: Some([200 + dx, 220 + dx, 1500 + dx, 2200 + dx]), marks, ..Part::default() };
        let scans: Vec<Scan> = (0..6).map(|i| Scan { w: 3496, h: 2480, spread: true, parts: vec![page(Side::L, i * 3, 900), page(Side::R, -i * 2, if i == 5 { 12 } else { 900 })], ..Scan::default() }).collect();
        let (l, b) = plan(&scans, &[300.; 6], &Want::default());
        assert_eq!((b.size, l.len(), l[0].canvas), ("a5", 12, (1748, 2480)));
        // where the print begins on the paper: the same on each page of a side
        let left = |k: usize| l[k].at.0 + scans[l[k].scan].parts[l[k].part].text.unwrap()[0];
        for k in [2, 4, 6, 8, 10] { assert!((left(k) - left(0)).abs() <= 1, "{k}: {} {}", left(k), left(0)); }
        assert_eq!(l[11].at, (0, 0));
        let r = plan(&scans, &[300.; 6], &Want { from_right: true, ..Want::default() }).0;
        assert_eq!((r[0].side, r[1].side), (Side::R, Side::L));
        // named in either case
        assert_eq!(plan(&scans, &[300.; 6], &Want { size: Some("A4"), ..Want::default() }).1.size, "a4");
    }
}
