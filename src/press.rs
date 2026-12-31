//! What is done to a PDF's bytes besides marks and the order of pages: a picture made a page, numbers put on pages, big
//! pictures made smaller.
use crate::pdf::Pic;
use crate::lang::tr;
use crate::marks;
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};

type Res<T> = Result<T, String>;
fn bytes_of(d: &mut Document) -> Res<Vec<u8>> { let mut b = vec![]; d.save_to(&mut b).map_err(marks::err)?; Ok(b) }

// ---- a picture as a page
/// How a camera was held (1 to 8), from a JPEG's Exif part.
pub fn held(b: &[u8]) -> u16 {
    let go = || -> Option<u16> {
        let mut i = 2;
        while b.get(i)? == &0xff {
            let (kind, len) = (*b.get(i + 1)?, u16::from_be_bytes([*b.get(i + 2)?, *b.get(i + 3)?]) as usize);
            if kind == 0xe1 && b.get(i + 4..i + 10)? == b"Exif\0\0" {
                let t = b.get(i + 10..i + 2 + len)?;
                let little = t.get(..2)? == b"II";
                let n16 = |o: usize| Some(if little { u16::from_le_bytes(t.get(o..o + 2)?.try_into().ok()?) } else { u16::from_be_bytes(t.get(o..o + 2)?.try_into().ok()?) });
                let n32 = |o: usize| Some(if little { u32::from_le_bytes(t.get(o..o + 4)?.try_into().ok()?) } else { u32::from_be_bytes(t.get(o..o + 4)?.try_into().ok()?) } as usize);
                let at = n32(4)?;
                return (0..n16(at)? as usize).find_map(|k| { let e = at + 2 + 12 * k; (n16(e)? == 0x112).then(|| n16(e + 8)).flatten() });
            }
            if kind == 0xda { return None; }
            i += 2 + len;
        }
        None
    };
    go().unwrap_or(1)
}
/// A picture of ours read back.
pub fn jpeg(b: &[u8]) -> Option<Pic> {
    use zune_jpeg::zune_core::{colorspace::ColorSpace, options::DecoderOptions};
    let mut j = zune_jpeg::JpegDecoder::new_with_options(std::io::Cursor::new(b), DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB));
    let l = j.decode().ok()?;
    let i = j.info()?;
    let px: Vec<u32> = l.chunks_exact(3).map(|p| u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2])).collect();
    let (w, h) = (i.width.into(), i.height.into());
    (px.len() == w * h).then_some(Pic { w, h, px })
}
/// A PDF of one page out of a PNG or JPEG; wide: how wide the page is, in points.
pub fn picture(b: &[u8], wide: f32) -> Res<Vec<u8>> {
    let mut d = Document::with_version("1.7");
    let mut mask = None;
    let (w, h, image, turn) = if b.starts_with(&[0xff, 0xd8]) {
        let mut j = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(b));
        j.decode_headers().map_err(|e| format!("{e:?}"))?;
        let i = j.info().ok_or("JPEG")?;
        let space = match i.components { 1 => "DeviceGray", 3 => "DeviceRGB", 4 => "DeviceCMYK", _ => return Err(tr("この JPEG の形式には対応していません").into()) };
        let mut x = dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => i64::from(i.width), "Height" => i64::from(i.height), "ColorSpace" => space, "BitsPerComponent" => 8, "Filter" => "DCTDecode" };
        // such files (Photoshop's) hold their colours upside down
        if i.components == 4 { x.set("Decode", vec![1.into(), 0.into(), 1.into(), 0.into(), 1.into(), 0.into(), 1.into(), 0.into()]); }
        (u32::from(i.width), u32::from(i.height), Stream::new(x, b.to_vec()).with_compression(false), match held(b) { 3 | 4 => 180, 5 | 6 => 90, 7 | 8 => 270, _ => 0 })
    } else if b.starts_with(b"\x89PNG") {
        let mut p = png::Decoder::new(std::io::Cursor::new(b));
        p.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut r = p.read_info().map_err(marks::err)?;
        let mut px = vec![0; r.output_buffer_size().ok_or("PNG")?];
        let i = r.next_frame(&mut px).map_err(marks::err)?;
        px.truncate(i.buffer_size());
        let (n, clear) = match i.color_type { png::ColorType::Grayscale => (1, false), png::ColorType::GrayscaleAlpha => (2, true), png::ColorType::Rgb => (3, false), png::ColorType::Rgba => (4, true), _ => return Err("PNG".into()) };
        if clear {
            let a: Vec<u8> = px.chunks_exact(n).map(|p| p[n - 1]).collect();
            if a.iter().any(|v| *v != 255) { let mut s = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => i64::from(i.width), "Height" => i64::from(i.height), "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8 }, a); let _ = s.compress(); mask = Some(d.add_object(s)); }
            px = px.chunks_exact(n).flat_map(|p| p[..n - 1].iter().copied()).collect();
        }
        let mut x = dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => i64::from(i.width), "Height" => i64::from(i.height), "ColorSpace" => if n <= 2 { "DeviceGray" } else { "DeviceRGB" }, "BitsPerComponent" => 8 };
        if let Some(m) = mask { x.set("SMask", m); }
        let mut s = Stream::new(x, px);
        let _ = s.compress();
        (i.width, i.height, s, 0)
    } else { return Err(tr("PNG と JPEG の画像だけ足せます").into()) };
    if w == 0 || h == 0 { return Err(tr("画像が空です").into()); }
    // as shown it is `wide` across
    let (pw, ph) = if turn % 180 == 0 { (wide, wide * h as f32 / w as f32) } else { (wide * w as f32 / h as f32, wide) };
    let image = d.add_object(image);
    let c = d.add_object(Stream::new(Dictionary::new(), format!("q {pw:.3} 0 0 {ph:.3} 0 0 cm /I Do Q").into_bytes()));
    let up = d.new_object_id();
    let page = d.add_object(dictionary! { "Type" => "Page", "Parent" => up, "MediaBox" => vec![0.into(), 0.into(), pw.into(), ph.into()], "Rotate" => turn, "Resources" => dictionary! { "XObject" => dictionary! { "I" => image } }, "Contents" => c });
    d.set_object(up, dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![page.into()] });
    let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => up });
    d.trailer.set("Root", root);
    bytes_of(&mut d)
}

