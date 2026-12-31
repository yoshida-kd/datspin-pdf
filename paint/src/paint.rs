//! Drawing into the window's own pixels: boxes, pictures, words. No GPU: getting one ready takes longer than the whole start.
use ab_glyph::{Font, FontRef, GlyphId, PxScale, ScaleFont};
use std::collections::HashMap;

/// A picture, 0xRRGGBB a pixel (the high byte is not looked at).
pub struct Pic { pub w: usize, pub h: usize, pub px: Vec<u32> }
/// So many white pixels.
#[inline(never)]
pub fn white(n: usize) -> Vec<u32> { vec![0xff_ffff; n] }
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }
impl Rect {
    /// Around both.
    pub fn with(self, b: Rect) -> Rect { let (x, y) = (self.x.min(b.x), self.y.min(b.y)); Rect::new(x, y, (self.x + self.w).max(b.x + b.w) - x, (self.y + self.h).max(b.y + b.h) - y) }
    /// What of it is in the other; at the least nothing.
    pub fn within(self, b: Rect) -> Rect { let (x, y) = (self.x.clamp(b.x, b.x + b.w), self.y.clamp(b.y, b.y + b.h)); Rect::new(x, y, ((self.x + self.w).min(b.x + b.w) - x).max(0), ((self.y + self.h).min(b.y + b.h) - y).max(0)) }
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Rect { Rect { x, y, w, h } }
    /// Where in it a point is: 0 to 1 from the left and from the top.
    pub fn part(self, x: f64, y: f64) -> (f64, f64) { ((x - f64::from(self.x)) / f64::from(self.w), (y - f64::from(self.y)) / f64::from(self.h)) }
    pub fn has(&self, x: f64, y: f64) -> bool { x >= self.x.into() && y >= self.y.into() && x < (self.x + self.w).into() && y < (self.y + self.h).into() }
}

pub struct Canvas<'a> { pub px: &'a mut [u32], pub w: i32, pub h: i32, pub clip: Rect,
    /// the pages are shown white on black (`invert`); glow: they are so already, and what is drawn now has to look so, too
    pub night: bool, pub glow: bool }
