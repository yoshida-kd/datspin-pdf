//! Scans out of a PDF, by PDFium: each with the dots it was stored with, not drawn anew.
use datspin_scan::book::{Paper, Source};
use datspin_scan::img::Grey;
use datspin_scan::layout::orient;
use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

type Ptr = *mut c_void;
type Res<T> = Result<T, String>;
#[repr(C)]
struct Access { len: c_ulong, get: extern "C" fn(Ptr, c_ulong, *mut u8, c_ulong) -> c_int, param: Ptr }
#[repr(C)]
#[derive(Default)]
struct About { w: c_uint, h: c_uint, dpi_x: f32, dpi_y: f32, bits: c_uint, space: c_int, mark: c_int }
macro_rules! api { ($($name:ident: ($($t:ty),*) $(-> $r:ty)?;)*) => {
    #[allow(non_snake_case)]
    struct Api { $($name: unsafe extern "C" fn($($t),*) $(-> $r)?,)* _lib: libloading::Library }
    impl Api {
        fn load(path: &Path) -> Res<Api> {
            // SAFETY: PDFium's own library, its functions as its headers have them
            unsafe {
                let lib = libloading::Library::new(path).map_err(|e| e.to_string())?;
                let a = Api { $($name: *lib.get(concat!(stringify!($name), "\0").as_bytes()).map_err(|e| e.to_string())?,)* _lib: lib };
                (a.FPDF_InitLibrary)();
                Ok(a)
            }
        }
    }
} }
api! {
    FPDF_InitLibrary: ();
    FPDF_LoadCustomDocument: (*mut Access, *const c_char) -> Ptr;
    FPDF_GetLastError: () -> c_ulong;
    FPDF_CloseDocument: (Ptr);
    FPDF_GetPageCount: (Ptr) -> c_int;
    FPDF_LoadPage: (Ptr, c_int) -> Ptr;
    FPDF_ClosePage: (Ptr);
    FPDFText_LoadPage: (Ptr) -> Ptr;
    FPDFText_ClosePage: (Ptr);
    FPDFText_CountChars: (Ptr) -> c_int;
    FPDFText_GetText: (Ptr, c_int, c_int, *mut u16) -> c_int;
    FPDF_GetPageWidthF: (Ptr) -> f32;
    FPDF_GetPageHeightF: (Ptr) -> f32;
    FPDFPage_GetRotation: (Ptr) -> c_int;
    FPDFPage_GetCropBox: (Ptr, *mut f32, *mut f32, *mut f32, *mut f32) -> c_int;
    FPDFPage_GetMediaBox: (Ptr, *mut f32, *mut f32, *mut f32, *mut f32) -> c_int;
    FPDFPage_CountObjects: (Ptr) -> c_int;
    FPDFPage_GetObject: (Ptr, c_int) -> Ptr;
    FPDFPageObj_GetType: (Ptr) -> c_int;
    FPDFFormObj_CountObjects: (Ptr) -> c_int;
    FPDFFormObj_GetObject: (Ptr, c_ulong) -> Ptr;
    FPDFImageObj_GetImageMetadata: (Ptr, Ptr, *mut About) -> c_int;
    FPDFImageObj_GetImageFilterCount: (Ptr) -> c_int;
    FPDFImageObj_GetImageFilter: (Ptr, c_int, *mut u8, c_ulong) -> c_ulong;
    FPDFImageObj_GetImageDataDecoded: (Ptr, *mut u8, c_ulong) -> c_ulong;
    FPDFImageObj_GetBitmap: (Ptr) -> Ptr;
    FPDFBitmap_CreateEx: (c_int, c_int, c_int, Ptr, c_int) -> Ptr;
    FPDFBitmap_FillRect: (Ptr, c_int, c_int, c_int, c_int, c_ulong);
    FPDFBitmap_GetFormat: (Ptr) -> c_int;
    FPDFBitmap_GetBuffer: (Ptr) -> *const u8;
    FPDFBitmap_GetWidth: (Ptr) -> c_int;
    FPDFBitmap_GetHeight: (Ptr) -> c_int;
    FPDFBitmap_GetStride: (Ptr) -> c_int;
    FPDFBitmap_Destroy: (Ptr);
    FPDF_RenderPageBitmap: (Ptr, Ptr, c_int, c_int, c_int, c_int, c_int, c_int);
}
/// Where PDFium is: where it is said to be, beside the program, or where Datspin PDF has it.
fn library() -> PathBuf {
    if let Some(p) = std::env::var_os("DATSPIN_PDFIUM") { return p.into(); }
    let n = if cfg!(windows) { "pdfium.dll" } else if cfg!(target_os = "macos") { "libpdfium.dylib" } else { "libpdfium.so" };
    let beside = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(n)));
    beside.into_iter().chain([Path::new("/usr/lib/datspin-pdf").join(n)]).find(|p| p.is_file()).unwrap_or_else(|| n.into())
}
extern "C" fn block(file: Ptr, at: c_ulong, to: *mut u8, n: c_ulong) -> c_int {
    // SAFETY: the file that Book holds, and the place PDFium has for so many bytes; PDFium is asked by one at a time
    let (f, b) = unsafe { (&mut *file.cast::<std::fs::File>(), std::slice::from_raw_parts_mut(to, n as usize)) };
    #[allow(clippy::unnecessary_cast)]
    c_int::from(f.seek(SeekFrom::Start(at as u64)).and_then(|_| f.read_exact(b)).is_ok())
}
/// PDFium does one thing at a time.
struct Doc { api: Api, doc: Ptr, access: *mut Access, file: *mut std::fs::File }
// SAFETY: only used under Book's lock
unsafe impl Send for Doc {}
impl Drop for Doc { fn drop(&mut self) { unsafe { if !self.doc.is_null() { (self.api.FPDF_CloseDocument)(self.doc); } drop(Box::from_raw(self.access)); drop(Box::from_raw(self.file)); } } }
/// One scan of a page, not unpacked yet.
enum Packed { Jpeg(Vec<u8>), Dots(Grey) }
pub struct Book { doc: Mutex<Doc>, papers: Vec<Paper>, bits: Vec<bool>, dots: Vec<Option<usize>> }
impl Doc {
    fn page<T>(&self, i: usize, f: impl FnOnce(Ptr) -> Res<T>) -> Res<T> {
        // SAFETY: the document is open; the page is closed again
        unsafe { let p = (self.api.FPDF_LoadPage)(self.doc, i as c_int); if p.is_null() { return Err(format!("page {}: cannot be read", i + 1)); } let r = f(p); (self.api.FPDF_ClosePage)(p); r }
    }
    /// The pictures of a page, also those one group deep.
    fn pictures(&self, p: Ptr) -> Vec<Ptr> {
        let a = &self.api;
        let mut l = vec![];
        // SAFETY: objects of an open page
        unsafe {
            for i in 0..(a.FPDFPage_CountObjects)(p) {
                let o = (a.FPDFPage_GetObject)(p, i);
                match (a.FPDFPageObj_GetType)(o) {
                    3 => l.push(o),
                    5 => for k in 0..(a.FPDFFormObj_CountObjects)(o).max(0) { let q = (a.FPDFFormObj_GetObject)(o, k as c_ulong); if (a.FPDFPageObj_GetType)(q) == 3 { l.push(q); } },
                    _ => {}
                }
            }
        }
        l
    }
    /// A bitmap of PDFium's as our own; it is let go.
    fn taken(&self, b: Ptr) -> Option<Grey> {
        if b.is_null() { return None; }
        let a = &self.api;
        // SAFETY: a bitmap just made
        unsafe {
            let (w, h, stride) = ((a.FPDFBitmap_GetWidth)(b) as usize, (a.FPDFBitmap_GetHeight)(b) as usize, (a.FPDFBitmap_GetStride)(b) as usize);
            let n = match (a.FPDFBitmap_GetFormat)(b) { 1 => 1, 2 => 3, 3 | 4 => 4, _ => 0 };
            let from = (a.FPDFBitmap_GetBuffer)(b);
            let g = (n > 0 && !from.is_null() && w > 0 && h > 0).then(|| {
                let c = if n == 1 { 1 } else { 3 };
                let mut px = Vec::with_capacity(w * h * c);
                for y in 0..h { let r = std::slice::from_raw_parts(from.add(y * stride), w * n); if n == 4 { for q in r.chunks_exact(4) { px.extend_from_slice(&q[..3]); } } else { px.extend_from_slice(r); } }
                Grey::of(w, h, c, px)
            });
            (a.FPDFBitmap_Destroy)(b);
            g
        }
    }
    fn stored(&self, o: Ptr) -> Option<Packed> {
        let a = &self.api;
        // SAFETY: an image of an open page; each is asked for its length first
        unsafe {
            let mut only = vec![];
            for i in 0..(a.FPDFImageObj_GetImageFilterCount)(o) {
                let mut b = [0u8; 64];
                let n = (a.FPDFImageObj_GetImageFilter)(o, i, b.as_mut_ptr(), 64) as usize;
                let name = String::from_utf8_lossy(&b[..n.saturating_sub(1).min(63)]).into_owned();
                if !matches!(&name[..], "ASCIIHexDecode" | "ASCII85Decode" | "LZWDecode" | "FlateDecode" | "RunLengthDecode") { only.push(name); }
            }
            if only == ["DCTDecode"] {
                let n = (a.FPDFImageObj_GetImageDataDecoded)(o, std::ptr::null_mut(), 0);
                let mut b = vec![0u8; n as usize];
                (a.FPDFImageObj_GetImageDataDecoded)(o, b.as_mut_ptr(), n);
                if jpeg_is_plain(&b) { return Some(Packed::Jpeg(b)); }
            }
            self.taken((a.FPDFImageObj_GetBitmap)(o)).map(Packed::Dots)
        }
    }
    /// Of several pictures or none: as it is shown, drawn.
    fn drawn(&self, p: Ptr) -> Option<Grey> {
        let a = &self.api;
        // SAFETY: an open page, and a bitmap made for it
        unsafe {
            let size = |v: f32| (f64::from(v) * 300. / 72.).ceil() as c_int;
            let (w, h) = (size((a.FPDF_GetPageWidthF)(p)), size((a.FPDF_GetPageHeightF)(p)));
            let b = (a.FPDFBitmap_CreateEx)(w, h, 2, std::ptr::null_mut(), 0);
            if b.is_null() { return None; }
            (a.FPDFBitmap_FillRect)(b, 0, 0, w, h, 0xffff_ffff);
            (a.FPDF_RenderPageBitmap)(b, p, 0, 0, w, h, 0, 1);
            self.taken(b)
        }
    }
}
/// Of one or three colours, as they are read here; others are left to PDFium.
fn jpeg_is_plain(b: &[u8]) -> bool { let mut j = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(b)); j.decode_headers().is_ok() && matches!(j.input_colorspace(), Some(zune_jpeg::zune_core::colorspace::ColorSpace::Luma | zune_jpeg::zune_core::colorspace::ColorSpace::YCbCr)) }
pub fn unpacked(b: &[u8]) -> Res<Grey> {
    use zune_jpeg::zune_core::{colorspace::ColorSpace, options::DecoderOptions};
    let read = |to| { let mut j = zune_jpeg::JpegDecoder::new_with_options(std::io::Cursor::new(b), DecoderOptions::default().jpeg_set_out_colorspace(to)); let px = j.decode().map_err(|e| e.to_string())?; let (w, h) = j.dimensions().ok_or("no size")?; Ok::<_, String>((w, h, px)) };
    let mut j = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(b));
    j.decode_headers().map_err(|e| e.to_string())?;
    let c = if j.input_colorspace() == Some(ColorSpace::Luma) { 1 } else { 3 };
    let (w, h, px) = read(if c == 1 { ColorSpace::Luma } else { ColorSpace::BGR })?;
    if px.len() != w * h * c { return Err("a broken picture".into()); }
    Ok(Grey::of(w, h, c, px))
}
impl Book {
    pub fn open(path: &Path) -> Res<Book> {
        let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let len = file.metadata().map_err(|e| e.to_string())?.len();
        let lib = library();
        let api = Api::load(&lib).map_err(|e| format!("PDFium ({}): {e}", lib.display()))?;
        let file = Box::into_raw(Box::new(file));
        let access = Box::into_raw(Box::new(Access { len: c_ulong::try_from(len).map_err(|_| "too large")?, get: block, param: file.cast() }));
        // SAFETY: both live as long as the document
        let doc = unsafe { (api.FPDF_LoadCustomDocument)(access, std::ptr::null()) };
        let d = Doc { api, doc, access, file };
        if doc.is_null() { return Err(format!("{}: {}", path.display(), if unsafe { (d.api.FPDF_GetLastError)() } == 4 { "it has a password" } else { "not a PDF that can be read" })); }
        let n = unsafe { (d.api.FPDF_GetPageCount)(doc) }.max(0) as usize;
        if n == 0 { return Err(format!("{}: no pages", path.display())); }
        let (mut papers, mut bits, mut dots) = (vec![], vec![], vec![]);
        for i in 0..n {
            let (p, b, z) = d.page(i, |p| {
                let a = &d.api;
                let (mut l, mut b, mut r, mut t) = (0f32, 0f32, 0f32, 0f32);
                // SAFETY: an open page
                unsafe {
                    if (a.FPDFPage_GetCropBox)(p, &mut l, &mut b, &mut r, &mut t) == 0 && (a.FPDFPage_GetMediaBox)(p, &mut l, &mut b, &mut r, &mut t) == 0 { (l, b, r, t) = (0., 0., 612., 792.); }
                    let q = d.pictures(p);
                    let mut m = About::default();
                    let one = q.len() == 1 && (a.FPDFImageObj_GetImageMetadata)(q[0], p, &mut m) != 0;
                    Ok((Paper { w: f64::from((r - l).abs()), h: f64::from((t - b).abs()), turned: (a.FPDFPage_GetRotation)(p) * 90 }, one && m.bits == 1, one.then_some(m.w as usize)))
                }
            })?;
            if p.w < 1. || p.h < 1. { return Err(format!("page {}: no size", i + 1)); }
            papers.push(p);
            bits.push(b);
            dots.push(z);
        }
        Ok(Book { doc: Mutex::new(d), papers, bits, dots })
    }
}
impl Book {
    /// The words a page has of its own.
    pub fn words(&self, i: usize) -> Res<String> {
        let d = self.doc.lock().unwrap();
        d.page(i, |p| {
            let a = &d.api;
            // SAFETY: an open page; the place holds all its letters and the zero after them
            let b = unsafe {
                let t = (a.FPDFText_LoadPage)(p);
                if t.is_null() { return Ok(String::new()); }
                // two units for a letter at the most
                let n = (a.FPDFText_CountChars)(t).max(0);
                let mut b = vec![0u16; 2 * n as usize + 1];
                let k = if n > 0 { (a.FPDFText_GetText)(t, 0, n, b.as_mut_ptr()) } else { 0 };
                (a.FPDFText_ClosePage)(t);
                b.truncate((k - 1).max(0) as usize);
                b
            };
            // half a letter is none
            Ok(char::decode_utf16(b).filter_map(Result::ok).collect::<String>().replace("\r\n", "\n").replace('\r', "\n").trim().to_string())
        })
    }
}
impl Source for Book {
    fn papers(&self) -> &[Paper] { &self.papers }
    fn bits(&self, i: usize) -> bool { self.bits[i] }
    fn dots(&self, i: usize) -> Option<usize> { self.dots[i] }
    fn picture(&self, i: usize) -> Res<Grey> {
        // unpacked outside the lock: that is what takes time
        let (g, turned) = {
            let d = self.doc.lock().unwrap();
            d.page(i, |p| {
                let q = d.pictures(p);
                if let Some(s) = (q.len() == 1).then(|| d.stored(q[0])).flatten() { return Ok((s, self.papers[i].turned)); }
                d.drawn(p).map(|g| (Packed::Dots(g), 0)).ok_or_else(|| format!("page {}: cannot be drawn", i + 1))
            })?
        };
        let g = match g { Packed::Dots(g) => g, Packed::Jpeg(b) => unpacked(&b).map_err(|e| format!("page {}: {e}", i + 1))? };
        Ok(orient(g, turned))
    }
}
