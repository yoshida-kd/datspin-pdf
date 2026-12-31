//! Seals and signatures: pictures kept beside the settings, put on pages as marks (What::Seal holds a key only). White paper
//! around the ink becomes clear when a picture is taken in, and what is empty around it is cut off.
use super::*;
use crate::marks::{Mark, What};
use std::sync::Arc;

/// Red, green, blue and how much it covers, for each dot.
pub struct Seal { pub w: usize, pub h: usize, pub px: Vec<u8> }
const LONG: usize = 900;                                                       // dots on the longer side
pub const MANY: usize = 12;

fn place() -> Option<PathBuf> { Some(kept_file()?.parent()?.join("seals")) }
/// The name comes out of a PDF, too: nothing but the sixteen figures it was made of.
fn file(key: &str) -> Option<PathBuf> { (key.len() == 16 && key.bytes().all(|b| b.is_ascii_hexdigit())).then(|| place().map(|p| p.join(format!("{key}.png")))).flatten() }

impl Seal {
    /// From a PNG or JPEG file.
    pub fn read(b: &[u8]) -> Result<Seal, String> {
        let bad = || tr("この画像は読めませんでした。").to_string();
        if b.starts_with(&[0xff, 0xd8]) {
            use zune_jpeg::zune_core::{colorspace::ColorSpace, options::DecoderOptions};
            let mut j = zune_jpeg::JpegDecoder::new_with_options(std::io::Cursor::new(b), DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB));
            let px = j.decode().map_err(|_| bad())?;
            let i = j.info().ok_or_else(bad)?;
            let (w, h) = (usize::from(i.width), usize::from(i.height));
            if w == 0 || h == 0 || px.len() != w * h * 3 { return Err(bad()); }
            let s = Seal { w, h, px: px.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect() };
            return Ok(match press::held(b) { 3 | 4 => s.turned(2), 5 | 6 => s.turned(1), 7 | 8 => s.turned(3), _ => s });
        }
        if !b.starts_with(b"\x89PNG") { return Err(tr("PNG と JPEG の画像だけ足せます").into()); }
        let mut p = png::Decoder::new_with_limits(std::io::Cursor::new(b), png::Limits { bytes: 1 << 29 });
        p.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut r = p.read_info().map_err(|_| bad())?;
        let mut px = vec![0; r.output_buffer_size().ok_or_else(bad)?];
        let i = r.next_frame(&mut px).map_err(|_| bad())?;
        px.truncate(i.buffer_size());
        let px = match i.color_type { png::ColorType::Grayscale => px.iter().flat_map(|v| [*v, *v, *v, 255]).collect(), png::ColorType::GrayscaleAlpha => px.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(), png::ColorType::Rgb => px.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(), png::ColorType::Rgba => px, _ => return Err(bad()) };
        let (w, h) = (i.width as usize, i.height as usize);
        if w == 0 || h == 0 || px.len() != w * h * 4 { return Err(bad()); }
        Ok(Seal { w, h, px })
    }
    /// Quarter turns to the right.
    fn turned(&self, n: u8) -> Seal {
        let (w, h) = if n % 2 == 1 { (self.h, self.w) } else { (self.w, self.h) };
        let mut px = Vec::with_capacity(self.px.len());
        for y in 0..h { for x in 0..w {
            let (a, b) = match n { 1 => (y, self.h - 1 - x), 2 => (self.w - 1 - x, self.h - 1 - y), 3 => (self.w - 1 - y, x), _ => (x, y) };
            let i = (b * self.w + a) * 4;
            px.extend_from_slice(&self.px[i..i + 4]);
        } }
        Seal { w, h, px }
    }
    /// Each dot the mean of those it covers, or the nearest one when it gets larger.
    pub fn sized(&self, w: usize, h: usize) -> Seal {
        let mut px = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            let (a, b) = (y * self.h / h, ((y + 1) * self.h).div_ceil(h).min(self.h));
            for x in 0..w {
                let (c, e) = (x * self.w / w, ((x + 1) * self.w).div_ceil(w).min(self.w));
                let (mut t, mut all) = ([0u32; 3], 0u32);
                for j in a..b { for p in self.px[(j * self.w + c) * 4..(j * self.w + e) * 4].chunks_exact(4) { let k = u32::from(p[3]); all += k; for i in 0..3 { t[i] += u32::from(p[i]) * k; } } }
                let n = ((b - a) * (e - c)) as u32;
                px.extend(t.map(|v| (v + all / 2).checked_div(all).unwrap_or(0) as u8));
                px.push(((all + n / 2) / n) as u8);
            }
        }
        Seal { w, h, px }
    }
    /// Ready to be put on a page: paper clear, empty edges off, not larger than needed. None: nothing is on it.
    pub fn clean(self) -> Option<Seal> {
        let k = (LONG as f32 * 2. / self.w.max(self.h) as f32).min(1.);
        let mut s = if k < 1. { self.sized(((self.w as f32 * k) as usize).max(1), ((self.h as f32 * k) as usize).max(1)) } else { self };
        if s.px.chunks_exact(4).all(|p| p[3] > 250) {
            // the paper's colour: what most of the rim has, when that is light
            let mut rim: Vec<[u8; 3]> = vec![];
            for x in 0..s.w { for y in [0, s.h - 1] { let i = (y * s.w + x) * 4; rim.push([s.px[i], s.px[i + 1], s.px[i + 2]]); } }
            for y in 0..s.h { for x in [0, s.w - 1] { let i = (y * s.w + x) * 4; rim.push([s.px[i], s.px[i + 1], s.px[i + 2]]); } }
            let paper: Vec<f32> = (0..3).map(|c| { let mut l: Vec<u8> = rim.iter().map(|p| p[c]).collect(); l.sort_unstable(); f32::from(l[l.len() / 2]) }).collect();
            if paper.iter().all(|v| *v > 140.) {
                for p in s.px.chunks_exact_mut(4) {
                    // as thin as ink can be to give this colour on this paper; the paper's own grain does not count
                    let t = (0..3).map(|i| 1. - f32::from(p[i]) / paper[i]).fold(0f32, f32::max);
                    let a = if t < 0.1 { 0. } else { (t * ((t - 0.1) / 0.12).min(1.)).min(1.) };
                    if a > 0. { for i in 0..3 { let own = f32::from(p[i]) * 255. / paper[i]; p[i] = ((own - 255. * (1. - t)) / t).clamp(0., 255.) as u8; } }
                    p[3] = (a * 255.).round() as u8;
                }
            }
        }
        // under what is clear: the ink's own colour, so that no edge gets another one and the paper is not in the file
        let (mut t, mut n) = ([0u64; 3], 0u64);
        for p in s.px.chunks_exact(4).filter(|p| p[3] > 128) { n += 1; for i in 0..3 { t[i] += u64::from(p[i]); } }
        let ink = t.map(|v| v.checked_div(n).unwrap_or(0) as u8);
        for p in s.px.chunks_exact_mut(4).filter(|p| p[3] < 8) { p[..3].copy_from_slice(&ink); p[3] = 0; }
        let on = |x: usize, y: usize| s.px[(y * s.w + x) * 4 + 3] > 40;
        // a speck alone does not hold the edge
        let rows: Vec<usize> = (0..s.h).filter(|y| (0..s.w).filter(|x| on(*x, *y)).count() > 1).collect();
        let cols: Vec<usize> = (0..s.w).filter(|x| (0..s.h).filter(|y| on(*x, *y)).count() > 1).collect();
        let (a, b, c, d) = (cols.first()?.saturating_sub(1), rows.first()?.saturating_sub(1), (cols.last()? + 2).min(s.w), (rows.last()? + 2).min(s.h));
        let px = (b..d).flat_map(|y| s.px[(y * s.w + a) * 4..(y * s.w + c) * 4].iter().copied()).collect();
        let s = Seal { w: c - a, h: d - b, px };
        let k = LONG as f32 / s.w.max(s.h) as f32;
        Some(if k < 1. { s.sized(((s.w as f32 * k) as usize).max(1), ((s.h as f32 * k) as usize).max(1)) } else { s })
    }
    fn png(&self) -> Option<Vec<u8>> {
        let mut out = vec![];
        let mut e = png::Encoder::new(&mut out, self.w as u32, self.h as u32);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header().ok()?;
        w.write_image_data(&self.px).ok()?;
        w.finish().ok()?;
        Some(out)
    }
    /// How large it is at first, in points: a seal 14 mm, a signature as high and as long as it is.
    fn first(&self) -> (f32, f32) {
        let k = self.w as f32 / self.h as f32;
        let (w, h) = if k < 1.5 { (40. * k.min(1.), 40. * k.min(1.) / k) } else { let w = (34. * k).min(170.); (w, w / k) };
        (w.max(4.), h.max(4.))
    }
}