/// Light becomes dark and dark light, the hue stays; white is not quite black, for the eyes.
fn nightly(p: u32) -> u32 {
    let (r, g, b) = (p >> 16 & 255, p >> 8 & 255, p & 255);
    let t = 255 - r.max(g).max(b) + 255 - r.min(g).min(b);                 // 2 x 255 less the lightness
    let f = |v: u32| 22 + (t + v - 255) * 210 / 255;
    f(r) << 16 | f(g) << 8 | f(b)
}
pub fn mix(a: u32, b: u32, t: u32) -> u32 {                       // t: 0 (a) to 255 (b)
    let f = |s: u32| { let (x, y) = (a >> s & 255, b >> s & 255); ((x * (255 - t) + y * t + 127) / 255) << s };
    f(16) | f(8) | f(0)
}
impl Canvas<'_> {
    fn cut(&self, r: Rect) -> Option<(i32, i32, i32, i32)> {
        let c = self.clip;
        let (a, b, d, e) = (r.x.max(c.x).max(0), r.y.max(c.y).max(0), (r.x + r.w).min(c.x + c.w).min(self.w), (r.y + r.h).min(c.y + c.h).min(self.h));
        (d > a && e > b).then_some((a, b, d, e))
    }
    pub fn fill(&mut self, r: Rect, c: u32) {
        let Some((a, b, d, e)) = self.cut(r) else { return };
        for y in b..e { self.px[(y * self.w + a) as usize..(y * self.w + d) as usize].fill(c); }
    }
    /// Darkens what is there, as a marker pen does.
    pub fn marker(&mut self, r: Rect, c: u32) {
        let Some((a, b, d, e)) = self.cut(r) else { return };
        for y in b..e { for p in &mut self.px[(y * self.w + a) as usize..(y * self.w + d) as usize] {
            let f = |s: u32| ((*p >> s & 255) * (c >> s & 255) / 255) << s;
            *p = f(16) | f(8) | f(0);
        } }
    }
    pub fn invert(&mut self, r: Rect) {
        let Some((a, b, d, e)) = self.cut(r) else { return };
        for y in b..e { for p in &mut self.px[(y * self.w + a) as usize..(y * self.w + d) as usize] { *p = nightly(*p); } }
    }
    pub fn button(&mut self, r: Rect, back: u32, line: u32, round: i32) {
        self.soft(r, line, round);
        self.soft(Rect::new(r.x + 1, r.y + 1, r.w - 2, r.h - 2), back, round - 1);
    }
    /// The foot of a tab: it widens into what is under it. right: at its right side.
    pub fn foot(&mut self, x: i32, y: i32, k: i32, right: bool, col: u32) {
        let Some((a, b, d, e)) = self.cut(Rect::new(x, y, k, k)) else { return };
        for v in b..e { for u in a..d {
            let (dx, dy) = ((if right { x + k - u } else { u - x + 1 }) as f32 - 0.5, (v - y) as f32 + 0.5);
            let t = (dx.hypot(dy) - k as f32 + 0.5).clamp(0., 1.);
            let i = (v * self.w + u) as usize;
            self.px[i] = mix(self.px[i], col, (t * 255.) as u32);
        } }
    }
    /// A box with round corners.
    fn soft(&mut self, r: Rect, c: u32, k: i32) {
        let Some((a, b, d, e)) = self.cut(r) else { return };
        let k = k.max(0);
        for y in b..e { for x in a..d {
            let (dx, dy) = ((r.x + k - x).max(x - (r.x + r.w - 1 - k)).max(0), (r.y + k - y).max(y - (r.y + r.h - 1 - k)).max(0));
            let i = (y * self.w + x) as usize;
            if dx == 0 || dy == 0 { self.px[i] = c; continue; }
            let t = (k as f32 + 0.5 - ((dx * dx + dy * dy) as f32).sqrt()).clamp(0., 1.);
            self.px[i] = mix(self.px[i], c, (t * 255.) as u32);
        } }
    }
    /// A line through points, as wide as a pen, with round ends. soft: it darkens, as a marker does.
    pub fn line(&mut self, p: &[(f32, f32)], wide: f32, c: u32, soft: bool) { self.lines(&[p], wide, c, soft); }
    /// Several, as one: where they cross nothing gets darker.
    pub fn lines<T: AsRef<[(f32, f32)]>>(&mut self, all: &[T], wide: f32, c: u32, soft: bool) {
        use tiny_skia::{PathBuilder, Stroke};
        let (mut a, mut b, mut d, mut e) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for q in all.iter().flat_map(|p| p.as_ref()) { a = a.min(q.0); b = b.min(q.1); d = d.max(q.0); e = e.max(q.1); }
        if a > d { return; }
        let far = wide / 2. + 2.;
        let Some((a, b, d, e)) = self.cut(Rect::new((a - far) as i32, (b - far) as i32, (d - a + 2. * far) as i32 + 2, (e - b + 2. * far) as i32 + 2)) else { return };
        let at = |q: (f32, f32)| (q.0 - a as f32, q.1 - b as f32);
        let mut l = PathBuilder::new();
        for p in all.iter().map(|p| p.as_ref()).filter(|p| !p.is_empty()) {
            // smooth: through the middles of the points, bent by the points (marks.rs, stroke)
            let s = at(p[0]);
            l.move_to(s.0, s.1);
            if p.len() == 1 { l.line_to(s.0 + 0.01, s.1); }
            for i in 0..p.len() - 1 {
                let (q, n) = (at(p[i]), at(p[i + 1]));
                let m = ((q.0 + n.0) / 2., (q.1 + n.1) / 2.);
                if i == 0 { l.line_to(m.0, m.1); } else { l.quad_to(q.0, q.1, m.0, m.1); }
                if i + 2 == p.len() { l.line_to(n.0, n.1); }
            }
        }
        let stroke = Stroke { width: wide.max(0.5), line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
        let Some(o) = l.finish().and_then(|l| l.stroke(&stroke, 1.)) else { return };
        self.stain(&o, (a, b, d, e), c, soft);
    }
    /// What is inside a path (its corner at a, b), in a colour; soft: it darkens, as a marker does.
    fn stain(&mut self, o: &tiny_skia::Path, (a, b, d, e): (i32, i32, i32, i32), c: u32, soft: bool) {
        let Some(mut m) = tiny_skia::Mask::new((d - a) as u32, (e - b) as u32) else { return };
        m.fill_path(o, tiny_skia::FillRule::Winding, true, tiny_skia::Transform::identity());
        let ink = if self.glow { nightly(c) } else { c };
        for y in b..e { for x in a..d {
            let t = m.data()[((y - b) * (d - a) + x - a) as usize];
            if t == 0 { continue; }
            let q = &mut self.px[(y * self.w + x) as usize];
            let f = |s: u32| ((*q >> s & 255) * (c >> s & 255) / 255) << s;
            let to = if !soft { ink } else if self.glow { let g = |s: u32| (*q >> s & 255).max(ink >> s & 255) << s; g(16) | g(8) | g(0) } else { f(16) | f(8) | f(0) };
            *q = mix(*q, to, t.into());
        } }
    }
    /// Closed outlines filled together.
    pub fn outlines(&mut self, l: &[Vec<(f32, f32)>], c: u32, soft: bool) {
        let (mut a, mut b, mut d, mut e) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for q in l.iter().flatten() { a = a.min(q.0); b = b.min(q.1); d = d.max(q.0); e = e.max(q.1); }
        if a > d { return; }
        let Some(r) = self.cut(Rect::new(a as i32 - 1, b as i32 - 1, (d - a) as i32 + 4, (e - b) as i32 + 4)) else { return };
        let mut p = tiny_skia::PathBuilder::new();
        for o in l { for (i, q) in o.iter().enumerate() { let (x, y) = (q.0 - r.0 as f32, q.1 - r.1 as f32); if i == 0 { p.move_to(x, y); } else { p.line_to(x, y); } } p.close(); }
        if let Some(p) = p.finish() { self.stain(&p, r, c, soft); }
    }
    /// A thin circle, seen on light and dark.
    pub fn ring(&mut self, x: f32, y: f32, r: f32) {
        for (r, wide, c) in [(r, 3., 0xffffff), (r, 1.4, 0x505050)] {
            let l: Vec<(f32, f32)> = (0..=48).map(|i| { let a = std::f32::consts::TAU * i as f32 / 48.; (x + r * a.cos(), y + r * a.sin()) }).collect();
            self.line(&l, wide, c, false);
        }
    }
    pub fn frame(&mut self, r: Rect, c: u32, t: i32) {
        for q in [Rect::new(r.x, r.y, r.w, t), Rect::new(r.x, r.y + r.h - t, r.w, t), Rect::new(r.x, r.y, t, r.h), Rect::new(r.x + r.w - t, r.y, t, r.h)] { self.fill(q, c); }
    }
    /// A picture with clear parts, of just this size: red, green, blue, how much it covers.
    pub fn film(&mut self, r: Rect, px: &[u8]) {
        let Some((a, b, d, e)) = self.cut(r) else { return };
        for y in b..e { for x in a..d {
            let i = ((y - r.y) * r.w + x - r.x) as usize * 4;
            let Some(p) = px.get(i..i + 4) else { return };
            if p[3] > 0 { let q = &mut self.px[(y * self.w + x) as usize]; *q = mix(*q, u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]), p[3].into()); }
        } }
    }
    /// A picture at a place, stretched when it is of another size (until the right one is drawn).
    pub fn picture(&mut self, r: Rect, p: &Pic) {
        let Some((a, b, d, e)) = self.cut(r) else { return };
        if p.w == 0 || p.h == 0 { return; }
        if (p.w as i32, p.h as i32) == (r.w, r.h) {
            for y in b..e {
                let from = (y - r.y) as usize * p.w + (a - r.x) as usize;
                self.px[(y * self.w + a) as usize..(y * self.w + d) as usize].copy_from_slice(&p.px[from..from + (d - a) as usize]);
            }
            return;
        }
        let xs: Vec<usize> = (a..d).map(|x| ((x - r.x) as i64 * p.w as i64 / i64::from(r.w)) as usize).collect();
        for y in b..e {
            let row = ((y - r.y) as i64 * p.h as i64 / i64::from(r.h)) as usize * p.w;
            for (q, x) in self.px[(y * self.w + a) as usize..(y * self.w + d) as usize].iter_mut().zip(&xs) { *q = p.px[row + x]; }
        }
    }
}

