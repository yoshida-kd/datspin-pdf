//! From detections to the lines in reading order, as NDLOCR-Lite's Python code does it:
//! ndl_parser.convert_to_xml_string3 (lines into text blocks, ad and table blocks), then
//! reading_order (xy_cut.block_xy_cut.solve, order.reorder.sort_lines with the 割注 grouping and
//! remove_dup, order.smooth_order). Kept as close to the Python as possible, quirks included, because the
//! point is to give the same lines in the same order.
use std::cmp::Ordering;

pub const TB: usize = 0; // text_block
const AD: usize = 7; // block_ad
const TABLE: usize = 15; // block_table
pub const NOTE: usize = 4; // line_note (割注)

pub fn is_line_class(c: usize) -> bool {
    (1..=5).contains(&c) || c == 16
}

/// A detection: [x0, y0, x1, y1], score, class, predicted length class.
#[derive(Clone)]
pub struct Det {
    pub class: usize,
    pub conf: f32,
    pub bx: [i32; 4],
    pub cc: i64,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub class: usize,
    /// CONF as written in the XML (3 decimals); None when the line was made from a bare text block
    pub conf: Option<f64>,
    /// PRED_CHAR_CNT; 100 when absent
    pub cc: f64,
    pub order: f64,
}

#[derive(Clone, Debug)]
enum El {
    Line(Line),
    Text(Vec<El>),
    Block(Vec<El>),
    Wari { x: i32, y: i32, w: i32, h: i32, order: f64, lines: Vec<El> },
}

type Poly = [(i32, i32); 4];

fn point_in_polygon(pt: (i32, i32), poly: &Poly, measure: bool) -> f64 {
    let (x, y) = (pt.0 as f64, pt.1 as f64);
    let n = poly.len();
    let seg = |px: f64, py: f64, x1: f64, y1: f64, x2: f64, y2: f64| {
        let l2 = (x2 - x1).powi(2) + (y2 - y1).powi(2);
        if l2 == 0.0 {
            return (px - x1).hypot(py - y1);
        }
        let t = (((px - x1) * (x2 - x1) + (py - y1) * (y2 - y1)) / l2).clamp(0.0, 1.0);
        (px - (x1 + t * (x2 - x1))).hypot(py - (y1 + t * (y2 - y1)))
    };
    let mut inside = false;
    let mut min_dist = f64::INFINITY;
    let (mut px, mut py) = (poly[0].0 as f64, poly[0].1 as f64);
    let mut xinters = f64::NAN;
    for i in 1..=n {
        let (sx, sy) = (poly[i % n].0 as f64, poly[i % n].1 as f64);
        if py.min(sy) < y && y <= py.max(sy) && x <= px.max(sx) {
            if py != sy {
                xinters = (y - py) * (sx - px) / (sy - py) + px;
            }
            if px == sx || x <= xinters {
                inside = !inside;
            }
        }
        if measure {
            min_dist = min_dist.min(seg(x, y, px, py, sx, sy));
        }
        px = sx;
        py = sy;
    }
    for i in 0..n {
        let (sx, sy) = (poly[i].0 as f64, poly[i].1 as f64);
        let (ex, ey) = (poly[(i + 1) % n].0 as f64, poly[(i + 1) % n].1 as f64);
        if (sy == ey && sy == y && sx.min(ex) <= x && x <= sx.max(ex)) || (sx == ex && sx == x && sy.min(ey) <= y && y <= sy.max(ey)) {
            return 0.0;
        }
    }
    if measure {
        if inside { min_dist } else { -min_dist }
    } else if inside {
        1.0
    } else {
        -1.0
    }
}

fn in_box(b: &[i32; 4], l: &[i32; 4]) -> bool {
    let (cx, cy) = ((l[0] + l[2]).div_euclid(2), (l[1] + l[3]).div_euclid(2));
    b[0] <= cx && cx <= b[2] && b[1] <= cy && cy <= b[3]
}

fn conf3(c: f32) -> f64 {
    format!("{:.3}", c as f64).parse().unwrap()
}

fn line_of(d: &Det) -> Line {
    let b = d.bx;
    Line { x: b[0], y: b[1], w: b[2] - b[0], h: b[3] - b[1], class: d.class, conf: Some(conf3(d.conf)), cc: d.cc as f64, order: f64::NAN }
}

