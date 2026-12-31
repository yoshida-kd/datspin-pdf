//! A part of a page as a picture on the clipboard: drawn anew at 300 dots an inch, with the marks as they are now.
use super::*;
use crate::pdf::Pic;

const DOTS: f32 = 300. / 72.;
/// Waiting for the place (page None), or between its first corner and the hand; in points of the page.
#[derive(Clone, Copy)]
pub struct Snap { page: Option<usize>, a: (f32, f32), b: (f32, f32) }

impl App {
    pub fn snap_begin(&mut self) {
        if self.doc.as_ref().is_none_or(|d| d.sheets.is_empty()) || self.e.is_some() || self.p.is_some() { return; }
        self.commit();
        self.looking = false;
        self.marked = None;
        self.snap = Some(Snap { page: None, a: (0., 0.), b: (0., 0.) });
        self.message = tr("コピーする所を四角で囲んでください。クリックするとページ全体です。").into();
        self.moved(self.mouse.0, self.mouse.1);
        self.wake();
    }
    /// true: it was waiting for the place.
    pub fn snap_end(&mut self) -> bool { let was = self.snap.take().is_some(); if was { self.message.clear(); self.moved(self.mouse.0, self.mouse.1); self.wake(); } was }
    pub fn snap_press(&mut self, x: f64, y: f64) -> bool {
        if self.snap.is_none() { return false; }
        let Some(p) = self.page_at(x, y) else { self.snap_end(); return true };
        let q = self.at(p, x, y);
        self.snap = Some(Snap { page: Some(p), a: q, b: q });
        true
    }
    pub fn snap_move(&mut self, x: f64, y: f64) -> bool {
        let Some(Snap { page: Some(p), a, .. }) = self.snap else { return false };
        self.snap = Some(Snap { page: Some(p), a, b: self.at(p, x, y) });
        self.wake();
        true
    }
    pub fn snap_take(&mut self) -> bool {
        let Some(Snap { page: Some(p), a, b }) = self.snap else { return false };
        self.snap_end();
        let (w, h) = self.points(p);
        let r = [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)];
        let small = f64::from((r[2] - r[0]).max(r[3] - r[1])) * f64::from(self.sheet(p).w) / f64::from(w) < 5. * self.s;
        let r = if small { [0., 0., w, h] } else { r };
        self.message = match self.taken(p, r) {
            Some(q) => match put(&q) { Ok(()) => say!("画像をコピーしました（{} × {}）。", "Copied as a picture ({} x {}).", q.w, q.h), Err(e) => say!("コピーできませんでした: {e}", "Could not copy: {e}") },
            None => tr("コピーできませんでした。").into(),
        };
        true
    }
    /// Part of a page with its marks.
    fn taken(&mut self, p: usize, r: [f32; 4]) -> Option<Pic> {
        let (w, h) = self.points(p);
        let k = DOTS.min((MOST as f32 / (w * h)).sqrt());
        let (pw, ph) = (((w * k).round() as usize).max(1), ((h * k).round() as usize).max(1));
        let mut q = self.engine.picture(p, pw, ph)?;
        let (chosen, group) = self.unchosen();
        self.solid = true;
        let all = Rect::new(0, 0, pw as i32, ph as i32);
        let mut c = Canvas { px: &mut q.px, w: pw as i32, h: ph as i32, clip: all, night: false, glow: false };
        self.draw_marks(&mut c, p, all);
        self.draw_forms(&mut c, p, all);
        self.solid = false;
        self.choose_again(chosen, group);
        let f = |v: f32, n: usize| ((v * k).round().max(0.) as usize).min(n);
        let (x0, y0, x1, y1) = (f(r[0], pw), f(r[1], ph), f(r[2], pw), f(r[3], ph));
        if x1 <= x0 || y1 <= y0 { return None; }
        Some(Pic { w: x1 - x0, h: y1 - y0, px: (y0..y1).flat_map(|y| q.px[y * pw + x0..y * pw + x1].iter().map(|p| p & 0xff_ffff)).collect() })
    }
    pub fn draw_snap(&self, c: &mut Canvas, k: &Colours) {
        let Some(Snap { page: Some(p), a, b }) = self.snap else { return };
        let r = self.sheet(p);
        let z = r.w as f32 / self.points(p).0;
        let (x, y) = (r.x + (a.0.min(b.0) * z) as i32, r.y + (a.1.min(b.1) * z) as i32);
        c.frame(Rect::new(x, y, ((a.0 - b.0).abs() * z) as i32 + 1, ((a.1 - b.1).abs() * z) as i32 + 1), k.main, (1.6 * self.s).round().max(1.) as i32);
    }
}

