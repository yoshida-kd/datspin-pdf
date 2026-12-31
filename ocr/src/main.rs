//! Reads the letters of scanned pages. After NDLOCR-Lite (National Diet Library, Japan; CC BY 4.0; changed: written in Rust, the
//! same ONNX models and steps as its deim.py, parseq.py, ocr.py and ndl_parser.py): DEIM finds the lines on the page made square
//! and 800 x 800; each is read by the PARSeq model that its length asks for (30, 50 or 100 characters), a longer one when the
//! text fills it; the lines come in reading order (layout.rs).
//! usage: datspin-ocr CACHE, beside it models/, assets/ and ONNX Runtime. In: for each page its width and height (u32, little
//! end first), then three bytes a dot. Out: for each a line of JSON, [[x0, y0, x1, y1, down, text], ...]. It ends when no more comes.

use anyhow::{Context, Result};
use image::{RgbImage, imageops};
use ort::session::{Session, builder::{GraphOptimizationLevel, PrepackedWeights}};
use ort::value::Tensor;
use std::path::Path;
mod layout;
mod resize;
use layout::Det;

const DET: &str = "deim-s-1024x1024-261124.onnx";
const REC: [(&str, usize); 3] = [
    ("parseq-ndl-24x256-30-tiny-499epoch-261124.onnx", 256),
    ("parseq-ndl-24x384-50-tiny-278epoch-261124.onnx", 384),
    ("parseq-ndl-24x768-100-tiny-153epoch-261124.onnx", 768),
];
const CONF: f32 = 0.25;
const OVERLAP: f32 = 0.9;


/// A session with ONNX Runtime's full graph optimisation (ORT_ENABLE_ALL, as the Python code uses).
/// The optimised graph is kept in `cache` the first time and loaded as is afterwards (optimising the three
/// recognisers takes seconds); sessions of the same model share their prepacked weights.
fn session(env: &ort::environment::Environment, path: &Path, threads: usize, pack: &PrepackedWeights, cache: &Path) -> Result<Session> {
    let e = |e: ort::Error<_>| anyhow::anyhow!("{e}");
    let new = || -> Result<_> { Session::builder(env)?.with_intra_threads(threads).map_err(e)?.with_prepacked_weights(pack).map_err(e) };
    let kept = cache.join(format!("{}.{}.onnx", path.file_stem().context("model")?.to_string_lossy(), env!("CARGO_PKG_VERSION")));
    if kept.exists() {
        if let Ok(s) = new()?.with_optimization_level(GraphOptimizationLevel::Disable).map_err(e)?.commit_from_file(&kept) { return Ok(s); }
        // broken: made anew
        let _ = std::fs::remove_file(&kept);
    }
    // it gets its name when it is whole; without a place for it, it is done each time
    let part = kept.with_extension(format!("{}.part", std::process::id()));
    let b = new()?.with_optimization_level(GraphOptimizationLevel::Level3).map_err(e)?;
    let room = std::fs::create_dir_all(cache).and_then(|()| std::fs::write(&part, [])).is_ok();
    let mut b = if room { b.with_optimized_model_path(&part).map_err(e)? } else { b };
    let s = b.commit_from_file(path).with_context(|| format!("{}", path.display()))?;
    if room && std::fs::rename(&part, &kept).is_err() { let _ = std::fs::remove_file(&part); }
    Ok(s)
}