/// convert_to_xml_string3, as a tree of the elements that hold lines.
fn build(dets: &[Det]) -> Vec<El> {
    let by: Vec<Vec<&Det>> = (0..17).map(|c| dets.iter().filter(|d| d.class == c).collect()).collect();
    // textblock_to_rect: a block under 5 px both ways is skipped (and later indices then shift, as in Python)
    let polys: Vec<Poly> = by[TB]
        .iter()
        .filter(|d| !(d.bx[2] - d.bx[0] < 5 && d.bx[3] - d.bx[1] < 5))
        .map(|d| [(d.bx[0], d.bx[1]), (d.bx[0], d.bx[3]), (d.bx[2], d.bx[3]), (d.bx[2], d.bx[1])])
        .collect();
    // get_relationship_rect
    let mut tb: Vec<Option<Vec<(usize, usize)>>> = vec![Some(vec![]); polys.len()];
    let mut ad: Vec<Vec<(usize, usize)>> = vec![vec![]; by[AD].len()];
    let mut table: Vec<Vec<(usize, usize)>> = vec![vec![]; by[TABLE].len()];
    let mut indep = Vec::new();
    for c in (0..17).filter(|&c| is_line_class(c)) {
        for (j, l) in by[c].iter().enumerate() {
            if l.conf < 0.1 {
                continue;
            }
            let (cx, cy) = ((l.bx[0] + l.bx[2]).div_euclid(2), (l.bx[1] + l.bx[3]).div_euclid(2));
            if let Some(i) = polys.iter().position(|p| point_in_polygon((cx, cy), p, false) >= 0.0) {
                tb[i].as_mut().unwrap().push((c, j));
            } else if let Some(i) = by[AD].iter().position(|a| in_box(&a.bx, &l.bx)) {
                ad[i].push((c, j));
            } else if let Some(i) = by[TABLE].iter().position(|a| in_box(&a.bx, &l.bx)) {
                table[i].push((c, j));
            } else {
                indep.push((c, j));
            }
        }
    }
    // refine_tb_relationship: a block lying inside another (within 50 px) gives its lines to it
    for ci in 0..polys.len() {
        if tb[ci].is_none() {
            continue;
        }
        for pi in 0..polys.len() {
            if ci == pi || tb[pi].is_none() {
                continue;
            }
            if polys[ci].iter().all(|&p| point_in_polygon(p, &polys[pi], true) >= -50.0) {
                let child = tb[ci].take().unwrap();
                let dst = tb[pi].as_mut().unwrap();
                if child.is_empty() { dst.push((TB, ci)) } else { dst.extend(child) }
                break;
            }
        }
    }
    for t in tb.iter_mut().flatten() {
        if t.iter().all(|&(c, _)| c == TB) {
            t.clear();
        }
    }
    let poly_line = |i: usize, class: usize, conf: Option<f64>, cc: f64| -> Option<Line> {
        let p = &polys[i];
        let (x0, y0) = (p.iter().map(|q| q.0).min().unwrap(), p.iter().map(|q| q.1).min().unwrap());
        let (x1, y1) = (p.iter().map(|q| q.0).max().unwrap(), p.iter().map(|q| q.1).max().unwrap());
        (x1 - x0 >= 5 && y1 - y0 >= 5).then(|| Line { x: x0, y: y0, w: x1 - x0, h: y1 - y0, class, conf, cc, order: f64::NAN })
    };
    let entries = |list: &[(usize, usize)], tbclass: usize| -> Vec<El> {
        let mut out = Vec::new();
        for &(c, i) in list {
            let d = by[c][i];
            if d.conf < 0.1 {
                continue;
            }
            if c == TB {
                out.extend(poly_line(i, tbclass, Some(conf3(d.conf)), d.cc as f64).map(El::Line));
            } else {
                out.push(El::Line(line_of(d)));
            }
        }
        out
    };
    let mut page = Vec::new();
    for t in &table {
        page.push(El::Block(entries(t, TB)));
    }
    for a in &ad {
        page.push(El::Block(entries(a, TB)));
    }
    for (j, t) in tb.iter().enumerate() {
        let Some(t) = t else { continue };
        if t.is_empty() {
            page.push(El::Text(poly_line(j, 1, None, 100.0).map(El::Line).into_iter().collect()));
        } else {
            page.push(El::Text(entries(t, 1)));
        }
    }
    for &(c, j) in &indep {
        page.push(El::Line(line_of(by[c][j])));
    }
    for c in (7..16).filter(|&c| c != TABLE) {
        for d in &by[c] {
            if d.conf >= 0.1 {
                page.push(El::Block(vec![]));
            }
        }
    }
    page
}

