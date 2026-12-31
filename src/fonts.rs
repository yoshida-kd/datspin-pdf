//! The system's fonts for PDFium on Windows. Its own way lists every font before the first page with a font that is not
//! in the file (some 0.1 s); here PDFium asks for each font by name (version 2 of its interface), and the list is made only
//! when a name is not one of the letters PDFium has itself. What is found is then taken by PDFium's own functions.
use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void, CStr, CString};
use windows_sys::Win32::Graphics::Gdi::*;

type P = *mut c_void;
/// FPDF_SYSFONTINFO
#[repr(C)]
pub struct Info {
    version: c_int, release: Option<unsafe extern "C" fn(*mut Info)>, list: Option<unsafe extern "C" fn(*mut Info, P)>,
    map: Option<unsafe extern "C" fn(*mut Info, c_int, c_int, c_int, c_int, *const c_char, *mut c_int) -> P>, get: Option<unsafe extern "C" fn(*mut Info, *const c_char) -> P>,
    data: Option<unsafe extern "C" fn(*mut Info, P, c_uint, *mut u8, c_ulong) -> c_ulong>, name: Option<unsafe extern "C" fn(*mut Info, P, *mut c_char, c_ulong) -> c_ulong>,
    set: Option<unsafe extern "C" fn(*mut Info, P) -> c_int>, away: Option<unsafe extern "C" fn(*mut Info, P)>,
}
/// Ours, with PDFium's behind it. plain: the families with names in Latin letters; local: the others, by the English names
/// in their files. Each as its plain form, and as the system calls it.
#[repr(C)]
struct Ours { info: Info, own: *mut Info, plain: Option<List>, local: Option<List> }
type List = Vec<(Vec<u8>, CString)>;

/// Letters and digits only, small; bytes of the system's code page above 127 stay.
fn plain(s: &[u8]) -> Vec<u8> { s.iter().filter(|c| c.is_ascii_alphanumeric() || **c > 127).map(u8::to_ascii_lowercase).collect() }

unsafe extern "system" fn each(f: *const LOGFONTA, _: *const TEXTMETRICA, kind: u32, to: isize) -> c_int {
    unsafe {
        let n = CStr::from_ptr((*f).lfFaceName.as_ptr());
        let l = &mut *(to as *mut Vec<CString>);
        // not the fonts of dots, nor those lying on their side; once for each family
        if kind & 1 == 0 && !n.to_bytes().starts_with(b"@") && l.last().is_none_or(|x| x.as_c_str() != n) { l.push(n.into()); }
    }
    1
}
/// The families of the system; face: only this one (GDI knows it by its English name, too).
fn list(face: &CStr) -> Vec<CString> {
    let mut l: Vec<CString> = vec![];
    // SAFETY: a context of the screen, given back; the callback gets our list
    unsafe {
        let mut f: LOGFONTA = std::mem::zeroed();
        f.lfCharSet = DEFAULT_CHARSET;
        if face.to_bytes().len() >= f.lfFaceName.len() { return l; }
        for (to, c) in f.lfFaceName.iter_mut().zip(face.to_bytes()) { *to = *c as _; }
        let dc = GetDC(std::ptr::null_mut());
        EnumFontFamiliesExA(dc, &f, Some(each), std::ptr::from_mut(&mut l) as isize, 0);
        ReleaseDC(std::ptr::null_mut(), dc);
    }
    l
}
fn families() -> Vec<CString> { let mut l = list(c""); l.sort(); l.dedup(); l }
fn there(face: &CStr) -> bool { !face.is_empty() && !list(face).is_empty() }
/// A table of a font's file (its name as a number), or for 0 the file's first bytes. Empty: it has no such file.
fn table(face: &CStr, tag: u32) -> Vec<u8> {
    // SAFETY: context and font are ours and given back
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let f = CreateFontA(0, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, 0, 0, face.as_ptr().cast());
        let was = SelectObject(dc, f as _);
        let n = GetFontData(dc, tag, 0, std::ptr::null_mut(), 0);
        let mut b = vec![0u8; if n == u32::MAX { 0 } else if tag == 0 { 4 } else { n.min(1 << 20) as usize }];
        if !b.is_empty() { GetFontData(dc, tag, 0, b.as_mut_ptr().cast(), b.len() as u32); }
        SelectObject(dc, was);
        DeleteObject(f as _);
        DeleteDC(dc);
        b
    }
}
/// The English family and the PostScript name (without its style) in a font's `name` table.
fn english(face: &CStr) -> Vec<Vec<u8>> { names(&table(face, u32::from_le_bytes(*b"name"))) }
fn names(t: &[u8]) -> Vec<Vec<u8>> {
    let n16 = |o: usize| t.get(o..o + 2).map(|b| usize::from(u16::from_be_bytes([b[0], b[1]])));
    let (Some(n), Some(text)) = (n16(2), n16(4)) else { return vec![] };
    (0..n).filter_map(|i| {
        let r = 6 + 12 * i;
        let (system, tongue, id) = (n16(r)?, n16(r + 4)?, n16(r + 6)?);
        if system != 3 || tongue != 0x409 || ![1, 6, 16].contains(&id) { return None; }
        let (len, at) = (n16(r + 8)?, text + n16(r + 10)?);
        let mut s: Vec<u8> = t.get(at..at + len)?.chunks_exact(2).map(|c| if c[0] == 0 { c[1] } else { b'?' }).collect();
        if id == 6 { if let Some(k) = s.iter().rposition(|c| *c == b'-') { s.truncate(k); } }
        Some(s)
    }).collect()
}