/// The words of the window itself, in a font of the system.
pub struct Words { fonts: Vec<FontRef<'static>>, seen: HashMap<(char, u32), Glyph> }
struct Glyph { wide: f32, x: i32, y: i32, w: i32, h: i32, dots: Vec<u8> }
impl Words {
    /// latin: Latin letters first (an English window); last: a font for a system that has none of these.
    pub fn new(latin: bool, last: &'static [u8]) -> Words {
        #[cfg(not(windows))]
        let _ = latin;
        #[cfg(windows)]
        let l: Vec<(std::path::PathBuf, u32)> = {
            let d = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or("C:\\Windows".into())).join("Fonts");
            [("YuGothM.ttc", 1), ("meiryo.ttc", 2), ("msgothic.ttc", 1), ("segoeui.ttf", 0)].map(|(n, i)| (d.join(n), i)).into()
        };
        #[cfg(target_os = "android")]
        let l: Vec<(std::path::PathBuf, u32)> = [("/system/fonts/NotoSansCJK-Regular.ttc", 0), ("/system/fonts/Roboto-Regular.ttf", 0)].map(|(n, i)| (n.into(), i)).into();
        #[cfg(not(any(windows, target_os = "android")))]
        let l: Vec<(std::path::PathBuf, u32)> = [("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 0), ("/usr/share/fonts/truetype/fonts-japanese-gothic.ttf", 0),
            ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 0)].map(|(n, i)| (n.into(), i)).into();
        // Latin letters look best in the system's own font; the Japanese one comes second then
        #[cfg(windows)]
        let l = { let mut l = l; if latin { l.rotate_right(1); } l };
        let mut w = Words { fonts: vec![], seen: HashMap::new() };
        for (p, i) in l {
            // mapped, not read: only the glyphs that are drawn come from the disk
            // SAFETY: a system font is not written while programs use it
            let Some(m) = std::fs::File::open(p).ok().and_then(|f| unsafe { memmap2::Mmap::map(&f) }.ok()) else { continue };
            let m: &'static memmap2::Mmap = Box::leak(Box::new(m));
            if let Ok(f) = FontRef::try_from_slice_and_index(m, i).or_else(|_| FontRef::try_from_slice_and_index(m, 0)) { w.fonts.push(f); }
            if w.fonts.len() == 2 { break; }
        }
        // a system without any of these: the font for texts on the pages
        w.fonts.extend(FontRef::try_from_slice(last));
        w
    }
    pub fn of(font: &'static [u8]) -> Words { Words { fonts: FontRef::try_from_slice(font).into_iter().collect(), seen: HashMap::new() } }
    /// How wide a character is, in units of the size.
    pub fn step(&self, c: char) -> f32 {
        let Some(f) = self.fonts.iter().find(|f| f.glyph_id(c) != GlyphId(0)).or(self.fonts.first()) else { return 1. };
        f.h_advance_unscaled(f.glyph_id(c)) / f.units_per_em().unwrap_or(1000.)
    }
    fn glyph(&mut self, c: char, size: f32) -> &Glyph {
        let fonts = &self.fonts;
        self.seen.entry((c, size.to_bits())).or_insert_with(|| {
            let none = Glyph { wide: size * 0.5, x: 0, y: 0, w: 0, h: 0, dots: vec![] };
            let Some(f) = fonts.iter().find(|f| f.glyph_id(c) != GlyphId(0)).or(fonts.first()) else { return none };
            // `size` is the em's; ab_glyph counts from the ascent to the descent
            let k = PxScale::from(size * f.height_unscaled() / f.units_per_em().unwrap_or(1000.));
            let id = f.glyph_id(c);
            let wide = f.as_scaled(k).h_advance(id);
            let Some(o) = f.outline_glyph(id.with_scale(k)) else { return Glyph { wide, ..none } };
            let b = o.px_bounds();
            let (w, h) = (b.width() as i32, b.height() as i32);
            let mut dots = vec![0u8; (w * h) as usize];
            o.draw(|x, y, v| if let Some(d) = dots.get_mut(y as usize * w as usize + x as usize) { *d = (v.clamp(0., 1.) * 255.) as u8; });
            Glyph { wide, x: b.min.x as i32, y: b.min.y as i32, w, h, dots }
        })
    }
    pub fn wide(&mut self, s: &str, size: f32) -> f32 { s.chars().map(|c| self.glyph(c, size).wide).sum() }
    /// From x on, the line's middle at `mid`; back: where it ended.
    pub fn put(&mut self, to: &mut Canvas, s: &str, x: f32, mid: i32, size: f32, c: u32) -> f32 { self.base(to, s, x, mid + (size * 0.36).round() as i32, size, c) }
    /// The same, by the line the letters stand on.
    pub fn base(&mut self, to: &mut Canvas, s: &str, mut x: f32, base: i32, size: f32, c: u32) -> f32 {
        if self.seen.len() > 20_000 { self.seen.clear(); }
        for ch in s.chars() {
            let g = self.glyph(ch, size);
            let (gx, gy) = (x.round() as i32 + g.x, base + g.y);
            for j in 0..g.h { for i in 0..g.w {
                let (px, py) = (gx + i, gy + j);
                let k = to.clip;
                if px < k.x || py < k.y || px >= k.x + k.w || py >= k.y + k.h || px < 0 || py < 0 || px >= to.w || py >= to.h { continue; }
                let t = g.dots[(j * g.w + i) as usize];
                if t > 0 { let q = &mut to.px[(py * to.w + px) as usize]; *q = mix(*q, c, t.into()); }
            } }
            x += g.wide;
        }
        x
    }
}