fn lines_mut<'a>(els: &'a mut [El], out: &mut Vec<&'a mut Line>) {
    for e in els {
        match e {
            El::Line(l) => out.push(l),
            El::Text(c) | El::Block(c) => lines_mut(c, out),
            El::Wari { lines, .. } => lines_mut(lines, out),
        }
    }
}

fn lines_of(els: &[El], out: &mut Vec<Line>) {
    for e in els {
        match e {
            El::Line(l) => out.push(l.clone()),
            El::Text(c) | El::Block(c) => lines_of(c, out),
            El::Wari { lines, .. } => lines_of(lines, out),
        }
    }
}

// ---- block_xy_cut.solve -------------------------------------------------------------------------

struct Node {
    c: [i64; 4],
    children: Vec<Node>,
    line_idx: Vec<usize>,
    n: i64,
    nv: i64,
}

impl Node {
    fn new(c: [i64; 4]) -> Node {
        Node { c, children: vec![], line_idx: vec![], n: 0, nv: 0 }
    }
}

/// numpy's floor_divide on float64 (npy_divmod), which is not always floor(a / b)
fn np_floordiv(a: f64, b: f64) -> f64 {
    let m = a % b;
    let mut div = (a - m) / b;
    if m != 0.0 && ((b < 0.0) != (m < 0.0)) {
        div -= 1.0;
    }
    if div != 0.0 {
        let mut f = div.floor();
        if div - f > 0.5 {
            f += 1.0;
        }
        f
    } else {
        (0.0f64).copysign(a / b)
    }
}

fn min_span(hist: &[i64]) -> (i64, i64, f64) {
    if hist.len() == 1 {
        return (0, 1, hist[0] as f64);
    }
    let mn = *hist.iter().min().unwrap();
    let mx = *hist.iter().max().unwrap();
    let (mut best, mut bs, mut be) = (-1i64, 0, 0);
    let mut i = 0;
    while i < hist.len() {
        if hist[i] == mn {
            let s = i;
            while i < hist.len() && hist[i] == mn {
                i += 1;
            }
            if (i - s) as i64 > best {
                best = (i - s) as i64;
                bs = s;
                be = i;
            }
        } else {
            i += 1;
        }
    }
    (bs as i64, be as i64, if mx > 0 { -(mn as f64) / mx as f64 } else { 0.0 })
}

fn xy_cut(t: &[Vec<i32>], node: &mut Node) {
    let [x0, y0, x1, y1] = node.c;
    let xh: Vec<i64> = (x0..x1).map(|x| (y0..y1).map(|y| t[y as usize][x as usize] as i64).sum()).collect();
    let yh: Vec<i64> = (y0..y1).map(|y| (x0..x1).map(|x| t[y as usize][x as usize] as i64).sum()).collect();
    let (xb, xe, xv) = min_span(&xh);
    let (yb, ye, yv) = min_span(&yh);
    let (xb, xe, yb, ye) = (xb + x0, xe + x0, yb + y0, ye + y0);
    if (x0, x1, y0, y1) == (xb, xe, yb, ye) {
        return;
    }
    let along_x = if yv < xv {
        true
    } else if xv < yv {
        false
    } else {
        (xe - xb) >= (ye - yb)
    };
    let parts: [[i64; 4]; 3] = if along_x {
        [[x0, y0, xb, y1], [xb, y0, xe, y1], [xe, y0, x1, y1]]
    } else {
        [[x0, y0, x1, yb], [x0, yb, x1, ye], [x0, ye, x1, y1]]
    };
    for c in parts {
        if !(c[0] < c[2] && c[1] < c[3]) || c == node.c {
            continue;
        }
        let mut ch = Node::new(c);
        xy_cut(t, &mut ch);
        node.children.push(ch);
    }
}

fn leaves<'a>(n: &'a mut Node, out: &mut Vec<&'a mut Node>) {
    if n.children.is_empty() {
        out.push(n);
    } else {
        for c in n.children.iter_mut() {
            leaves(c, out);
        }
    }
}