/// deim.py preprocess + postprocess (+ _suppress_overlapping_regions).
fn detect(s: &mut Session, img: &RgbImage) -> Result<Vec<Det>> {
    let (w, h) = img.dimensions();
    let m = w.max(h);
    let mut pad = RgbImage::new(m, m);
    imageops::replace(&mut pad, img, 0, 0);
    let r = resize::pil_bicubic(&pad, 800, 800);
    let mean = [0.485f32, 0.456, 0.406];
    let inv = [1.0 / 0.229f32, 1.0 / 0.224f32, 1.0 / 0.225f32];
    let k255 = (1.0f64 / 255.0) as f32;
    let mut data = vec![0f32; 3 * 800 * 800];
    for (x, y, p) in r.enumerate_pixels() {
        for c in 0..3 {
            data[c * 640000 + (y * 800 + x) as usize] = (p[c] as f32 * k255 - mean[c]) * inv[c];
        }
    }
    let input = Tensor::from_array(([1usize, 3, 800, 800], data.into_boxed_slice()))?;
    let sizes = Tensor::from_array(([1usize, 2], vec![800i64, 800].into_boxed_slice()))?;
    let out = s.run(ort::inputs!["images" => input, "orig_target_sizes" => sizes])?;
    let (_, labels) = out["labels"].try_extract_tensor::<i64>()?;
    let (_, boxes) = out["boxes"].try_extract_tensor::<f32>()?;
    let (_, scores) = out["scores"].try_extract_tensor::<f32>()?;
    let (_, cc) = out["char_count"].try_extract_tensor::<i64>()?;
    let sc = m as f32 / 800.0;
    let mut dets = Vec::new();
    for i in 0..scores.len() {
        if scores[i] <= CONF {
            continue;
        }
        let b = &boxes[i * 4..i * 4 + 4];
        let cl = |v: f32| ((v * sc) as i32).clamp(0, m as i32);
        dets.push(Det { class: (labels[i] - 1) as usize, conf: scores[i], bx: [cl(b[0]), cl(b[1]), cl(b[2]), cl(b[3])], cc: cc[i] });
    }
    // prefer larger same-class boxes: drop one lying >= 90% inside a larger kept one
    let area = |d: &Det| ((d.bx[2] - d.bx[0]).max(0) as i64) * ((d.bx[3] - d.bx[1]).max(0) as i64);
    let mut order: Vec<usize> = (0..dets.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(area(&dets[i])));      // stable, as Python's sorted
    let mut kept: Vec<usize> = Vec::new();
    let mut drop = vec![false; dets.len()];
    for &i in &order {
        let a = area(&dets[i]);
        if a <= 0 {
            continue;
        }
        let mut sup = false;
        for &k in kept.iter().filter(|&&k| dets[k].class == dets[i].class) {
            if area(&dets[k]) <= a {
                continue;
            }
            let (p, q) = (dets[i].bx, dets[k].bx);
            let inter = ((p[2].min(q[2]) - p[0].max(q[0])).max(0) as i64) * ((p[3].min(q[3]) - p[1].max(q[1])).max(0) as i64);
            if inter as f32 / a as f32 >= OVERLAP {
                sup = true;
                break;
            }
        }
        if sup { drop[i] = true } else { kept.push(i) }
    }
    Ok(dets.into_iter().enumerate().filter(|(i, _)| !drop[*i]).map(|(_, d)| d).collect())
}

/// parseq.py preprocess after the rotation: cv2.resize INTER_LINEAR to 24 x w, BGR, CHW, in [-1, 1].
fn strip(img: &RgbImage, ow: usize) -> Vec<f32> {
    let px = resize::cv_linear(img, ow, 24);
    let mut out = vec![0f32; 3 * 24 * ow];
    for i in 0..24 * ow {
        for c in 0..3 {
            out[(2 - c) * 24 * ow + i] = px[i * 3 + c] as f32 / 127.5 - 1.0;
        }
    }
    out
}

/// parseq.py read: argmax per position, up to the first end token (0).
fn read(s: &mut Session, w: usize, line: &RgbImage, chars: &[char]) -> Result<String> {
    let mut img = line.clone();
    if img.height() as f32 > img.width() as f32 * 0.8 {
        img = imageops::rotate270(&img);                    // cv2.ROTATE_90_COUNTERCLOCKWISE
    }
    let data = strip(&img, w);
    let input = Tensor::from_array(([1usize, 3, 24, w], data.into_boxed_slice()))?;
    let out = s.run(ort::inputs!["images" => input])?;
    let (shape, logits) = out[0].try_extract_tensor::<f32>()?;
    let (t, k) = (shape[1] as usize, shape[2] as usize);
    let mut text = String::new();
    for i in 0..t {
        let row = &logits[i * k..(i + 1) * k];
        let (arg, _) = row.iter().enumerate().fold((0, f32::MIN), |b, (j, &v)| if v > b.1 { (j, v) } else { b });
        if arg == 0 {
            break;
        }
        text.push(chars[arg - 1]);
    }
    for p in ["、", "。"] {
        text = text.replace(&format!(" {p}"), p).replace(&format!("{p} "), p);
    }
    Ok(text)
}

/// The recognisers, run from several threads at once. ONNX Runtime's Run is thread-safe and ort's run path
/// only reads the session (it asks for &mut self all the same); the sessions outlive the scoped threads.
#[derive(Clone, Copy)]
struct Shared(*mut Session, usize);
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}
impl Shared {
    #[allow(clippy::mut_from_ref)]
    fn get(&self) -> &mut [Session] {
        unsafe { std::slice::from_raw_parts_mut(self.0, self.1) }
    }
}

/// process_cascade for one line: start at the model of the predicted length class, move on when the text
/// nearly fills it; a horizontal line that fills the longest model is read again in two halves.
fn read_line(rec: &mut [Session], crop: &RgbImage, cc: f64, chars: &[char]) -> Result<String> {
    let mut tier = if cc == 3.0 { 0 } else if cc == 2.0 { 1 } else { 2 };
    loop {
        let t = read(&mut rec[tier], REC[tier].1, crop, chars)?;
        let n = t.chars().count();
        if (tier == 0 && n >= 25) || (tier == 1 && n >= 45) {
            tier += 1;
            continue;
        }
        if tier == 2 && n >= 98 && crop.height() < crop.width() {
            let half = crop.width() / 2;
            let a = imageops::crop_imm(crop, 0, 0, half, crop.height()).to_image();
            let b = imageops::crop_imm(crop, half, 0, crop.width() - half, crop.height()).to_image();
            return Ok(read(&mut rec[2], REC[2].1, &a, chars)? + &read(&mut rec[2], REC[2].1, &b, chars)?);
        }
        return Ok(t);
    }
}

