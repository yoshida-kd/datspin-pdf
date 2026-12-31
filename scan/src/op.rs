//! One operation on a picture from a file, for tools/compare.py: scan-op NAME IN OUT W H C [NUMBERS]. Raw bytes in and out.
use datspin_scan::{book, dewarp, geometry, gutter, illum::*, img::*, layout, margins, metrics, nlm, rows, sv600, tidy};
fn spine(n: usize) -> Spine { match n { 1 => Spine::Left, 2 => Spine::Right, _ => Spine::None } }
fn list(v: Vec<f64>) -> Vec<u8> { v.iter().flat_map(|v| v.to_le_bytes()).collect() }
fn side(n: usize) -> layout::Side { match n { 0 => layout::Side::L, 1 => layout::Side::R, _ => layout::Side::S } }
fn text(v: [f64; 4]) -> Option<[i64; 4]> { (v[0] >= 0.).then(|| v.map(|v| v as i64)) }
fn choice(n: usize) -> layout::Choice { match n { 1 => layout::Choice::On, 2 => layout::Choice::Off, _ => layout::Choice::Auto } }
/// A book as numbers, for the plan: see plan() in compare.py.
fn planned(v: &[f64]) -> Vec<f64> {
    let mut at = v.iter().copied();
    let mut n = || at.next().expect("a number");
    let size = [None, Some("a5"), Some("b5"), Some("a4"), Some("letter")][n() as usize];
    let (dpi_most, from_right, scans) = (n(), n() > 0., n() as usize);
    let mut dpis = vec![];
    let l: Vec<layout::Scan> = (0..scans).map(|_| {
        dpis.push(n());
        let (w, h, split, overhead, parts) = (n() as usize, n() as usize, n(), n() > 0., n() as usize);
        layout::Scan { w, h, spread: split >= 0., split: (split >= 0.).then(|| gutter::Split { x: split as usize, fold: 0, band: None, shadow: 0 }), overhead, parts: (0..parts).map(|_| {
            let side = side(n() as usize);
            let mut four = || [n(), n(), n(), n()];
            let (paper, t, ink) = (four().map(|v| v as i64), text(four()), text(four()));
            let (marks, flat, hand) = (n() as usize, (n() as i64, n() as i64), Some(n()).filter(|v| *v >= 0.));
            layout::Part { side, paper, text: t, ink, marks, flat, hand, sheet: overhead.then(Default::default), ..Default::default() }
        }).collect() }
    }).collect();
    let (p, b) = layout::plan(&l, &dpis, &layout::Want { size, dpi_most, from_right });
    let mut o = vec![b.mm.0, b.mm.1, b.dpi, b.scale, b.odd_splits.len() as f64, b.hands.len() as f64];
    o.extend(b.odd_splits.iter().chain(&b.hands).map(|v| *v as f64));
    for p in p { o.extend([p.scan as f64, p.part as f64, p.scale, p.at.0 as f64, p.at.1 as f64, p.canvas.0 as f64, p.canvas.1 as f64, p.paper.0, p.paper.1]); }
    o
}
/// Scans as raw files: a list of lines "path w h c, page's width and height in points, turned, black and white only".
struct Raw { papers: Vec<book::Paper>, files: Vec<(String, usize, usize, usize, bool)> }
impl book::Source for Raw {
    fn papers(&self) -> &[book::Paper] { &self.papers }
    fn picture(&self, i: usize) -> Result<Grey, String> { let f = &self.files[i]; Ok(layout::orient(Grey::of(f.1, f.2, f.3, std::fs::read(&f.0).map_err(|e| e.to_string())?), self.papers[i].turned)) }
    fn bits(&self, i: usize) -> bool { self.files[i].4 }
}
/// scan-op make LIST OUT.pdf [fast] [right] [workers]
fn whole(a: &[String]) {
    let n = |i: usize| a.get(i).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
    let mut s = Raw { papers: vec![], files: vec![] };
    for l in std::fs::read_to_string(&a[2]).expect("the list").lines() {
        let f: Vec<&str> = l.split('\t').collect();
        let v = |i: usize| f[i].parse::<f64>().expect("a number");
        s.files.push((f[0].into(), v(1) as usize, v(2) as usize, v(3) as usize, v(7) > 0.));
        s.papers.push(book::Paper { w: v(4), h: v(5), turned: v(6) as i32 });
    }
    let o = book::Options { fast: n(4) > 0, want: layout::Want { from_right: n(5) > 0, ..Default::default() }, workers: n(6), ..Default::default() };
    let t = std::time::Instant::now();
    let to = std::io::BufWriter::new(std::fs::File::create(&a[3]).expect("the result"));
    let (_, n, b) = book::make(&s, to, &o, |s, i, _| { if i == 1 { eprintln!("{s:?} {:.1}", t.elapsed().as_secs_f64()); } true }).expect("a book");
    println!("{:.1} s, {n} pages, {b:?}", t.elapsed().as_secs_f64());
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a[1] == "make" { return whole(&a); }
    let n = |i: usize| a.get(i).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.);
    let u = |i: usize| n(i) as usize;
    let g = Grey::of(u(4), u(5), u(6), std::fs::read(&a[2]).expect("the picture"));
    let glyph = |i: usize| Some(n(i)).filter(|v| *v > 0.);
    let real = |r: Real| r.px.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let t = std::time::Instant::now();
    let o = match &a[1][..] {
        "dilate" => dilate(&g, u(7), u(8)).px,
        "close" => close(&g, u(7), u(8)).px,
        "blackhat" => blackhat(&g, u(7), u(8)).px,
        "blur" => blur(&g, n(7), n(8)).px,
        "blur_real" => real(blur_real(&g.map(f32::from), n(7))),
        "shrink" => shrink(&g, u(7), u(8)).px,
        "stretch" => stretch(&g, u(7), u(8)).px,
        "grey" => grey(&g).px,
        "sift" => sift(&g.map(|v| u8::from(v < 128)), |b| b.area >= u(7) && b.w > u(8)).px,
        "nlm" => nlm::smooth(&g, n(7), u(8), u(9)).px,
        "background" => background(&g, glyph(7), n(8) > 0.).px,
        "paper_bg" => paper_bg(&g, glyph(7)).px,
        "flatten" => flatten(&g, glyph(7), n(8) > 0.).px,
        "normalise" => real(normalise(&g, &paper_bg(&g, None))),
        "view" => view(&g, glyph(7)).px,
        "clean" => clean(&g, 12., glyph(7), n(8) > 0., n(9) > 0.).px,
        "glyph_area" => glyph_area(&g, &g, 6).px,
        "page_box" => { let b = page_box(&g, spine(u(7)), 0.03); [b.0, b.1, b.2, b.3].iter().flat_map(|v| (*v as i32).to_le_bytes()).collect() }
        "has_colour" => vec![has_colour(&g).into(), is_grey(&g).into()],
        "open" => open(&g, u(7), u(8)).px,
        "mean" => real(mean(&g.map(|v| u8::from(v < 128)), u(7))),
        "straighten" => geometry::straighten(&g, n(7), n(8)).0.px,
        "split" => { let s = gutter::find_split(&g); let b = s.band.map_or((-1., -1.), |b| (b.0 as f64, b.1 as f64)); list(vec![s.x as f64, s.fold as f64, b.0, b.1, s.shadow as f64]) }
        "crossing" => list(vec![gutter::crossing(&g, n(7))]),
        "skew" => list(vec![geometry::estimate_skew(&g)]),
        "lean" => { let (b, l) = geometry::vertical_lean(&g); list(std::iter::once(b.unwrap_or(-9.)).chain(l.iter().flat_map(|r| [r.lean, r.long as f64, r.at[0] as f64, r.at[1] as f64, r.at[2] as f64, r.at[3] as f64])).collect()) }
        "char_height" => list(vec![metrics::char_height(&ink(&g), None)]),
        "edge_cut" => list(vec![metrics::edge_cut(&g, spine(u(7)))]),
        "shadow" => { let s = metrics::shadow(&g, spine(u(7))); list(vec![s.0, s.1]) }
        "curvature" => list(vec![metrics::curvature(&g)]),
        "columns" => { let m = ink(&g); list(metrics::column_index(&m, metrics::char_height(&m, None)).into_iter().map(f64::from).collect()) }
        "lines" => {
            let m = ink(&g);
            let b = metrics::blobs(&m);
            let ch = metrics::char_height(&m, Some(&b));
            let q = metrics::column_index(&m, ch);
            let l = metrics::text_lines(&b, m.w, ch, &metrics::Look { spine: spine(u(7)), near: 0.2 * m.w as f64, gap: 2.5, columns: Some(&q) });
            list(l.iter().flat_map(|l| std::iter::once(l.len() as f64).chain(l.iter().flat_map(|g| [g.x, g.y, g.w, g.h, f64::from(u8::from(g.ruby))]))).collect())
        }
        "dewarp" | "dewarped" => {
            let how = dewarp::How { method: match u(8) { 1 => dewarp::Method::Shade, 2 => dewarp::Method::Both, _ => dewarp::Method::Glyphs }, k_min: n(9), ..Default::default() };
            let (m, i) = dewarp::measure(&g, spine(u(7)), &how);
            match m {
                None if a[1] == "dewarped" => g.px.clone(),
                Some(m) if a[1] == "dewarped" => dewarp::apply(&g, &m, (i.width_out, g.h), 1.).px,
                _ => list([i.char_px, i.lines as f64, i.stretch_max, i.dy_max, i.dy_measured, f64::from(u8::from(i.faint)), i.k, i.width_out as f64].into_iter().chain(m.iter().flat_map(|m| m.x.row(0).iter().chain(&m.y.px).map(|v| f64::from(*v)))).collect()),
            }
        }
        "text_box" => { let (b, k) = margins::text_box(&g, spine(u(7))); list(b.unwrap_or([-1; 4]).iter().map(|v| *v as f64).chain([k as f64]).collect()) }
        "page_number" => { let p = margins::page_number(&g).unwrap_or((-1., -1.)); list(vec![p.0, p.1]) }
        "view_colour" => view_colour(&g, n(7) > 0.).px,
        "nlm_colour" => nlm::smooth_colour(&g, 12., 5, 7).px,
        "is_overhead" => vec![sv600::is_overhead(&grey(&g)).into()],
        "page_rows" => { let (ch, l) = rows::page_rows(&g); list(std::iter::once(ch).chain(l.iter().flat_map(|r| std::iter::once(f64::from(r.column)).chain(r.at).chain([r.glyphs.len() as f64]).chain(r.glyphs.iter().map(|g| (r.base[0] * g[0] + r.base[1]) * g[0] + r.base[2])).chain(r.glyphs.iter().flatten().copied()))).collect()) }
        "sheets" | "rectify" | "hand" | "overhead" => {
            let l = sv600::sheets(&g);
            let p = |i: usize| &l.as_ref().expect("two pages")[i];
            match &a[1][..] {
                "sheets" => list(l.iter().flatten().flat_map(|p| [p.a as f64, p.b as f64, p.h as f64].into_iter().chain((p.a..p.b).flat_map(|x| [p.top.at(x as f64), p.bottom.at(x as f64)])).chain(p.cut_top.iter().chain(&p.cut_bottom).copied()).chain(p.crease.map_or([-1.; 2], |c| [c.0, c.1])).collect::<Vec<_>>()).collect()),
                "rectify" => sv600::rectify(&g, p(u(7)), 1.).px,
                "hand" => sv600::hand(&sv600::rectify(&g, p(u(7)), 1.), 1.).map_or(vec![], |h| h.0.px),
                _ => {
                    let s = layout::analyse_overhead(&g, layout::Choice::Auto).expect("two pages");
                    let i = |v: i64| v as f64;
                    list(s.parts.iter().flat_map(|p| {
                        let c = p.curl.as_ref().map_or([-1.; 5], |c| [c.dy, c.stretch, c.size.0 as f64, c.size.1 as f64, f64::from(u8::from(c.vertical))]);
                        let f = p.sheet.as_ref().and_then(|s| s.press.as_ref());
                        [p.angle, p.shear].into_iter().chain(p.paper.map(i)).chain(p.text.unwrap_or([-1; 4]).map(i)).chain([p.marks as f64, i(p.flat.0), i(p.flat.1)]).chain(c).chain([p.hand.unwrap_or(-1.)]).chain(f.iter().flat_map(|f| [f.step as f64, f.x0 as f64].into_iter().chain(f.dy.px.iter().map(|v| f64::from(*v))))).collect::<Vec<_>>()
                    }).collect())
                }
            }
        }
        "near" => near(&g, u(7), u(8)).px,
        "enlarge" => enlarge(&g, u(7), u(8)).px,
        "plan" => list(planned(&g.px.chunks_exact(8).map(|b| f64::from_le_bytes(b.try_into().unwrap())).collect::<Vec<_>>())),
        "analyse" | "cut" | "book" => {
            let grey = if g.c == 1 { g.clone() } else { grey(&g) };
            let ask = layout::Ask { split: choice(u(7)), spreads: n(8) == 0., dewarp: choice(u(9)), side: Some(u(10)).filter(|s| *s > 0).map(|s| side(s - 1)), ..Default::default() };
            let s = layout::analyse(&grey, &ask);
            match &a[1][..] {
                "cut" => layout::cut(&g, &s.parts[u(11)], 1.).px,
                // the whole way of one page, the scan being all there is of the book
                "book" => {
                    let (l, _) = layout::plan(std::slice::from_ref(&s), &[n(12)], &layout::Want::default());
                    let (at, p) = (&l[u(11)], &s.parts[l[u(11)].part]);
                    layout::put(tidy::tidy(view(&clean(&layout::cut(&grey, p, 1.), 12., None, true, n(13) > 0.), None), p.side, p.text), at, 1.).px
                }
                _ => list([s.w as f64, s.h as f64, s.split.map_or(-1., |q| q.x as f64)].into_iter().chain(s.parts.iter().flat_map(|p| {
                    let c = p.curl.as_ref().map_or([-1.; 5], |c| [c.dy, c.stretch, c.size.0 as f64, c.size.1 as f64, f64::from(u8::from(c.vertical))]);
                    let i = |v: i64| v as f64;
                    [p.side as usize as f64, p.x0 as f64, p.x1 as f64, p.angle, p.shear].into_iter().chain(p.paper.map(i)).chain(p.text.unwrap_or([-1; 4]).map(i)).chain([p.marks as f64, i(p.flat.0), i(p.flat.1)]).chain(c).collect::<Vec<_>>()
                })).collect()),
            }
        }
        "clear_ground" => tidy::clear_ground(&g).unwrap_or(g.clone()).px,
        "clear_outer" => tidy::clear_outer(&g, side(u(7)), text([n(8), n(9), n(10), n(11)])).unwrap_or(g.clone()).px,
        "clear_spine" => tidy::clear_spine(&g, side(u(7)), text([n(8), n(9), n(10), n(11)])).unwrap_or(g.clone()).px,
        "clear_edges" => tidy::clear_edges(&g, side(u(7)), text([n(8), n(9), n(10), n(11)])).unwrap_or(g.clone()).px,
        "edge_lines" => tidy::edge_lines(&g, side(u(7)), text([n(8), n(9), n(10), n(11)])).map_or(vec![0; g.w * g.h], |m| m.px),
        "ink_box" => list(tidy::ink_box(&g, side(u(7)), text([n(8), n(9), n(10), n(11)])).unwrap_or([-1; 4]).iter().map(|v| *v as f64).collect()),
        "tabs" => list(tidy::tabs(&g.map(|v| u8::from(v < 230)), n(7), None).iter().flatten().map(|v| *v as f64).collect()),
        "put" => layout::put(g.clone(), &layout::Place { scan: 0, part: 0, side: layout::Side::S, scale: n(7), at: (n(8) as i64, n(9) as i64), canvas: (u(10), u(11)), paper: (0., 0.) }, 1.).px,
        x => panic!("no such operation: {x}"),
    };
    println!("{:.3}", t.elapsed().as_secs_f64());
    std::fs::write(&a[3], o).expect("the result");
}