fn sort_nodes(n: &mut Node, b: &[[i64; 4]]) -> (i64, i64) {
    if !n.line_idx.is_empty() {
        n.n = n.line_idx.len() as i64;
        n.nv = n.line_idx.iter().filter(|&&i| b[i][2] - b[i][0] < b[i][3] - b[i][1]).count() as i64;
        if n.n > 1 {
            // Python tests `node.is_vertical` without calling it: the bound method is always true, so the
            // lines of a leaf are always put right to left, then top to bottom
            n.line_idx.sort_by(|&i, &j| (-b[i][0], b[i][1]).cmp(&(-b[j][0], b[j][1])));
        }
    } else {
        for c in n.children.iter_mut() {
            let (a, v) = sort_nodes(c, b);
            n.n += a;
            n.nv += v;
        }
        let xsplit = n.children.iter().all(|c| (c.c[1], c.c[3]) == (n.c[1], n.c[3]));
        if xsplit && n.n < n.nv * 2 {
            n.children.reverse();
        }
    }
    (n.n, n.nv)
}

fn ranking(n: &Node, ranks: &mut [i64], mut r: i64) -> i64 {
    for &i in &n.line_idx {
        ranks[i] = r;
        r += 1;
    }
    for c in &n.children {
        r = ranking(c, ranks, r);
    }
    r
}

fn solve(boxes: &[[i64; 4]]) -> Vec<i64> {
    if boxes.is_empty() {
        return vec![];
    }
    let grid = 100.0 * (boxes.len() as f64).sqrt();
    let mut b: Vec<[i64; 4]> = boxes.iter().map(|&[x0, y0, x1, y1]| [x0, y0, x1.max(x0), y1.max(y0)]).collect();
    let xmin = b.iter().map(|v| v[0]).min().unwrap();
    let ymin = b.iter().map(|v| v[1]).min().unwrap();
    let wp = b.iter().map(|v| v[2]).max().unwrap() - xmin;
    let hp = b.iter().map(|v| v[3]).max().unwrap() - ymin;
    let xg = if wp < hp { grid } else { grid * (wp as f64 / hp as f64) };
    let yg = if hp < wp { grid } else { grid * (hp as f64 / wp as f64) };
    for v in b.iter_mut() {
        let f = |a: i64, m: i64, g: f64, p: i64| (np_floordiv((a - m) as f64 * g, p as f64) as i64).max(0);
        *v = [f(v[0], xmin, xg, wp), f(v[1], ymin, yg, hp), f(v[2], xmin, xg, wp), f(v[3], ymin, yg, hp)];
    }
    let (w, h) = (b.iter().map(|v| v[2]).max().unwrap() + 1, b.iter().map(|v| v[3]).max().unwrap() + 1);
    let mut t = vec![vec![0i32; w as usize]; h as usize];
    for v in &b {
        for row in t.iter_mut().take(v[3] as usize).skip(v[1] as usize) {
            for c in row.iter_mut().take(v[2] as usize).skip(v[0] as usize) {
                *c = 1;
            }
        }
    }
    let mut root = Node::new([0, 0, w, h]);
    xy_cut(&t, &mut root);
    if std::env::var_os("NDL_DEBUG").is_some() {
        for v in &b {
            eprintln!("norm {} {} {} {}", v[0], v[1], v[2], v[3]);
        }
        fn pr(n: &Node, d: usize) {
            if n.children.is_empty() {
                eprintln!("leaf {} {} {} {}", n.c[0], n.c[1], n.c[2], n.c[3]);
            }
            for c in &n.children {
                pr(c, d + 1);
            }
        }
        pr(&root, 0);
    }
    {
        let mut lv = Vec::new();
        leaves(&mut root, &mut lv);
        let lb: Vec<[i64; 4]> = lv.iter().map(|n| n.c).collect();
        for (i, bx) in b.iter().enumerate() {
            let mut best = (f64::NEG_INFINITY, usize::MAX);
            for (j, l) in lb.iter().enumerate() {
                let ix = (bx[2].min(l[2]) - bx[0].max(l[0]) + 1).max(0) * (bx[3].min(l[3]) - bx[1].max(l[1]) + 1).max(0);
                let a = (bx[2] - l[0] + 1) * (bx[3] - l[1] + 1);
                let c = (l[2] - bx[0] + 1) * (l[3] - bx[1] + 1);
                let iou = ix as f64 / (a + c - ix) as f64;
                let v = if iou.is_nan() { f64::NEG_INFINITY } else { iou };
                if best.1 == usize::MAX || v > best.0 {
                    best = (v, j);
                }
            }
            if std::env::var_os("NDL_DEBUG").is_some() {
                eprintln!("assign {} {}", i, best.1);
            }
            lv[best.1].line_idx.push(i);
        }
    }
    sort_nodes(&mut root, &b);
    let mut ranks = vec![-1i64; b.len()];
    ranking(&root, &mut ranks, 0);
    ranks
}