/// Two boxes that lie on each other for the most part (what both cover, of all they cover).
fn same(a: &[i32; 4], b: &[i32; 4]) -> bool {
    let area = |b: &[i32; 4]| f64::from((b[2] - b[0]).max(0)) * f64::from((b[3] - b[1]).max(0));
    let both = area(&[a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]);
    both > 0. && both / (area(a) + area(b) - both) >= 0.8
}
/// One page: its lines in reading order, with their boxes; whether each runs down.
fn page(rgb: &RgbImage, det: &mut Session, shared: Shared, chars: &[char], threads: usize) -> Result<serde_json::Value> {
    let dets = detect(det, rgb)?;
    let (w, h) = (rgb.width() as i32, rgb.height() as i32);
    let mut order = layout::lines_in_order(&dets, rgb.width(), rgb.height());
    if order.is_empty() {
        // ocr.py: no line at all, but detections: every one of them is read as a line
        order = dets.iter().filter(|d| d.bx[2] > d.bx[0] && d.bx[3] > d.bx[1])
            .map(|d| layout::Line { x: d.bx[0], y: d.bx[1], w: d.bx[2] - d.bx[0], h: d.bx[3] - d.bx[1], class: 1, conf: None, cc: d.cc as f64, order: 0.0 }).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let texts: Vec<std::sync::Mutex<Result<String>>> = order.iter().map(|_| std::sync::Mutex::new(Ok(String::new()))).collect();
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                // SAFETY: see Shared
                let rec = shared.get();
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(l) = order.get(i) else { break };
                    let (x0, y0, x1, y1) = (l.x.clamp(0, w), l.y.clamp(0, h), (l.x + l.w).clamp(0, w), (l.y + l.h).clamp(0, h));
                    if x1 <= x0 || y1 <= y0 { continue; }
                    let crop = imageops::crop_imm(rgb, x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32).to_image();
                    *texts[i].lock().unwrap() = read_line(rec, &crop, l.cc, chars);
                }
            });
        }
    });
    let mut out: Vec<serde_json::Value> = Vec::new();
    let mut kept: Vec<([i32; 4], &str)> = Vec::new();
    let texts: Vec<String> = texts.into_iter().map(|t| t.into_inner().unwrap()).collect::<Result<_>>()?;
    for (l, t) in order.iter().zip(&texts) {
        let one = serde_json::json!([l.x, l.y, l.x + l.w, l.y + l.h, l.h as f32 > l.w as f32 * 0.8, t]);
        // some lines come twice from the model, a dot or two apart
        let b = [l.x, l.y, l.x + l.w, l.y + l.h];
        if t.trim().is_empty() || kept.iter().any(|(k, s)| s == t && same(k, &b)) { continue; }
        kept.push((b, t));
        out.push(one);
    }
    Ok(out.into())
}

fn main() -> Result<()> {
    use std::io::{Read, Write};
    let home = std::env::current_exe()?.parent().context("no folder")?.to_path_buf();
    let cache = std::path::PathBuf::from(std::env::args_os().nth(1).context("usage: datspin-ocr CACHE")?);
    let chars: Vec<char> = serde_json::from_str::<Vec<String>>(include_str!("../assets/charset.json"))?.iter().filter_map(|s| s.chars().next()).collect();
    // half of the machine is left to the person
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).div_ceil(2).max(1);
    let lib = home.join(if cfg!(windows) { "onnxruntime.dll" } else { "libonnxruntime.so" });
    let env = ort::init_from(&lib).map_err(|e| anyhow::anyhow!("{}: {e}", lib.display()))?.with_name("datspin-ocr").build()?;
    let models = home.join("models");
    let mut det = session(&env, &models.join(DET), threads.min(8), &PrepackedWeights::new(), &cache)?;
    // one session for each model, shared by the workers
    let rec: Vec<Session> = REC.iter().map(|(f, _)| session(&env, &models.join(f), 1, &PrepackedWeights::new(), &cache)).collect::<Result<_>>()?;
    let shared = Shared(rec.as_ptr() as *mut Session, rec.len());
    let (mut from, mut to) = (std::io::stdin().lock(), std::io::stdout().lock());
    // it is ready
    writeln!(to, "[]")?;
    to.flush()?;
    loop {
        let mut z = [0u8; 8];
        if from.read_exact(&mut z).is_err() { return Ok(()); }
        let (w, h) = (u32::from_le_bytes(z[..4].try_into()?), u32::from_le_bytes(z[4..].try_into()?));
        anyhow::ensure!(w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 100_000_000, "a page of {w} x {h}");
        let mut px = vec![0u8; w as usize * h as usize * 3];
        from.read_exact(&mut px)?;
        let rgb = RgbImage::from_raw(w, h, px).context("page")?;
        writeln!(to, "{}", page(&rgb, &mut det, shared, &chars, threads)?)?;
        to.flush()?;
    }
}