type Small = HashMap<(String, i32, i32), Arc<Seal>>;
/// The pictures there are; list: their keys, the newest first (None: not looked for yet).
#[derive(Default)]
pub struct Seals { list: Option<Vec<String>>, have: HashMap<String, Option<Arc<Seal>>>, small: Small }
impl Seals {
    pub fn get(&mut self, key: &str) -> Option<Arc<Seal>> {
        self.have.entry(key.into()).or_insert_with(|| Seal::read(&std::fs::read(file(key)?).ok()?).ok().map(Arc::new)).clone()
    }
    fn list(&mut self) -> &mut Vec<String> {
        self.list.get_or_insert_with(|| {
            let mut l: Vec<_> = place().and_then(|p| std::fs::read_dir(p).ok()).into_iter().flatten().flatten()
                .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path().file_stem()?.to_string_lossy().into_owned()))).filter(|e| file(&e.1).is_some_and(|f| f.is_file())).collect();
            l.sort_by(|a, b| b.cmp(a));
            l.into_iter().map(|e| e.1).collect()
        })
    }
    fn keep(&mut self, s: Seal) -> Option<String> {
        use std::io::Write;
        let b = s.png()?;
        let key = format!("{:016x}", b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)));
        let f = file(&key)?;
        std::fs::create_dir_all(f.parent()?).ok()?;
        keeping::mine(&f)?.write_all(&b).ok()?;
        let l = self.list();
        l.retain(|k| *k != key);
        l.insert(0, key.clone());
        self.have.insert(key.clone(), Some(Arc::new(s)));
        Some(key)
    }
}
impl App {
    pub fn draw_seal(&mut self, c: &mut Canvas, key: &str, r: Rect) {
        if r.w < 1 || r.h < 1 || r.w > 4000 || r.h > 4000 { return; }
        let at = (key.to_string(), r.w, r.h);
        let s = if let Some(s) = self.seals.small.get(&at) { s.clone() } else {
            let Some(s) = self.seals.get(key) else { return };
            let s = Arc::new(s.sized(r.w as usize, r.h as usize));
            if self.seals.small.len() > 60 { self.seals.small.clear(); }
            self.seals.small.insert(at, s.clone());
            s
        };
        c.film(r, &s.px);
    }
    /// The one the tool puts on the page.
    fn seal_now(&mut self) -> Option<String> { let k = self.kept.marks.seal.clone(); let l = self.seals.list(); l.iter().find(|x| **x == k).or(l.first()).cloned() }
    pub fn seal_put(&mut self, page: usize, x: f32, y: f32) {
        let Some(key) = self.seal_now() else { self.seal_add(); return };
        let Some(s) = self.seals.get(&key) else { self.message = tr("この画像は読めませんでした。").into(); return };
        let ((pw, ph), (mut w, mut h)) = (self.points(page), s.first());
        if let Some(k) = self.kept.marks.seal_wide.get(&key) { (w, h) = (*k, h / w * k); }
        let k = (pw / w).min(ph / h).min(1.);
        (w, h) = (w * k, h * k);
        let r = |v: f32| (v * 100.).round() / 100.;
        let what = What::Seal { x: r((x - w / 2.).clamp(0., pw - w)), y: r((y - h / 2.).clamp(0., ph - h)), w: r(w), h: r(h), key };
        self.put_seal(page, Mark { what, c: "#c0392b".into(), s: String::new(), m: String::new(), own: String::new(), hand: vec![] });
    }
    fn seal_add(&mut self) {
        let mut d = rfd::FileDialog::new().add_filter(tr("画像"), &["png", "PNG", "jpg", "JPG", "jpeg", "JPEG"]);
        if let Some(w) = &self.window { d = d.set_parent(&**w); }
        let Some(p) = test::pick().or_else(|| d.pick_file()) else { return };
        let r = std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| Seal::read(&b));
        self.seal_new(r);
    }
    /// Kept, and taken as the one to use.
    pub fn seal_new(&mut self, r: Result<Seal, String>) {
        let r = r.and_then(|s| s.clean().ok_or_else(|| tr("この画像には何も写っていません。").to_string())).and_then(|s| self.seals.keep(s).ok_or_else(|| tr("画像を残せませんでした。").to_string()));
        match r { Ok(k) => { self.kept.marks.seal = k; self.message = tr("置きたい所をクリックしてください。").into(); } Err(e) => self.message = e }
        self.wake();
    }
    pub fn act_seal(&mut self, what: Do) {
        match what {
            Do::Seal(i) => if let Some(k) = self.seals.list().get(i).cloned() { self.kept.marks.seal = k; },
            Do::SealAdd => self.seal_add(),
            // those on pages that are not saved yet stay: the picture is held until the window closes
            Do::SealGone => if let Some(k) = self.seal_now() {
                self.seals.get(&k);
                self.seals.list().retain(|x| *x != k);
                if let Some(f) = file(&k) { let _ = std::fs::remove_file(f); }
                self.kept.marks.seal_wide.remove(&k);
            },
            _ => {}
        }
    }
    /// The pictures to choose from, in the row of tools; back: where it ends.
    pub fn draw_seals(&mut self, c: &mut Canvas, k: &Colours, mut x: i32, mid: i32) -> i32 {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let (l, now) = (self.seals.list().clone(), self.seal_now());
        for (i, key) in l.iter().enumerate().take(MANY) {
            let Some((w, h)) = self.seals.get(key).map(|s| (s.w as f64, s.h as f64)) else { continue };
            let z = (26. / h).min(72. / w) * s;
            let (w, h) = (((w * z) as i32).max(1), ((h * z) as i32).max(1));
            let r = Rect::new(x, mid - px(16.), w.max(px(20.)) + px(10.), px(32.));
            if r.x + r.w > self.size.0 as i32 - px(400.) { break; }
            let on = now.as_ref() == Some(key);
            // on white, as on a page, whatever the window's colours are
            c.button(r, 0xffffff, if on { k.main } else { k.line }, px(5.));
            if on { c.frame(r, k.main, px(2.)); }
            self.draw_seal(c, key, Rect::new(r.x + (r.w - w) / 2, mid - h / 2, w, h));
            self.buttons.push((r, Do::Seal(i)));
            x += r.w + px(5.);
        }
        x += self.small(c, k, x, mid, tr("画像を足す"), Do::SealAdd, l.is_empty()) + px(5.);
        if !l.is_empty() { x += self.small(c, k, x, mid, tr("一覧から除く"), Do::SealGone, false) + px(5.); }
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A red ring on grey-white paper with some grain.
    fn ring() -> Seal {
        let px = (0..200 * 160).flat_map(|i| { let (x, y) = ((i % 200) as f32 - 90., (i / 200) as f32 - 80.); let d = x.hypot(y); let g = (i * 7919 % 11) as u8; if (40. ..50.).contains(&d) { [200, 40, 30, 255] } else { [240 - g, 238 - g, 232 - g, 255] } }).collect();
        Seal { w: 200, h: 160, px }
    }
    #[test]
    fn paper_goes_and_ink_stays() {
        let s = ring().clean().unwrap();
        assert!((99..=104).contains(&s.w) && (99..=104).contains(&s.h), "{} {}", s.w, s.h);
        let at = |x: usize, y: usize| { let i = (y * s.w + x) * 4; [s.px[i], s.px[i + 1], s.px[i + 2], s.px[i + 3]] };
        assert_eq!(at(s.w / 2, s.h / 2)[3], 0);
        // on white the ink has its colour again (a little lighter: the paper was not quite white)
        let p = at(5, s.h / 2);
        let on = |i: usize| (u32::from(p[i]) * u32::from(p[3]) + 255 * (255 - u32::from(p[3]))) / 255;
        assert!(on(0).abs_diff(212) < 8 && on(1).abs_diff(43) < 8 && on(2).abs_diff(33) < 8, "{p:?}");
        assert!(Seal { w: 50, h: 50, px: [250, 250, 250, 255].repeat(2500) }.clean().is_none());
    }
    #[test]
    fn turned_and_read_back() {
        let s = Seal { w: 2, h: 1, px: vec![1, 1, 1, 255, 2, 2, 2, 255] };
        assert_eq!(s.turned(1).px[..4], [1, 1, 1, 255]);
        assert_eq!(s.turned(2).px[..4], [2, 2, 2, 255]);
        assert_eq!(s.turned(3).px[..4], [2, 2, 2, 255]);
        let r = ring();
        assert!(Seal::read(&r.png().unwrap()).unwrap().px == r.px);
        assert!(file("../../secret").is_none() && file("00000000000000../").is_none());
    }
}