/// The picture as Windows passes them round: a header, then the rows from below.
#[cfg(any(windows, test))]
fn dib(q: &Pic) -> Vec<u8> {
    let mut b = Vec::with_capacity(40 + q.px.len() * 4);
    for v in [40, q.w as u32, q.h as u32, 1 | 32 << 16, 0, (q.px.len() * 4) as u32, 11811, 11811, 0, 0] { b.extend(v.to_le_bytes()); }       // 11811 dots a metre: 300 an inch
    for row in q.px.chunks_exact(q.w).rev() { for p in row { b.extend((p | 0xff00_0000).to_le_bytes()); } }
    b
}
#[cfg(windows)]
fn put(q: &Pic) -> Result<(), String> {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::{DataExchange::*, Memory::*};
    let b = dib(q);
    // SAFETY: the memory is ours until the clipboard has taken it
    unsafe {
        // another program may hold it for a moment
        if !(0..10).any(|i| { if i > 0 { std::thread::sleep(Duration::from_millis(10)); } OpenClipboard(std::ptr::null_mut()) != 0 }) { return Err("clipboard".into()); }
        let m = GlobalAlloc(GMEM_MOVEABLE, b.len());
        let to = if m.is_null() { std::ptr::null_mut() } else { GlobalLock(m) };
        let ok = !to.is_null() && {
            std::ptr::copy_nonoverlapping(b.as_ptr(), to.cast(), b.len());
            GlobalUnlock(m);
            EmptyClipboard();
            !SetClipboardData(8, m).is_null()                                   // 8: CF_DIB
        };
        if !ok && !m.is_null() { GlobalFree(m); }
        CloseClipboard();
        if ok { Ok(()) } else { Err("clipboard".into()) }
    }
}
#[cfg(not(windows))]
fn put(q: &Pic) -> Result<(), String> {
    let bytes: Vec<u8> = q.px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]).collect();
    with_clipboard(|c| c.set_image(arboard::ImageData { width: q.w, height: q.h, bytes: bytes.into() }))
}
/// One clipboard for as long as the program runs: under X11 what was copied is given out by the program that copied it.
pub fn with_clipboard(f: impl FnOnce(&mut arboard::Clipboard) -> Result<(), arboard::Error>) -> Result<(), String> {
    static ONE: std::sync::Mutex<Option<arboard::Clipboard>> = std::sync::Mutex::new(None);
    let mut l = ONE.lock().map_err(|e| e.to_string())?;
    if l.is_none() { *l = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?); }
    f(l.as_mut().unwrap()).map_err(|e| e.to_string())
}
/// For the test steps: the picture on the clipboard into a file.
#[cfg(not(windows))]
pub fn look(f: &str) {
    let r = with_clipboard(|c| { let q = c.get_image()?; let b = [format!("P6 {} {} 255\n", q.width, q.height).into_bytes(), q.bytes.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect()].concat(); let _ = std::fs::write(f, b); Ok(()) });
    println!("clip {r:?}");
}
#[cfg(windows)]
pub fn look(f: &str) {
    use windows_sys::Win32::System::{DataExchange::*, Memory::*};
    // SAFETY: read while the clipboard is open
    unsafe {
        OpenClipboard(std::ptr::null_mut());
        let m = GetClipboardData(8);
        if !m.is_null() { let _ = std::fs::write(f, std::slice::from_raw_parts(GlobalLock(m).cast::<u8>(), GlobalSize(m))); GlobalUnlock(m); }
        CloseClipboard();
        println!("clip {}", !m.is_null());
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rows_from_below() {
        let b = dib(&Pic { w: 2, h: 2, px: vec![0x010203, 2, 3, 4] });
        assert_eq!((b.len(), &b[40..44], &b[48..52]), (56, &[3, 0, 0, 255][..], &[3, 2, 1, 255][..]));
    }
}