// ---- reorder.sort_lines -------------------------------------------------------------------------

fn geom(e: &El) -> Option<(f64, f64, f64, f64, f64, f64)> {
    // x, y, w, h, conf (-1 when absent), order
    match e {
        El::Line(l) => Some((l.x as f64, l.y as f64, l.w as f64, l.h as f64, l.conf.unwrap_or(-1.0), l.order)),
        El::Wari { x, y, w, h, order, .. } => Some((*x as f64, *y as f64, *w as f64, *h as f64, -1.0, *order)),
        _ => None,
    }
}

fn remove_dup(items: Vec<El>) -> Vec<El> {
    let mut out: Vec<El> = Vec::new();
    let mut comp: Vec<[f64; 5]> = Vec::new();
    for e in items {
        let Some((x, y, w, h, conf, _)) = geom(&e) else {
            out.push(e);
            continue;
        };
        let cur = [x, y, x + w, y + h, conf];
        let mut dup = 0;
        if out.last().is_some_and(|l| geom(l).is_some()) {
            let a = comp.last().unwrap();
            let aa = (a[2] - a[0]) * (a[3] - a[1]);
            let ba = (cur[2] - cur[0]) * (cur[3] - cur[1]);
            let iw = (a[2].min(cur[2]) - a[0].max(cur[0])).max(0.0);
            let ih = (a[3].min(cur[3]) - a[1].max(cur[1])).max(0.0);
            let m = aa.min(ba);
            if m > 0.0 && iw * ih / m > 0.8 {
                dup = if a[4] >= cur[4] { 1 } else { 2 };
            }
        }
        match dup {
            0 => {
                out.push(e);
                comp.push(cur);
            }
            1 => {}
            _ => {
                out.pop();
                comp.pop();
                out.push(e);
                comp.push(cur);
            }
        }
    }
    out
}

/// CPython 3.12 list.sort for lists under 64 items (count_run, then binary insertion), which decides
/// the result when the comparison is not transitive, as cmp_v / cmp_h are.
fn py_sort<T>(v: &mut Vec<T>, lt: impl Fn(&T, &T) -> bool) {
    let n = v.len();
    if n < 2 {
        return;
    }
    if n >= 64 {
        v.sort_by(|a, b| if lt(a, b) { Ordering::Less } else if lt(b, a) { Ordering::Greater } else { Ordering::Equal });
        return;
    }
    let mut run = 2;
    if lt(&v[1], &v[0]) {
        while run < n && lt(&v[run], &v[run - 1]) {
            run += 1;
        }
        v[..run].reverse();
    } else {
        while run < n && !lt(&v[run], &v[run - 1]) {
            run += 1;
        }
    }
    for start in run..n {
        let (mut l, mut r) = (0, start);
        while l < r {
            let p = l + ((r - l) >> 1);
            if lt(&v[start], &v[p]) { r = p } else { l = p + 1 }
        }
        let x = v.remove(start);
        v.insert(l, x);
    }
}

fn median_f(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
}

/// sort_lines_local: LINE (and WARICHUBLOCK) children by coordinates; returns the median ORDER.
fn sort_local(children: Vec<El>) -> (Vec<El>, f64) {
    let (mut lines, rest): (Vec<El>, Vec<El>) = children.into_iter().partition(|e| geom(e).is_some());
    if lines.is_empty() {
        return (rest, -1.0);
    }
    let g: Vec<_> = lines.iter().map(|e| geom(e).unwrap()).collect();
    let nv = g.iter().filter(|q| q.2 < q.3).count();
    let vert = lines.len() < nv * 2;
    let mut spans: Vec<f64> = g.iter().map(|q| if vert { q.2 } else { q.3 }).collect();
    let margin = median_f(&mut spans) * 0.3;
    let mut keyed: Vec<(f64, f64, El)> = lines.drain(..).zip(&g).map(|(e, q)| (q.0 + q.2 / 2.0, q.1 + q.3 / 2.0, e)).collect();
    let cmp = |a: &(f64, f64, El), b: &(f64, f64, El)| -> f64 {
        let (x0, y0, x1, y1) = (a.0, a.1, b.0, b.1);
        if vert {
            if margin < x1 - x0 { 1.0 } else if margin < x0 - x1 { -1.0 } else { y0 - y1 }
        } else if margin < y0 - y1 {
            1.0
        } else if margin < y1 - y0 {
            -1.0
        } else {
            x0 - x1
        }
    };
    py_sort(&mut keyed, |a, b| cmp(a, b) < 0.0);
    let mut orders: Vec<f64> = g.iter().map(|q| q.5).filter(|o| !o.is_nan()).collect();
    orders.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let med = if orders.is_empty() { f64::NAN } else { orders[orders.len() / 2] };
    let mut out = remove_dup(keyed.into_iter().map(|k| k.2).collect());
    out.extend(rest);
    (out, med)
}

