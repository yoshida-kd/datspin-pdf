//! Pages that are pictures already (names ending in _L and _R: left and right pages): each cleaned and put on the paper of the book,
//! with a table that says where each place of the scan went; and the rows of print of such pages, told on both. For those who keep
//! their pages as pictures. (Refolio's `layout` and rows.py; the table and the JSON are the same.)
use crate::pdf::unpacked;
use crate::quoted;
use datspin_scan::book::{in_order, lit, photo, plain, Shed};
use datspin_scan::geometry::{at, Point};
use datspin_scan::illum::has_colour;
use datspin_scan::img::{back, grey, Affine, Grey};
use datspin_scan::layout::{analyse, cut, nearest_affine, page_grid, page_map, plan, put, Ask, Book, Choice, Side, Want, GRID};
use datspin_scan::rows::page_rows;
use datspin_scan::sr::{read_png, write_png};
use datspin_scan::tidy::{clear_edges, clear_ground, clear_outer, clear_spine, ink_box};
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

type Res<T> = Result<T, String>;
fn err(e: impl std::fmt::Display) -> String { e.to_string() }
fn of<T>(p: &Path, r: Result<T, impl std::fmt::Display>) -> Res<T> { r.map_err(|e| format!("{}: {e}", p.display())) }

/// Grey, or blue, green, red.
pub fn read(p: &Path) -> Res<Grey> {
    let mut head = [0; 3];
    of(p, std::fs::File::open(p).and_then(|mut f| f.read_exact(&mut head)))?;
    match head { [0xff, 0xd8, _] => of(p, unpacked(&of(p, std::fs::read(p))?)), [0x89, b'P', b'N'] => read_png(p), _ => Err(format!("{}: neither JPEG nor PNG", p.display())) }
}
fn write_jpeg(p: &Path, g: &Grey, quality: u8) -> Res<()> {
    let side = |n: usize| u16::try_from(n).map_err(err);
    let mut b = vec![];
    of(p, jpeg_encoder::Encoder::new(&mut b, quality).encode(&g.px, side(g.w)?, side(g.h)?, if g.c == 1 { jpeg_encoder::ColorType::Luma } else { jpeg_encoder::ColorType::Bgr }))?;
    of(p, std::fs::write(p, b))
}
/// Dots an inch, as a JPEG (JFIF) or a PNG says it.
fn dpi(p: &Path) -> Option<f64> {
    let mut b = vec![];
    std::fs::File::open(p).ok()?.take(1 << 16).read_to_end(&mut b).ok()?;
    let (two, four) = (|i: usize| Some(f64::from(u16::from_be_bytes(b.get(i..i + 2)?.try_into().ok()?))), |i: usize| Some(f64::from(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?))));
    if b.starts_with(&[0xff, 0xd8, 0xff, 0xe0]) && b.get(6..11)? == b"JFIF\0" { return match b.get(13)? { 1 => two(14), 2 => Some(two(14)? * 2.54), _ => None }; }
    if b.starts_with(b"\x89PNG\r\n\x1a\n") { let k = b.windows(4).position(|w| w == b"pHYs")?; if *b.get(k + 12)? == 1 { return Some(four(k + 4)? * 0.0254); } }
    None
}
fn stem(p: &Path) -> String { p.file_stem().unwrap_or_default().to_string_lossy().into_owned() }
fn name(p: &Path) -> String { p.file_name().unwrap_or_default().to_string_lossy().into_owned() }
/// Folders as the pictures in them.
pub fn listed(l: &[PathBuf]) -> Res<Vec<PathBuf>> {
    let mut o = vec![];
    for p in l {
        if !p.is_dir() { o.push(p.clone()); continue; }
        let mut q = of(p, of(p, std::fs::read_dir(p))?.map(|e| e.map(|e| e.path())).collect::<Result<Vec<_>, _>>())?;
        q.retain(|p| p.extension().is_some_and(|e| ["jpg", "jpeg", "png"].iter().any(|k| e.eq_ignore_ascii_case(k))));
        q.sort();
        o.extend(q);
    }
    if o.is_empty() { return Err("no JPEG or PNG there".into()); }
    Ok(o)
}

