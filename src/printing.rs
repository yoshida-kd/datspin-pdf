//! Printing. Windows: the system's own dialog, then PDFium draws each page straight onto the printer, a page at a time
//! between the window's other wishes (pdf.rs). Elsewhere: the pages to print are asked for and `lp` prints the file.
use crate::lang::tr;
use super::*;

/// Where a page of w x h points goes on a sheet: x, y, width, height in the printer's dots from the corner of what it can
/// reach, and quarter turns. In its own size, smaller when the sheet is too small, in the middle; turned when that suits.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Sheet { pub dpi: (i32, i32), pub reach: (i32, i32), pub full: (i32, i32), pub edge: (i32, i32) }
#[cfg_attr(not(windows), allow(dead_code))]
impl Sheet {
    pub fn place(&self, w: f64, h: f64) -> (i32, i32, i32, i32, i32) {
        let turn = (w > h) != (self.reach.0 * self.dpi.1 > self.reach.1 * self.dpi.0) && (w - h).abs() > 1.;
        let (pw, ph) = if turn { (h, w) } else { (w, h) };
        let (dw, dh) = (pw / 72. * f64::from(self.dpi.0), ph / 72. * f64::from(self.dpi.1));
        let k = (f64::from(self.reach.0) / dw).min(f64::from(self.reach.1) / dh).min(1.);
        let (dw, dh) = (dw * k, dh * k);
        // the middle of the sheet, but nothing beyond what the printer reaches
        let mid = |full: i32, edge: i32, reach: i32, d: f64| ((f64::from(full) - d) / 2. - f64::from(edge)).min(f64::from(reach) - d).max(0.).round() as i32;
        (mid(self.full.0, self.edge.0, self.reach.0, dw), mid(self.full.1, self.edge.1, self.reach.1, dh), dw.round() as i32, dh.round() as i32, i32::from(turn))
    }
}
/// "1-3, 5" of n pages, from 0; empty: all. None: not to be understood.
#[cfg_attr(windows, allow(dead_code))]
pub fn pages(s: &str, n: usize) -> Option<Vec<usize>> {
    let s: String = s.nfkc().filter(|c| !c.is_whitespace()).collect();
    if s.is_empty() { return Some((0..n).collect()); }
    let mut out = vec![];
    for part in s.split([',', '、']).filter(|p| !p.is_empty()) {
        let (a, b) = part.split_once(['-', '〜', '~', '−']).unwrap_or((part, part));
        let (a, b) = (if a.is_empty() { 1 } else { a.parse::<usize>().ok()? }, if b.is_empty() { n } else { b.parse::<usize>().ok()? });
        if a == 0 || a > b || a > n { return None; }
        out.extend(a - 1..b.min(n));
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(windows)]
pub mod win {
    use super::{wide, Sheet};
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::Storage::Xps::{AbortDoc, EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};
    use windows_sys::Win32::UI::Controls::Dialogs::*;

    /// A printer chosen, and what is to be printed on it.
    pub struct Job { dc: isize, test: Option<Try>, begun: bool }
    /// A sheet of paper in memory, each page written to a file: for trying it without a printer.
    struct Try { bits: usize, name: String, page: std::cell::Cell<usize> }
    const W: usize = 1588;
    const H: usize = 2246;
    /// None: given up.
    pub fn choose(owner: isize, here: usize, n: usize) -> Result<Option<(Job, Vec<usize>)>, String> {
        if let Some(f) = std::env::var_os("DATSPIN_PRINT") {
            unsafe {
                let dc = CreateCompatibleDC(std::ptr::null_mut());
                let mut i: BITMAPINFO = std::mem::zeroed();
                i.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: W as i32, biHeight: -(H as i32), biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
                let mut bits = std::ptr::null_mut();
                SelectObject(dc, CreateDIBSection(dc, &i, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0));
                std::ptr::write_bytes(bits.cast::<u8>(), 255, W * H * 4);
                let test = Some(Try { bits: bits as usize, name: f.to_string_lossy().into_owned(), page: 0.into() });
                return Ok(Some((Job { dc: dc as isize, test, begun: false }, (0..n).collect())));
            }
        }
        let mut ranges = [PRINTPAGERANGE { nFromPage: 1, nToPage: n as u32 }; 32];
        let mut d: PRINTDLGEXW = unsafe { std::mem::zeroed() };
        d.lStructSize = size_of::<PRINTDLGEXW>() as u32;
        d.hwndOwner = owner as _;
        d.Flags = PD_ALLPAGES | PD_RETURNDC | PD_NOSELECTION | PD_USEDEVMODECOPIESANDCOLLATE;
        d.nPageRanges = 1;
        d.nMaxPageRanges = ranges.len() as u32;
        d.lpPageRanges = ranges.as_mut_ptr();
        (d.nMinPage, d.nMaxPage, d.nCopies) = (1, n as u32, 1);
        d.nStartPage = START_PAGE_GENERAL;
        let r = unsafe { PrintDlgExW(&mut d) };
        unsafe { if !d.hDevMode.is_null() { GlobalFree(d.hDevMode); } if !d.hDevNames.is_null() { GlobalFree(d.hDevNames); } }
        if r < 0 { return Err(format!("{r:#x}")); }
        if d.dwResultAction != PD_RESULT_PRINT { if !d.hDC.is_null() { unsafe { DeleteDC(d.hDC); } } return Ok(None); }
        if d.hDC.is_null() { return Err(crate::lang::tr("プリンターを使えません").into()); }
        let list = if d.Flags & PD_CURRENTPAGE != 0 { vec![here] } else if d.Flags & PD_PAGENUMS != 0 { ranges[..(d.nPageRanges as usize).min(ranges.len())].iter().flat_map(|r| (r.nFromPage.max(1) as usize - 1)..(r.nToPage as usize).min(n)).collect() } else { (0..n).collect() };
        Ok(Some((Job { dc: d.hDC as isize, test: None, begun: false }, list)))
    }
    impl Job {
        pub fn dc(&self) -> *mut std::ffi::c_void { self.dc as _ }
        pub fn begin(&mut self, name: &str) -> bool {
            if self.test.is_some() { return true; }
            let n = wide(name);
            let i = DOCINFOW { cbSize: size_of::<DOCINFOW>() as i32, lpszDocName: n.as_ptr(), lpszOutput: std::ptr::null(), lpszDatatype: std::ptr::null(), fwType: 0 };
            self.begun = unsafe { StartDocW(self.dc as _, &i) } > 0;
            self.begun
        }
        pub fn sheet(&self) -> Sheet {
            if self.test.is_some() { return Sheet { dpi: (192, 192), reach: (1520, 2180), full: (W as i32, H as i32), edge: (34, 34) }; }
            let g = |i| unsafe { GetDeviceCaps(self.dc as _, i as i32) };
            Sheet { dpi: (g(LOGPIXELSX), g(LOGPIXELSY)), reach: (g(HORZRES), g(VERTRES)), full: (g(PHYSICALWIDTH), g(PHYSICALHEIGHT)), edge: (g(PHYSICALOFFSETX), g(PHYSICALOFFSETY)) }
        }
        pub fn page(&self, start: bool) -> bool {
            if let Some(t) = &self.test {
                if !start {
                    let px = unsafe { std::slice::from_raw_parts_mut(t.bits as *mut u8, W * H * 4) };
                    let mut b = format!("P6 {W} {H} 255\n").into_bytes();
                    for p in px.chunks_exact(4) { b.extend([p[2], p[1], p[0]]); }
                    px.fill(255);
                    t.page.set(t.page.get() + 1);
                    let _ = std::fs::write(format!("{}{}.ppm", t.name, t.page.get()), b);
                }
                return true;
            }
            unsafe { (if start { StartPage(self.dc as _) } else { EndPage(self.dc as _) }) > 0 }
        }
        /// Off to the printer, or not at all.
        pub fn end(self, whole: bool) {
            unsafe {
                if self.begun { if whole { EndDoc(self.dc as _); } else { AbortDoc(self.dc as _); } }
                DeleteDC(self.dc as _);
            }
        }
    }
}
#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

impl App {
    /// The PDF with the marks not saved yet: the file itself, or a copy of ours to be taken away afterwards.
    fn to_print(&mut self) -> Result<(PathBuf, bool), String> {
        let path = self.doc.as_ref().map(|d| d.path.clone()).ok_or("nothing")?;
        self.commit();
        self.auto_take(true);
        if !self.m.dirty() && self.m.filed.is_none() && !cfg!(target_os = "android") { return Ok((path, false)); }
        let b = self.written(std::fs::read(self.source().unwrap_or(path.clone())).map_err(|e| e.to_string())?)?;
        #[cfg(target_os = "android")]
        let b = match self.engine.flat(b.clone()) { Some(f) => f, None if self.m.dirty() => b, None => return Ok((path, false)) };
        let to = std::env::temp_dir().join(format!("datspin-pdf-{}-{}.pdf", std::process::id(), self.gen));
        std::fs::write(&to, b).map_err(|e| e.to_string())?;
        Ok((to, true))
    }
    pub fn print(&mut self) {
        let Some(n) = self.doc.as_ref().map(|d| d.sizes.len()).filter(|n| *n > 0) else { return };
        self.wake();
        if self.printing.is_some() { self.message = tr("いま印刷しています。終わってからもう一度お試しください。").into(); return; }
        if self.e.as_ref().is_some_and(editing::Editing::dirty) { self.message = tr("ページの編集を保存してから印刷してください。").into(); return; }
        #[cfg(windows)]
        {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let owner = self.window.as_ref().and_then(|w| w.window_handle().ok().map(|h| h.as_raw())).map_or(0, |h| if let RawWindowHandle::Win32(h) = h { h.hwnd.get() } else { 0 });
            let here = if let Some(p) = &self.p { p.page } else { self.here().page };
            let (job, list) = match win::choose(owner, here, n) { Ok(Some(j)) => j, Ok(None) => return, Err(e) => { self.message = say!("印刷の画面を開けませんでした: {e}", "Could not open the print dialog: {e}"); return; } };
            match self.to_print() {
                Ok((path, ours)) => {
                    let name = self.doc.as_ref().map(|d| title(&d.path)).unwrap_or_default();
                    self.printing = Some((0, list.len()));
                    self.engine.print(crate::pdf::Printing { path, ours, password: self.word.clone(), list, name, job });
                }
                Err(e) => { job.end(false); self.message = say!("印刷できませんでした: {e}", "Could not print: {e}"); }
            }
        }
        // the system's own screen: printers, pages, or a PDF of it
        #[cfg(target_os = "android")]
        {
            let _ = n;
            if self.word.is_some() { self.message = tr("パスワードのある PDF は、「パスワードを外す」で保存してから印刷してください。").into(); return; }
            match self.to_print() {
                Ok((path, ours)) => if !droid::print(&self.doc.as_ref().map(|d| title(&d.path)).unwrap_or_default(), &path, ours) { self.message = tr("印刷の画面を開けませんでした。").into(); },
                Err(e) => self.message = say!("印刷できませんでした: {e}", "Could not print: {e}"),
            }
        }
        #[cfg(not(any(windows, target_os = "android")))]
        { let _ = n; self.ask = Some((Ask::Print, Field::default())); self.field(); }
    }
    /// Without the system's dialog: the pages typed, to the default printer.
    #[cfg(not(windows))]
    pub fn print_pages(&mut self, s: &str) {
        let Some(n) = self.doc.as_ref().map(|d| d.sizes.len()) else { return };
        self.wake();
        let Some(list) = pages(s, n) else { self.message = tr("ページの範囲がわかりませんでした。例: 1-3, 5").into(); return; };
        let (path, ours) = match self.to_print() { Ok(p) => p, Err(e) => { self.message = say!("印刷できませんでした: {e}", "Could not print: {e}"); return; } };
        let mut c = std::process::Command::new(std::env::var_os("DATSPIN_PRINT").unwrap_or("lp".into()));
        if list.len() < n { c.args(["-P", &list.iter().map(|i| (i + 1).to_string()).collect::<Vec<_>>().join(",")]); }
        let r = c.args(["-o", "fit-to-page"]).arg("--").arg(&path).output();                 // lp has its own copy when it returns
        if ours { let _ = std::fs::remove_file(&path); }
        self.message = match r { Ok(o) if o.status.success() => say!("{} ページをプリンターに送りました。", "Pages sent to the printer: {}.", list.len()), Ok(o) => say!("印刷できませんでした: {}", "Could not print: {}", String::from_utf8_lossy(&o.stderr).trim()), Err(_) => tr("印刷できませんでした。印刷の仕組み（CUPS）が入っていないようです。").into() };
    }
    pub fn printed(&mut self, done: usize, all: usize, end: Option<Result<(), String>>) {
        self.printing = end.is_none().then_some((done, all));
        self.message = match end {
            None => say!("印刷しています… {done} / {all} ページ（Esc で中止）", "Printing… {done} / {all} pages (Esc to stop)"),
            Some(Ok(())) => say!("{all} ページをプリンターに送りました。", "Pages sent to the printer: {all}."),
            Some(Err(e)) if e == "stopped" => tr("印刷を中止しました。").into(),
            Some(Err(e)) if e == "limited" => tr("この PDF は印刷が制限されています。「パスワードを外す」で保存し直すと印刷できます。").into(),
            Some(Err(e)) => say!("印刷できませんでした: {e}", "Could not print: {e}"),
        };
        self.wake();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_pages_typed() {
        assert_eq!(pages("", 3), Some(vec![0, 1, 2]));
        assert_eq!(pages("１－2、 4", 5), pages("1-2,4", 5));
        assert_eq!(pages("1-2,4-", 5), Some(vec![0, 1, 3, 4]));
        assert_eq!((pages("0", 5), pages("3-1", 5), pages("x", 5), pages("9", 5)), (None, None, None, None));
    }
    #[test]
    fn a_page_on_a_sheet() {
        let a4 = Sheet { dpi: (600, 600), reach: (4760, 6814), full: (4960, 7016), edge: (100, 100) };
        // A4: as large as the printer reaches
        let (x, y, w, h, t) = a4.place(595.3, 841.9);
        assert!(t == 0 && w <= 4760 && h == 6732 && x == 0 && (40..50).contains(&y), "{:?}", (x, y, w, h));
        // a slide is turned; a small page keeps its size, in the middle of the sheet
        assert_eq!(a4.place(720., 405.).4, 1);
        let (x, y, w, h, t) = a4.place(144., 288.);
        assert_eq!((x, y, w, h, t), (1780, 2208, 1200, 2400, 0));
    }
}