fn traverse_sort(children: Vec<El>) -> Vec<El> {
    let mut tobe: Vec<(f64, El)> = Vec::new();
    let mut unsorted = Vec::new();
    for e in children {
        match e {
            El::Text(c) => {
                let c = c
                    .into_iter()
                    .map(|x| match x {
                        El::Wari { x, y, w, h, order, lines } => El::Wari { x, y, w, h, order, lines: sort_local(lines).0 },
                        o => o,
                    })
                    .collect();
                let (c, med) = sort_local(c);
                tobe.push((med, El::Text(c)));
            }
            El::Line(l) => tobe.push((l.order, El::Line(l))),
            El::Wari { x, y, w, h, order: _, lines } => {
                let (lines, med) = sort_local(lines);
                tobe.push((med, El::Wari { x, y, w, h, order: med, lines }));
            }
            El::Block(c) => unsorted.push(El::Block(traverse_sort(c))),
        }
    }
    tobe.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal));
    let mut out = remove_dup(tobe.into_iter().map(|t| t.1).collect());
    out.extend(unsorted);
    out
}

// ---- warichu_block.GroupWarichu ----------------------------------------------------------------

/// Group 割注 lines whose boxes, widened by a tenth of their thickness, meet the first of the group.
fn group_warichu(page: &mut Vec<El>) {
    // find the 割注 lines in document order, with the path to their parent
    fn find(els: &[El], path: &mut Vec<usize>, out: &mut Vec<(Vec<usize>, usize, Line)>, parent_text: bool) {
        for (i, e) in els.iter().enumerate() {
            match e {
                El::Line(l) if l.class == NOTE => out.push((path.clone(), i, l.clone())),
                El::Text(c) | El::Block(c) => {
                    path.push(i);
                    find(c, path, out, matches!(e, El::Text(_)));
                    path.pop();
                }
                _ => {}
            }
        }
        let _ = parent_text;
    }
    let mut found = Vec::new();
    find(page, &mut vec![], &mut found, false);
    if found.is_empty() {
        return;
    }
    let dil: Vec<[f64; 4]> = found
        .iter()
        .map(|(_, _, l)| {
            let (x0, y0, x1, y1) = (l.x as f64, l.y as f64, (l.x + l.w) as f64, (l.y + l.h) as f64);
            if l.w < l.h {
                let s = l.w as f64 * 0.1;
                [x0 - s / 2.0, y0, x1 + s / 2.0, y1]
            } else {
                let s = l.h as f64 * 0.1;
                [x0, y0 - s / 2.0, x1, y1 + s / 2.0]
            }
        })
        .collect();
    let i1 = |a0: f64, a1: f64, b0: f64, b1: f64| {
        if b1 < a0 { 0.0 } else if b0 < a0 { b1 - a0 } else if b1 < a1 { b1 - b0 } else if b0 < a1 { a1 - b0 } else { 0.0 }
    };
    let mut grouped = vec![false; found.len()];
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for a in 0..found.len() {
        if grouped[a] {
            continue;
        }
        grouped[a] = true;
        let mut g = vec![a];
        for b in 0..found.len() {
            if grouped[b] {
                continue;
            }
            let (p, q) = (dil[a], dil[b]);
            if i1(p[0], p[2], q[0], q[2]) * i1(p[1], p[3], q[1], q[3]) > 0.0 {
                g.push(b);
                grouped[b] = true;
            }
        }
        groups.push(g);
    }
    // Build the blocks, then rebuild the tree: each block goes right before its anchor line, and the
    // grouped lines leave their places. Lines are identified by (path, index) in the original tree.
    let at = |path: &[usize], els: &Vec<El>| -> bool {
        let mut cur = els;
        for &p in path {
            match &cur[p] {
                El::Text(c) | El::Block(c) => cur = c,
                _ => unreachable!(),
            }
        }
        true
    };
    let _ = at;
    let mut anchors: Vec<((Vec<usize>, usize), El)> = Vec::new();
    let mut removed: Vec<(Vec<usize>, usize)> = Vec::new();
    for g in &groups {
        let ls: Vec<&Line> = g.iter().map(|&k| &found[k].2).collect();
        let x0 = ls.iter().map(|l| l.x).min().unwrap();
        let y0 = ls.iter().map(|l| l.y).min().unwrap();
        let x1 = ls.iter().map(|l| l.x + l.w).max().unwrap();
        let y1 = ls.iter().map(|l| l.y + l.h).max().unwrap();
        let mut os: Vec<f64> = ls.iter().map(|l| l.order).collect();
        let order = median_f(&mut os);
        // the parent: the first member whose parent is a TEXTBLOCK, else the first member's
        let in_text = |k: usize| -> bool {
            let path = &found[k].0;
            if path.is_empty() {
                return false;
            }
            let mut cur: &Vec<El> = page;
            for &p in &path[..path.len() - 1] {
                match &cur[p] {
                    El::Text(c) | El::Block(c) => cur = c,
                    _ => unreachable!(),
                }
            }
            matches!(cur[*path.last().unwrap()], El::Text(_))
        };
        let anchor = g.iter().copied().find(|&k| in_text(k)).unwrap_or(g[0]);
        let block = El::Wari { x: x0, y: y0, w: x1 - x0, h: y1 - y0, order, lines: g.iter().map(|&k| El::Line(found[k].2.clone())).collect() };
        anchors.push(((found[anchor].0.clone(), found[anchor].1), block));
        for &k in g {
            removed.push((found[k].0.clone(), found[k].1));
        }
    }
    fn rebuild(els: Vec<El>, path: &mut Vec<usize>, anchors: &mut Vec<((Vec<usize>, usize), El)>, removed: &[(Vec<usize>, usize)]) -> Vec<El> {
        let mut out = Vec::new();
        for (i, e) in els.into_iter().enumerate() {
            let key = (path.clone(), i);
            while let Some(pos) = anchors.iter().position(|(k, _)| *k == key) {
                out.push(anchors.remove(pos).1);
            }
            if removed.contains(&key) {
                continue;
            }
            match e {
                El::Text(c) => {
                    path.push(i);
                    out.push(El::Text(rebuild(c, path, anchors, removed)));
                    path.pop();
                }
                El::Block(c) => {
                    path.push(i);
                    out.push(El::Block(rebuild(c, path, anchors, removed)));
                    path.pop();
                }
                o => out.push(o),
            }
        }
        out
    }
    let old = std::mem::take(page);
    *page = rebuild(old, &mut vec![], &mut anchors, &removed);
}