// ---- numbers on the pages
/// place: 0 to 5, below then above, each left, middle, right; form: 0 "1", 1 "- 1 -", 2 "1 / 9"; skip: pages at the
/// beginning without one; from: the first number.
#[derive(Clone, Copy, PartialEq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Numbers { pub place: u8, pub form: u8, pub skip: usize, pub from: usize }
impl Numbers {
    pub fn of(&self, page: usize, all: usize) -> Option<String> {
        let n = page.checked_sub(self.skip)? + self.from;
        Some(match self.form { 1 => format!("- {n} -"), 2 => format!("{n} / {}", all - self.skip + self.from - 1), _ => n.to_string() })
    }
}
/// light: pages on which they have to be light, as Engine::dark tells.
pub fn number(bytes: &[u8], n: Numbers, light: &[usize], font: &[u8]) -> Res<Vec<u8>> {
    let d = Document::load_mem(bytes).map_err(marks::err)?;
    let all = d.get_pages().len();
    let l: Vec<Option<String>> = (0..all).map(|i| n.of(i, all)).collect();
    marks::print(d, &l, n.place, light, font)
}

// ---- smaller
/// dots an inch that are enough, and the JPEG's quality
pub const LEVELS: [(f32, u8); 3] = [(200., 82), (150., 70), (110., 55)];
struct Shot { w: usize, h: usize, n: usize, px: Vec<u8> }
/// Each new dot is the mean of those it covers.
fn shrink(s: &Shot, w: usize, h: usize) -> Shot {
    let mut px = Vec::with_capacity(w * h * s.n);
    for y in 0..h {
        let (a, b) = (y * s.h / h, ((y + 1) * s.h).div_ceil(h).min(s.h));
        for x in 0..w {
            let (c, e) = (x * s.w / w, ((x + 1) * s.w).div_ceil(w).min(s.w));
            for k in 0..s.n { let sum: u32 = (a..b).flat_map(|j| (c..e).map(move |i| (j * s.w + i) * s.n + k)).map(|i| u32::from(s.px[i])).sum(); let m = ((b - a) * (e - c)) as u32; px.push(((sum + m / 2) / m) as u8); }
        }
    }
    Shot { w, h, n: s.n, px }
}
fn name(d: &Document, o: Option<&Object>) -> Option<Vec<u8>> { match d.dereference(o?).ok()?.1 { Object::Name(n) => Some(n.clone()), Object::Array(a) if a.len() == 1 => name(d, a.first()), _ => None } }
/// How many colours a picture has, when they are plain ones.
fn colours(d: &Document, o: Option<&Object>) -> Option<usize> {
    match d.dereference(o?).ok()?.1 {
        Object::Name(n) => match n.as_slice() { b"DeviceGray" | b"G" => Some(1), b"DeviceRGB" | b"RGB" => Some(3), _ => None },
        Object::Array(a) => match a.first()?.as_name().ok()? { b"ICCBased" => { let s = d.dereference(a.get(1)?).ok()?.1.as_stream().ok()?; match s.dict.get(b"N").ok()?.as_i64().ok()? { 1 => Some(1), 3 => Some(3), _ => None } } b"CalGray" => Some(1), b"CalRGB" => Some(3), _ => None },
        _ => None,
    }
}
fn smaller(d: &Document, s: &Stream, inches: f32, (dpi, q): (f32, u8)) -> Option<Stream> {
    let int = |k: &[u8]| s.dict.get(k).ok().and_then(|o| d.dereference(o).ok()).and_then(|o| o.1.as_i64().ok());
    let (w, h) = (int(b"Width")? as usize, int(b"Height")? as usize);
    if int(b"BitsPerComponent")? != 8 || s.dict.has(b"Decode") || s.dict.has(b"Mask") || w * h < 40_000 { return None; }
    let n = colours(d, s.dict.get(b"ColorSpace").ok())?;
    let jpeg = match name(d, s.dict.get(b"Filter").ok()).as_deref() { Some(b"DCTDecode") => true, Some(b"FlateDecode") => false, _ => return None };
    let shot = if jpeg {
        use zune_jpeg::zune_core::{colorspace::ColorSpace, options::DecoderOptions};
        let to = if n == 1 { ColorSpace::Luma } else { ColorSpace::RGB };
        let mut j = zune_jpeg::JpegDecoder::new_with_options(std::io::Cursor::new(&s.content[..]), DecoderOptions::default().jpeg_set_out_colorspace(to));
        let px = j.decode().ok()?;
        let i = j.info()?;
        Shot { w: i.width.into(), h: i.height.into(), n, px }
    } else { Shot { w, h, n, px: s.decompressed_content().ok()? } };
    if shot.w == 0 || shot.px.len() != shot.w * shot.h * n { return None; }
    // the longer side at so many dots over the page's longer side
    let k = (dpi * inches / shot.w.max(shot.h) as f32).min(1.);
    if k > 0.9 && !jpeg { return None; }
    let shot = if k < 0.95 { shrink(&shot, ((shot.w as f32 * k).round() as usize).max(1), ((shot.h as f32 * k).round() as usize).max(1)) } else { shot };
    let mut dict = s.dict.clone();
    dict.set("Width", shot.w as i64);
    dict.set("Height", shot.h as i64);
    dict.remove(b"DecodeParms");
    // what was kept without loss stays so: drawings and pictures of a screen
    let new = if jpeg {
        let mut out = vec![];
        let e = jpeg_encoder::Encoder::new(&mut out, q);
        e.encode(&shot.px, shot.w as u16, shot.h as u16, if n == 1 { jpeg_encoder::ColorType::Luma } else { jpeg_encoder::ColorType::Rgb }).ok()?;
        dict.set("Filter", "DCTDecode");
        Stream::new(dict, out).with_compression(false)
    } else { dict.remove(b"Filter"); let mut s = Stream::new(dict, shot.px); s.compress().ok()?; s };
    (new.content.len() * 10 < s.content.len() * 9).then_some(new)
}
/// The PDF with its pictures no finer than needed. Text and drawings stay as they are.
pub fn lighter(bytes: &[u8], level: (f32, u8)) -> Res<Vec<u8>> {
    let mut d = Document::load_mem(bytes).map_err(marks::err)?;
    if d.trailer.has(b"Encrypt") || d.encryption_state.is_some() { return Err(tr("この PDF は保護されています。「パスワードを外す」で保存し直してから小さくしてください。").into()); }
    // objects a wrong table hides would be lost
    if !marks::sound(bytes, &d) { return Err("damaged".into()); }
    let size = |d: &Document, p: ObjectId| -> f32 {
        let mut at = d.get_object(p).ok().and_then(|o| o.as_dict().ok());
        for _ in 0..64 {
            let Some(x) = at else { break };
            if let Some(a) = x.get(b"MediaBox").ok().and_then(|o| d.dereference(o).ok()).and_then(|o| o.1.as_array().ok()) { let v: Vec<f32> = a.iter().filter_map(|o| d.dereference(o).ok()?.1.as_float().ok()).collect(); if v.len() == 4 { return (v[2] - v[0]).abs().max((v[3] - v[1]).abs()) / 72.; } }
            at = x.get(b"Parent").ok().and_then(|o| d.dereference(o).ok()).and_then(|o| o.1.as_dict().ok());
        }
        11.7
    };
    let inches = d.get_pages().into_values().map(|p| size(&d, p)).fold(0f32, f32::max).max(1.);
    let ids: Vec<ObjectId> = d.objects.iter().filter(|(_, o)| o.as_stream().is_ok_and(|s| s.dict.get(b"Subtype").and_then(Object::as_name).is_ok_and(|n| n == b"Image"))).map(|(id, _)| *id).collect();
    let (next, cores) = (std::sync::atomic::AtomicUsize::new(0), std::thread::available_parallelism().map_or(4, usize::from).min(ids.len().max(1)));
    let doc = &d;
    let new: Vec<(ObjectId, Stream)> = std::thread::scope(|t| {
        let l: Vec<_> = (0..cores).map(|_| t.spawn(|| {
            let mut out = vec![];
            while let Some(id) = ids.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) { if let Some(s) = doc.get_object(*id).ok().and_then(|o| o.as_stream().ok()).and_then(|s| smaller(doc, s, inches, level)) { out.push((*id, s)); } }
            out
        })).collect();
        l.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    });
    for (id, s) in new { d.set_object(id, s); }
    d.prune_objects();
    d.compress();
    bytes_of(&mut d)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn photo(w: usize, h: usize, turn: Option<u8>) -> Vec<u8> {
        let px: Vec<u8> = (0..w * h).flat_map(|i| [(i % w * 255 / w) as u8, (i / w * 255 / h) as u8, ((i * 7919) % 97) as u8]).collect();
        let mut out = vec![];
        jpeg_encoder::Encoder::new(&mut out, 95).encode(&px, w as u16, h as u16, jpeg_encoder::ColorType::Rgb).unwrap();
        if let Some(t) = turn { let e = [&b"\xff\xe1\x00\x22Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0"[..], &[t, 0, 0, 0, 0, 0, 0]].concat(); out.splice(2..2, e); }
        out
    }
    fn boxes(b: &[u8]) -> (Vec<f32>, i64) { let d = Document::load_mem(b).unwrap(); let p = d.get_pages()[&1]; let x = d.get_dictionary(p).unwrap(); (x.get(b"MediaBox").unwrap().as_array().unwrap().iter().map(|v| v.as_float().unwrap()).collect(), x.get(b"Rotate").unwrap().as_i64().unwrap()) }
    #[test]
    fn numbers_are_seen_on_dark_pages() {
        let _alone = crate::pdf::alone();
        let api = crate::pdf::Api::here();
        // white, black, dark blue, light grey, a dark foot only, a dark head only, black and turned
        let pages = [("", 0), ("0 g 0 0 400 300 re f", 0), ("0.05 0.1 0.4 rg 0 0 400 300 re f", 0), ("0.8 g 0 0 400 300 re f", 0), ("0 g 0 0 400 60 re f", 0), ("0 g 0 240 400 60 re f", 0), ("0 g 0 0 400 300 re f", 90)];
        let mut d = Document::with_version("1.7");
        let up = d.new_object_id();
        let kids: Vec<Object> = pages.iter().map(|(s, turn)| { let c = d.add_object(Stream::new(Dictionary::new(), s.as_bytes().to_vec())); d.add_object(dictionary! { "Type" => "Page", "Parent" => up, "MediaBox" => vec![0.into(), 0.into(), 400.into(), 300.into()], "Rotate" => *turn, "Contents" => c }).into() }).collect();
        d.set_object(up, dictionary! { "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids });
        let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => up });
        d.trailer.set("Root", root);
        let b = bytes_of(&mut d).unwrap();
        for (place, want) in [(1, vec![1, 2, 4, 6]), (5, vec![1, 2, 5, 6]), (0, vec![1, 2, 4, 6])] {
            let n = Numbers { place, form: 0, skip: 0, from: 1 };
            let l = crate::pdf::Doc::of_bytes(&api, b.clone()).unwrap_or_else(|_| panic!()).dark(n);
            assert_eq!(l, want);
            // and the number stands out in the place that was looked at
            let doc = crate::pdf::Doc::of_bytes(&api, number(&b, n, &l, crate::marking::NOTO).unwrap()).unwrap_or_else(|_| panic!());
            for i in 0..pages.len() {
                let z = doc.size(i);
                let (w, h) = (z.0 as usize * 2, z.1 as usize * 2);
                let q = doc.draw(i, w, h, &[]).unwrap();
                let r = marks::figures(z, place, 1);
                let g: Vec<u32> = ((r[1] * h as f32) as usize..(r[3] * h as f32) as usize).flat_map(|y| ((r[0] * w as f32) as usize..(r[2] * w as f32) as usize).map(move |x| y * w + x)).map(|k| q.px[k] >> 8 & 255).collect();
                assert!(g.iter().max().unwrap() - g.iter().min().unwrap() > 130, "page {i}, place {place}");
            }
        }
    }
    #[test]
    fn a_picture_becomes_a_page() {
        assert_eq!(boxes(&picture(&photo(400, 300, None), 600.).unwrap()), (vec![0., 0., 600., 450.], 0));
        // a telephone held upright: the picture lies on its side, the page is turned
        let (b, t) = boxes(&picture(&photo(400, 300, Some(6)), 600.).unwrap());
        assert_eq!((b[2].round(), b[3].round(), t), (800., 600., 90));
        assert!(picture(b"GIF89a", 600.).is_err());
    }
    #[test]
    fn big_pictures_get_smaller_and_small_ones_stay() {
        let b = picture(&photo(3000, 2000, None), 595.).unwrap();
        let s = lighter(&b, LEVELS[1]).unwrap();
        assert!(s.len() * 4 < b.len(), "{} {}", b.len(), s.len());
        let d = Document::load_mem(&s).unwrap();
        let w = d.objects.values().filter_map(|o| o.as_stream().ok()).find_map(|s| s.dict.get(b"Width").ok()?.as_i64().ok()).unwrap();
        assert_eq!(w, (150f32 * 595. / 72.).round() as i64);
        let b = picture(&photo(150, 100, None), 595.).unwrap();
        assert!(lighter(&b, LEVELS[0]).unwrap().len() + 200 > b.len());
    }
    #[test]
    fn numbers() {
        let n = Numbers { place: 1, form: 2, skip: 1, from: 1 };
        assert_eq!((n.of(0, 5), n.of(1, 5).as_deref(), n.of(4, 5).as_deref()), (None, Some("1 / 4"), Some("4 / 4")));
        let b = picture(&photo(400, 300, Some(6)), 600.).unwrap();
        let out = number(&b, Numbers { place: 1, form: 1, skip: 0, from: 7 }, &[], crate::marking::NOTO).unwrap();
        let d = Document::load_mem(&out).unwrap();
        assert!(String::from_utf8_lossy(&d.get_page_content(d.get_pages()[&1])).contains(" cm"));
    }
}