unsafe extern "C" fn map(i: *mut Info, weight: c_int, italic: c_int, set: c_int, pitch: c_int, face: *const c_char, exact: *mut c_int) -> P {
    unsafe {
        let o = &mut *i.cast::<Ours>();
        let own = (*o.own).map.unwrap();
        let want = CStr::from_ptr(face);
        // what stands in for the fourteen fonts every program has: PDFium's own way
        if ["Helvetica", "Times", "Courier", "Symbol", "ZapfDingbats"].iter().any(|n| want.to_bytes().starts_with(n.as_bytes())) { return own(o.own, weight, italic, set, pitch, face, exact); }
        // Japanese, Chinese, Korean: PDFium makes the letters bold itself, so not a bold font on top of that
        let found = if [128, 129, 134, 136].contains(&set) { weight.min(400) } else { weight };
        if there(want) { return own(o.own, found, italic, set, pitch, face, exact); }
        let w = plain(want.to_bytes());
        let find = |l: &List| l.iter().find(|x| x.0 == w).map(|x| x.1.clone());
        let hit = find(o.plain.get_or_insert_with(|| families().into_iter().filter(|f| f.to_bytes().is_ascii()).map(|f| (plain(f.to_bytes()), f)).collect()))
            .or_else(|| find(o.local.get_or_insert_with(|| families().into_iter().filter(|f| !f.to_bytes().is_ascii()).flat_map(|f| english(&f).into_iter().map(move |n| (plain(&n), f.clone()))).collect())))
            .filter(|f| !table(f, 0).is_empty());
        match hit { Some(f) => own(o.own, found, italic, set, pitch, f.as_ptr(), exact), None => own(o.own, weight, italic, set, pitch, face, exact) }
    }
}
unsafe extern "C" fn data(i: *mut Info, f: P, table: c_uint, to: *mut u8, n: c_ulong) -> c_ulong { unsafe { let o = (*i.cast::<Ours>()).own; ((*o).data.unwrap())(o, f, table, to, n) } }
unsafe extern "C" fn name(i: *mut Info, f: P, to: *mut c_char, n: c_ulong) -> c_ulong { unsafe { let o = (*i.cast::<Ours>()).own; ((*o).name.unwrap())(o, f, to, n) } }
unsafe extern "C" fn set(i: *mut Info, f: P) -> c_int { unsafe { let o = (*i.cast::<Ours>()).own; ((*o).set.unwrap())(o, f) } }
unsafe extern "C" fn away(i: *mut Info, f: P) { unsafe { let o = (*i.cast::<Ours>()).own; ((*o).away.unwrap())(o, f) } }

/// own: PDFium's default. What comes back lives as long as the program.
pub fn over(own: *mut Info) -> *mut Info {
    let info = Info { version: 2, release: None, list: None, map: Some(map), get: None, data: Some(data), name: Some(name), set: Some(set), away: Some(away) };
    Box::into_raw(Box::new(Ours { info, own, plain: None, local: None })).cast()
}
#[cfg(test)]
mod tests {
    #[test]
    fn names_in_a_font_file() {
        let f = std::fs::read("assets/fonts/NotoSansJP-Regular.otf").unwrap();
        let n = usize::from(u16::from_be_bytes([f[4], f[5]]));
        let r = (0..n).map(|i| &f[12 + 16 * i..28 + 16 * i]).find(|r| &r[..4] == b"name").unwrap();
        let at = |o: usize| u32::from_be_bytes(r[o..o + 4].try_into().unwrap()) as usize;
        let l = super::names(&f[at(8)..at(8) + at(12)]);
        assert!(l.iter().any(|n| super::plain(n) == b"notosanscjkjp"), "{l:?}");
        assert!(super::names(b"\0\0\0\x09").is_empty());
    }
}