pub struct How<'a> {
    pub out: PathBuf, /** the table; the grids are in grid/ beside it */ pub map: PathBuf, /** the pages as scanned, on the same places */ pub plain: Option<PathBuf>, pub want: Want<'a>, pub dpi: Option<f64>,
    pub deskew: bool, pub dewarp: Choice, pub quality: u8, pub compact: bool, pub workers: usize,
}
/// told: whether the pages are being made, how many are done, of how many. Gives how many pages, and what the book is.
pub fn lay_out(l: &[PathBuf], o: &How, mut told: impl FnMut(bool, usize, usize)) -> Res<(usize, Book)> {
    let dpis = l.iter().map(|p| o.dpi.or_else(|| dpi(p)).ok_or_else(|| format!("{} does not say its resolution (--src-dpi)", p.display()))).collect::<Res<Vec<f64>>>()?;
    let mut names: Vec<String> = l.iter().map(|p| stem(p)).collect();
    names.sort();
    if let Some(w) = names.windows(2).find(|w| w[0] == w[1]) { return Err(format!("two pages are named {}", w[0])); }
    let grids = o.map.parent().unwrap_or(Path::new("")).join("grid");
    for d in [Some(&o.out), o.plain.as_ref(), o.map.parent().map(PathBuf::from).as_ref()].into_iter().flatten().filter(|d| !d.as_os_str().is_empty()) { of(d, std::fs::create_dir_all(d))?; }
    // the pages would be written over themselves
    let real = |p: &Path| p.canonicalize().ok();
    for d in [Some(&o.out), o.plain.as_ref()].into_iter().flatten() { if l.iter().any(|p| real(p.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."))) == real(d)) { return Err(format!("{}: the scans themselves are there", d.display())); } }
    let shed = Shed::new()?;
    let (mut scans, mut kept) = (vec![], vec![]);
    in_order(l.len(), o.workers, |i| {
        let g = read(&l[i])?;
        let n = &names_side(&l[i]);
        let one = if g.c == 3 { grey(&g) } else { g.clone() };
        // cut out by hand they lie more askew than halves of a scan: the scanner's black begins further in
        let mut s = analyse(&one, &Ask { side: Some(*n), dewarp: if *n == Side::S { Choice::Off } else { o.dewarp }, deskew: o.deskew, margin: 0.05, ..Ask::default() });
        let p = &mut s.parts[0];
        let c = cut(&plain(g), p, 1.);
        let colour = c.c == 3 && has_colour(&c);
        let v = lit(&c, true, false);
        let was = if v.c == 3 { grey(&v) } else { v.clone() };
        let v = clear_ground(&v).unwrap_or(v);
        let v = clear_outer(&v, p.side, p.text).unwrap_or(v);
        let v = clear_spine(&v, p.side, p.text).unwrap_or(v);
        let v = clear_edges(&v, p.side, p.text).unwrap_or(v);
        let now = if v.c == 3 { grey(&v) } else { v.clone() };
        let wiped = was.px.iter().zip(&now.px).filter(|(a, b)| **a < 128 && **b >= 128).count();
        p.ink = ink_box(&v, p.side, p.text);
        let maps = p.curl.as_mut().map(|c| { let k = shed.put_maps(&c.maps); (c.maps.x, c.maps.y) = Default::default(); k }).transpose()?;
        // white for the most part: small when packed
        let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::fast());
        z.write_all(&v.px).map_err(err)?;
        let page = (shed.put(&z.finish().map_err(err)?)?, v.w, v.h, v.c);
        Ok((s, (maps, page, wiped, colour)))
    }, |i, (s, k)| { scans.push(s); kept.push(k); told(false, i + 1, l.len()); Ok(()) })?;
    let (mut places, book) = plan(&scans, &dpis, &o.want);
    places.sort_by_key(|p| p.scan);
    let mut table = String::from("name,src_w,src_h,out_w,out_h,a,b,c,d,e,f,angle,shear,wiped,lost,lost_text,colour,dewarp,grid\n");
    in_order(places.len(), o.workers, |k| {
        let at_ = &places[k];
        let (file, s, (maps, page, wiped, colour)) = (&l[at_.scan], &scans[at_.scan], &kept[at_.scan]);
        let mut p = s.parts[0].clone();
        if let (Some(c), Some(m)) = (&mut p.curl, maps) { c.maps = shed.get_maps(*m)?; }
        let mut px = vec![];
        flate2::read::ZlibDecoder::new(&shed.get(page.0)?[..]).read_to_end(&mut px).map_err(err)?;
        let v = Grey::of(page.1, page.2, page.3, px);
        // ink that found no room on the paper; that of the print itself should be none
        let one = if v.c == 3 { grey(&v) } else { v.clone() };
        let (mut lost, mut print) = (0, 0);
        for y in 0..one.h { for (x, q) in one.row(y).iter().enumerate() { if *q < 128 {
            let (a, b) = (x as f64 * at_.scale + at_.at.0 as f64, y as f64 * at_.scale + at_.at.1 as f64);
            if a < 0. || b < 0. || a >= at_.canvas.0 as f64 || b >= at_.canvas.1 as f64 {
                lost += 1;
                let (x, y) = (x as i64, y as i64);
                print += usize::from([p.text, p.ink].iter().flatten().any(|b| x >= b[0] && x < b[2] && y >= b[1] && y < b[3]));
            }
        } } }
        let v = put(v, at_, 1.);
        let n = stem(file);
        if o.compact && v.c == 1 && !photo(&v) { write_png(&o.out.join(format!("{n}.png")), &v, 2)?; } else { write_jpeg(&o.out.join(format!("{n}.jpg")), &v, o.quality)?; }
        if let Some(d) = &o.plain { write_jpeg(&d.join(format!("{n}.jpg")), &put(cut(&read(file)?, &p, 1.), at_, 1.), o.quality)?; }
        let (m, grid) = match page_grid(&p, at_, (s.w, s.h)) {
            Some((g, nx)) => {
                of(&grids, std::fs::create_dir_all(&grids))?;
                let rows = |f: &dyn Fn(&Point) -> f64| g.chunks(nx).map(|r| format!("[{}]", r.iter().map(|p| short(f(p), 2)).collect::<Vec<_>>().join(","))).collect::<Vec<_>>().join(",");
                let f = grids.join(format!("{n}.json"));
                of(&f, std::fs::write(&f, format!("{{\"name\":{},\"src_w\":{},\"src_h\":{},\"step\":{GRID},\"nx\":{nx},\"ny\":{},\"x\":[{}],\"y\":[{}]}}", quoted(&name(file)), s.w, s.h, g.len() / nx, rows(&|p| p.0), rows(&|p| p.1))))?;
                (nearest_affine(&g, nx), format!("grid/{n}.json"))
            }
            None => (page_map(&p, at_, s.h).ok_or("no map")?, String::new()),
        };
        let mut r = format!("{},{},{},{},{}", cell(&name(file)), s.w, s.h, at_.canvas.0, at_.canvas.1);
        for v in m.iter().flatten() { let _ = write!(r, ",{}", short(*v, 6)); }
        let _ = writeln!(r, ",{},{},{wiped},{lost},{print},{},{},{}", p.angle, p.shear, u8::from(*colour), p.curl.as_ref().map_or(String::new(), |c| c.dy.to_string()), cell(&grid));
        Ok(r)
    }, |i, r| { table += &r; told(true, i + 1, places.len()); Ok(()) })?;
    of(&o.map, std::fs::write(&o.map, table))?;
    Ok((places.len(), book))
}
fn names_side(p: &Path) -> Side { let n = stem(p); if n.ends_with("_L") { Side::L } else if n.ends_with("_R") { Side::R } else { Side::S } }
/// With so many places after the point at the most.
fn short(v: f64, n: usize) -> String { let v: f64 = format!("{v:.n$}").parse().unwrap_or(v); format!("{}", v + 0.) }
fn cell(s: &str) -> String { if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.into() } }
/// A table with its head: one row as the values, in the order of `want`.
fn table(s: &str) -> Vec<Vec<String>> {
    let (mut all, mut row, mut now, mut inside) = (vec![], vec![], String::new(), false);
    let mut l = s.chars().peekable();
    while let Some(c) = l.next() {
        match c {
            '"' if inside && l.peek() == Some(&'"') => { l.next(); now.push('"'); }
            '"' => inside = !inside,
            ',' if !inside => row.push(std::mem::take(&mut now)),
            '\r' if !inside => {}
            '\n' if !inside => { row.push(std::mem::take(&mut now)); all.push(std::mem::take(&mut row)); }
            c => now.push(c),
        }
    }
    if !now.is_empty() || !row.is_empty() { row.push(now); all.push(row); }
    all
}

/// Where a page's places are on its scan.
enum Way { Affine(Affine), Grid { x: Vec<f64>, y: Vec<f64>, nx: usize, ny: usize, step: f64 } }
/// The numbers of the list that follows "key": in JSON as lay_out and Refolio write it.
fn numbers(s: &str, key: &str) -> Res<Vec<f64>> {
    let k = format!("\"{key}\":");
    let s = s[s.find(&k).ok_or(format!("no {key}"))? + k.len()..].trim_start();
    let (mut deep, mut end) = (0, s.len());
    for (i, c) in s.char_indices() { match c { '[' => deep += 1, ']' => deep -= 1, ',' | '}' if deep == 0 => { end = i; break; } _ => {} } }
    s[..end].split(['[', ']', ',']).map(str::trim).filter(|v| !v.is_empty()).map(|v| v.parse().map_err(|_| format!("{key}: {v}"))).collect()
}
impl Way {
    fn to_page(&self, q: Point) -> Point {
        match self {
            Way::Affine(m) => at(m, q),
            // beyond its edge a cell goes on
            Way::Grid { x, y, nx, ny, step } => {
                let (u, v) = (q.0 / step, q.1 / step);
                let (j, i) = (u.floor().clamp(0., *nx as f64 - 2.), v.floor().clamp(0., *ny as f64 - 2.));
                let (fu, fv, k) = (u - j, v - i, i as usize * nx + j as usize);
                let f = |a: &[f64]| (a[k] * (1. - fu) + a[k + 1] * fu) * (1. - fv) + (a[k + nx] * (1. - fu) + a[k + nx + 1] * fu) * fv;
                (f(x), f(y))
            }
        }
    }
    /// Newton's way from the nearest point of the grid, no step longer than one of its cells.
    fn to_scan(&self, want: &[Point]) -> Vec<Point> {
        let (gx, gy, nx, step) = match self { Way::Affine(m) => { let b = back(m); return want.iter().map(|p| at(&b, *p)).collect(); } Way::Grid { x, y, nx, step, .. } => (x, y, *nx, *step) };
        let mut l: Vec<Point> = want.iter().map(|p| {
            let far = |i: usize| (p.0 - gx[i]).powi(2) + (p.1 - gy[i]).powi(2);
            let n = (1..gx.len()).fold((0, far(0)), |b, i| { let d = far(i); if d < b.1 { (i, d) } else { b } }).0;
            ((n % nx) as f64 * step, (n / nx) as f64 * step)
        }).collect();
        let h = 0.5;
        for _ in 0..30 {
            let off: Vec<(Point, Point)> = l.iter().zip(want).map(|(s, p)| { let y = self.to_page(*s); (y, (y.0 - p.0, y.1 - p.1)) }).collect();
            if off.iter().all(|(_, r)| r.0.abs().max(r.1.abs()) < 0.01) { break; }
            for (s, (y, r)) in l.iter_mut().zip(off) {
                let (a, b) = (self.to_page((s.0 + h, s.1)), self.to_page((s.0, s.1 + h)));
                let (ax, ay, bx, by) = ((a.0 - y.0) / h, (a.1 - y.1) / h, (b.0 - y.0) / h, (b.1 - y.1) / h);
                let d = ax * by - bx * ay;
                let d = if d.abs() < 1e-6 { 1e-6 } else { d };
                let (u, v) = ((by * r.0 - bx * r.1) / d, (ax * r.1 - ay * r.0) / d);
                let k = (step / u.hypot(v).max(1e-9)).min(1.);
                *s = (s.0 - u * k, s.1 - v * k);
            }
        }
        l
    }
}
/// A page as JSON: its rows, and with their places on the scan when the table is known.
fn told_rows(p: &Path, way: Option<&(Way, usize, usize)>) -> Res<String> {
    let g = read(p)?;
    let g = if g.c == 3 { grey(&g) } else { g };
    let (ch, l) = page_rows(&g);
    let list = |v: &[f64]| format!("[{}]", v.iter().map(|v| short(*v, 1)).collect::<Vec<_>>().join(","));
    let points = |l: &[Point]| format!("[{}]", l.iter().map(|p| list(&[p.0, p.1])).collect::<Vec<_>>().join(","));
    let corners = |b: &[f64; 4]| [(b[0], b[1]), (b[2], b[1]), (b[2], b[3]), (b[0], b[3])];
    let mut o = format!("{{\"name\":{},\"width\":{},\"height\":{},\"char_height\":{},\"source\":", quoted(&name(p)), g.w, g.h, short(ch, 1));
    match way { Some((_, w, h)) => { let _ = write!(o, "{{\"width\":{w},\"height\":{h}}}"); } None => o += "null" }
    o += ",\"rows\":[";
    for (k, r) in l.iter().enumerate() {
        let line: Vec<Point> = (0..9).map(|i| { let x = r.at[0] + (r.at[2] - r.at[0]) * f64::from(i) / 8.; (x, (r.base[0] * x + r.base[1]) * x + r.base[2]) }).collect();
        let _ = write!(o, "{}{{\"row\":{k},\"column\":{},\"box\":{},\"baseline\":[{},{},{}],\"baseline_points\":{},\"glyphs\":[{}]", if k > 0 { "," } else { "" }, r.column, list(&r.at), r.base[0], r.base[1], r.base[2], points(&line), r.glyphs.iter().map(|g| list(g)).collect::<Vec<_>>().join(","));
        if let Some((w, ..)) = way { let _ = write!(o, ",\"source\":{{\"box\":{},\"baseline_points\":{},\"glyphs\":[{}]}}", points(&w.to_scan(&corners(&r.at))), points(&w.to_scan(&line)), r.glyphs.iter().map(|g| points(&w.to_scan(&corners(g)))).collect::<Vec<_>>().join(",")); }
        o.push('}');
    }
    o += "]}";
    Ok(o)
}
/// One JSON a page in `out`: of the pictures given, or of all the table names, which lie beside it.
pub fn rows(out: &Path, map: &Path, l: &[PathBuf], workers: usize, mut told: impl FnMut(usize, usize)) -> Res<usize> {
    let t = table(&of(map, std::fs::read_to_string(map))?);
    let (head, body) = t.split_first().ok_or("an empty table")?;
    let column = |n: &str| head.iter().position(|h| h == n).ok_or_else(|| format!("{}: no column {n}", map.display()));
    let (at_name, at_grid) = (column("name")?, column("grid").ok());
    let beside = map.parent().unwrap_or(Path::new(""));
    // a page may have come out as .png, or .jpg, whatever its scan was
    let there = |n: &str| { let p = beside.join(n); [p.clone(), p.with_extension("png"), p.with_extension("jpg")].into_iter().find(|p| p.is_file()).unwrap_or(p) };
    let l: Vec<PathBuf> = if l.is_empty() { body.iter().filter_map(|r| r.get(at_name)).map(|n| there(n)).collect() } else { l.to_vec() };
    of(out, std::fs::create_dir_all(out))?;
    in_order(l.len(), workers, |i| {
        let r = body.iter().find(|r| r.get(at_name).is_some_and(|n| stem(Path::new(n)) == stem(&l[i]))).ok_or_else(|| format!("{} is not in {}", l[i].display(), map.display()))?;
        let n = |c: &str| -> Res<f64> { r.get(column(c)?).and_then(|v| v.parse().ok()).ok_or_else(|| format!("{}: {c} of {}", map.display(), l[i].display())) };
        let way = match at_grid.and_then(|k| r.get(k)).filter(|g| !g.is_empty()) {
            Some(g) => {
                let p = beside.join(g);
                let s = of(&p, std::fs::read_to_string(&p))?;
                let one = |k: &str| numbers(&s, k).and_then(|v| v.first().copied().ok_or(k.to_string()));
                let (x, y, nx, step) = (of(&p, numbers(&s, "x"))?, of(&p, numbers(&s, "y"))?, of(&p, one("nx"))? as usize, of(&p, one("step"))?);
                if nx < 2 || x.len() != y.len() || x.len() < 2 * nx || x.len() % nx > 0 || step <= 0. { return Err(format!("{}: no grid", p.display())); }
                Way::Grid { ny: x.len() / nx, x, y, nx, step }
            }
            None => Way::Affine([[n("a")?, n("b")?, n("c")?], [n("d")?, n("e")?, n("f")?]]),
        };
        let s = told_rows(&l[i], Some(&(way, n("src_w")? as usize, n("src_h")? as usize)))?;
        let f = out.join(format!("{}.json", stem(&l[i])));
        of(&f, std::fs::write(&f, s))
    }, |i, ()| { told(i + 1, l.len()); Ok(()) })?;
    Ok(l.len())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_table_and_a_grid() {
        assert_eq!(table("a,b\n\"x, \"\"y\"\"\",2\r\n"), vec![vec!["a", "b"], vec!["x, \"y\"", "2"]]);
        assert_eq!(cell("x, \"y\""), "\"x, \"\"y\"\"\"");
        let s = r#"{"name":"a","step":32,"nx":3,"ny":2,"x":[[0,31,60.5],[1,32,61]],"y":[[0,0,0],[32,32.5,33]]}"#;
        let w = Way::Grid { x: numbers(s, "x").unwrap(), y: numbers(s, "y").unwrap(), nx: numbers(s, "nx").unwrap()[0] as usize, ny: 2, step: 32. };
        let q = [(10., 20.), (63., 5.), (40., 31.)];
        let there: Vec<Point> = q.iter().map(|q| w.to_page(*q)).collect();
        for (a, b) in w.to_scan(&there).iter().zip(q) { assert!((a.0 - b.0).abs() < 0.02 && (a.1 - b.1).abs() < 0.02, "{a:?} {b:?}"); }
    }
}