fn ungroup(els: Vec<El>) -> Vec<El> {
    let mut out = Vec::new();
    for e in els {
        match e {
            El::Wari { lines, .. } => out.extend(ungroup(lines)),
            El::Text(c) => out.push(El::Text(ungroup(c))),
            El::Block(c) => out.push(El::Block(ungroup(c))),
            o => out.push(o),
        }
    }
    out
}

// ---- smooth_order ------------------------------------------------------------------------------

fn smooth(els: Vec<El>, diam: f64) -> Vec<El> {
    let mut tobe: Vec<(f64, (f64, f64), (f64, f64), El)> = Vec::new();
    let mut unsorted = Vec::new();
    let mut texts_without_lines = 0;
    for e in els {
        match e {
            El::Text(c) => {
                let ls: Vec<&Line> = c.iter().filter_map(|x| if let El::Line(l) = x { Some(l) } else { None }).collect();
                if ls.is_empty() {
                    texts_without_lines += 1;
                    unsorted.push(El::Text(c)); // kept only when the list is not rebuilt
                    continue;
                }
                let last = ls[ls.len() - 1];
                // beg_pos is never fixed at the first line in the Python: both come from the last one
                let beg = (last.x as f64 + last.w as f64 / 2.0, last.y as f64);
                let end = (last.x as f64 + last.w as f64 / 2.0, (last.y + last.h) as f64);
                let order = ls[ls.len() / 2].order;
                tobe.push((order, beg, end, El::Text(c)));
            }
            El::Line(l) => {
                let beg = (l.x as f64 + l.w as f64 / 2.0, l.y as f64);
                let end = (l.x as f64 + l.w as f64 / 2.0, (l.y + l.h) as f64);
                tobe.push((l.order, beg, end, El::Line(l)));
            }
            El::Block(c) => unsorted.push(El::Block(smooth(c, diam))),
            o => unsorted.push(o),
        }
    }
    let num = tobe.len();
    if num == 0 {
        return tobe.into_iter().map(|t| t.3).chain(unsorted).collect();
    }
    let orders: Vec<f64> = tobe.iter().map(|t| t.0).collect();
    let range = orders.iter().cloned().fold(f64::MIN, f64::max) - orders.iter().cloned().fold(f64::MAX, f64::min);
    let weight = |i: usize, j: usize| {
        let (oi, _, end, _) = &tobe[i];
        let (oj, beg, _, _) = &tobe[j];
        let od = (oi - oj).abs() / range;
        ((beg.0 - end.0).powi(2) + (beg.1 - end.1).powi(2)).sqrt() / diam + od
    };
    // successors in networkx insertion order: step 1 edges, then step 2 (when fewer than 20)
    let max_step = if num < 20 { 3 } else { 2 };
    let mut succ: Vec<Vec<(usize, f64)>> = vec![vec![]; num];
    for step in 1..max_step {
        for i in 0..num.saturating_sub(step) {
            succ[i].push((i + step, weight(i, i + step)));
            succ[i + step].push((i, weight(i + step, i)));
        }
    }
    // nx.all_simple_paths(0 -> num-1) in DFS order; the first path of least weight that visits all nodes
    let mut best: Option<(f64, Vec<usize>)> = None;
    let target = num - 1;
    if target == 0 {
        best = Some((0.0, vec![0]));
    } else {
        let mut path = vec![0usize];
        let mut on = vec![false; num];
        on[0] = true;
        let mut stack: Vec<usize> = vec![0]; // next successor index to try for each node on the path
        while let Some(top) = stack.last_mut() {
            let u = *path.last().unwrap();
            let mut next = None;
            while *top < succ[u].len() {
                let v = succ[u][*top].0;
                *top += 1;
                if !on[v] {
                    next = Some(v);
                    break;
                }
            }
            let Some(v) = next else {
                stack.pop();
                on[path.pop().unwrap()] = false;
                continue;
            };
            if v == target {
                if path.len() + 1 == num {
                    let mut p = path.clone();
                    p.push(v);
                    let w: f64 = p.windows(2).map(|e| succ[e[0]].iter().find(|s| s.0 == e[1]).unwrap().1).fold(0.0, |a, b| a + b);
                    if best.as_ref().is_none_or(|b| w < b.0) && w < 99999.0 {
                        best = Some((w, p));
                    }
                }
                continue;
            }
            path.push(v);
            on[v] = true;
            stack.push(0);
        }
    }
    match best {
        Some((_, p)) => {
            let _ = texts_without_lines;
            // the rebuilt list: the path, then the unsorted ones (text blocks without lines are lost)
            let mut slots: Vec<Option<El>> = tobe.into_iter().map(|t| Some(t.3)).collect();
            let mut out: Vec<El> = p.iter().map(|&i| slots[i].take().unwrap()).collect();
            out.extend(unsorted.into_iter().filter(|e| !matches!(e, El::Text(_))));
            out
        }
        None => tobe.into_iter().map(|t| t.3).chain(unsorted).collect(),
    }
}

/// The lines of a page, in NDLOCR-Lite's reading order.
pub fn lines_in_order(dets: &[Det], page_w: u32, page_h: u32) -> Vec<Line> {
    let mut page = build(dets);
    {
        let mut ls = Vec::new();
        lines_mut(&mut page, &mut ls);
        if std::env::var_os("NDL_DEBUG").is_some() {
            for l in &ls {
                eprintln!("pre {} {} {} {}", l.x, l.y, l.w, l.h);
            }
        }
        let boxes: Vec<[i64; 4]> = ls.iter().map(|l| [l.x as i64, l.y as i64, (l.x + l.w) as i64, (l.y + l.h) as i64]).collect();
        for (l, r) in ls.iter_mut().zip(solve(&boxes)) {
            l.order = r as f64;
        }
    }
    group_warichu(&mut page);
    let page = ungroup(traverse_sort(page));
    let diam = ((page_w as f64).powi(2) + (page_h as f64).powi(2)).sqrt();
    let page = smooth(page, diam);
    let mut out = Vec::new();
    lines_of(&page, &mut out);
    out
}
