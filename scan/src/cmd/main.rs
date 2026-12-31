//! datspin-scan IN.pdf OUT.pdf: a scanned book made easier to read.
mod images;
mod pdf;
mod text;
use datspin_scan::book::{make, Options, Source, Stage};
use datspin_scan::layout::{Choice, SIZES};
use datspin_scan::{gpu, sr};
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};

const HELP: &str = "datspin-scan IN.pdf OUT.pdf [options]                 a scanned book
datspin-scan images PICTURE|FOLDER... --out DIR       pages that are pictures already
datspin-scan text IN.pdf [--out OUT.md]                the words of a PDF, read off the page where it has none
datspin-scan pictures IN.pdf OUT_DIR                  its pages as PNG
datspin-scan rows OUT_DIR MAP.csv [PICTURE...]        the rows of print of such pages, as JSON
datspin-scan upscale IN OUT.png                       four times as large by Real-ESRGAN, if each glyph stays
datspin-scan guard BEFORE AFTER                       is each glyph the same?

A scanned book made easier to read: spreads parted, pages straight and on one paper, white paper and black ink. No glyph is changed.

  --size auto|a6|b6|a5|b5|a4|b4|a3|letter   the paper (auto: the smallest the pages fit in)
  --dpi N                  at the most (400)
  --binding left|right     right: the right page of a spread is read first
  --split auto|on|off      scans of two pages side by side
  --dewarp auto|on|off     pages that curl at the spine
  --overhead auto|on|off   spreads scanned from above on a black ground (ScanSnap SV600)
  --layout on|off          off: each scan stays a page as it is, only its light changes
  --compact on|off         grey pages in four tones, a third of the size (on)
  --fast on|off            the grain only blurred: quicker, a little more of it stays (off)
  --gpu auto|on|off        the grain smoothed on the GPU, by Vulkan: the same look, sooner (auto: when there is one)
  --sr on|off              grey scans of few dots made finer by Real-ESRGAN (realesrgan-ncnn-vulkan, not a part of this: put it in
                           realesrgan/ beside this program, in the PATH, or say where in DATSPIN_ESRGAN), where each glyph stays (off)
  --sr-below N             those under so many dpi (300)
  --sr-target N            to so many (400)
  --quality N              of pages stored as JPEG (80)
  --workers N              pages at a time
  --force                  write over OUT.pdf
  --json                   what happens as lines of JSON
  --tied                   ends, and leaves nothing behind, once its standard input is closed
  --                       what follows are files

text: Markdown, \"=== page N ===\" before each page. The pages without words are read by Datspin PDF OCR, when it is installed (or its
folder said in DATSPIN_OCR). Nothing is sent anywhere.
  --out FILE               (else to the standard output; with --json in the result)
  --engine auto|layer|ndlocr   layer: only the words the PDF has; ndlocr: all read off the pages (auto)
  --pages 1-5,8            (all)
  --clean on|off           the lines level and the shadow lifted before it is read (off)
  --force                  write over FILE
pictures: --pages, --dpi N at the most (150)

images: JPEG or PNG; names ending in _L and _R are left and right pages. Each comes out under its name, on one paper for all.
  --out DIR                where to
  --map FILE               where each place of a scan went: an affine a page, or a grid (DIR/map.csv)
  --src-dpi N              when the pictures do not say it
  --plain DIR              also as scanned, on the same places
  --deskew on|off          (on)
  --size --dpi --binding --dewarp (off) --compact (off; on: PNG of four tones) --quality (90) --gpu --workers --json";

fn choice(v: &str) -> Result<Choice, String> { match v { "auto" => Ok(Choice::Auto), "on" => Ok(Choice::On), "off" => Ok(Choice::Off), _ => Err(format!("auto, on or off, not {v}")) } }
fn switch(v: &str) -> Result<bool, String> { match v { "on" => Ok(true), "off" => Ok(false), _ => Err(format!("on or off, not {v}")) } }
fn number(v: &str, from: usize, to: usize) -> Result<usize, String> { v.parse().ok().filter(|n| (from..=to).contains(n)).ok_or_else(|| format!("a number from {from} to {to}, not {v}")) }
/// As a string of JSON.
fn quoted(s: &str) -> String { let mut o = String::from("\""); for c in s.chars() { match c { '"' | '\\' => { o.push('\\'); o.push(c); } c if c < ' ' => o.push_str(&format!("\\u{:04x}", c as u32)), c => o.push(c) } } o.push('"'); o }

/// The result under another name until it is whole.
struct Draft(Option<PathBuf>);
impl Drop for Draft { fn drop(&mut self) { if let Some(p) = &self.0 { let _ = std::fs::remove_file(p); } } }

/// For a program that has started this one: when it closes our standard input, or is gone, this ends at once.
fn tied(part: PathBuf) {
    // below the work of the window that waits; on Windows the one who starts us sees to it
    #[cfg(unix)]
    { extern "C" { fn nice(by: std::ffi::c_int) -> std::ffi::c_int; } unsafe { nice(10); } }
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
        let _ = std::fs::remove_file(part);
        std::process::exit(1);
    });
}

fn progress(json: bool, s: &str, i: usize, n: usize) {
    if json { println!("{{\"event\":\"progress\",\"stage\":\"{s}\",\"done\":{i},\"total\":{n}}}"); let _ = std::io::stdout().flush(); } else { eprint!("\r{s} {i}/{n} "); if i == n { eprintln!(); } }
}
/// The GPU's name, when it is used.
fn with_gpu(c: Choice) -> Result<Option<String>, String> { let g = if c == Choice::Off { None } else { gpu::start() }; if c == Choice::On && g.is_none() { return Err("no GPU with a driver for Vulkan 1.1".into()); } Ok(g) }
/// Several at a time when nothing was said.
fn several(n: usize) -> usize { if n > 0 { n } else { (std::thread::available_parallelism().map_or(1, |c| c.get()) / 2).clamp(1, 4) } }

/// text and pictures. args: after the word.
fn words(what: &str, args: &[OsString], json: bool) -> Result<(), text::Fault> {
    let (mut files, mut out, mut engine, mut span, mut clean, mut force, mut dpi) = (vec![], None, text::Engine::Auto, None, false, false, 150.);
    let mut l = args.iter();
    while let Some(file) = l.next() {
        let a = file.to_string_lossy();
        if !a.starts_with("--") { files.push(PathBuf::from(file)); continue; }
        if a == "--" { files.extend(l.map(PathBuf::from)); break; }
        if a == "--json" { continue; }
        if a == "--force" && what == "text" { force = true; continue; }
        let Some(at) = l.next() else { return Err(format!("{a}: of what? (--help)").into()) };
        let v = at.to_string_lossy();
        let said = |e: String| format!("{a}: {e}");
        match (&a[..], what) {
            ("--pages", _) => span = Some(v.into_owned()),
            ("--dpi", "pictures") => dpi = number(&v, 20, 1200).map_err(said)? as f64,
            ("--out", "text") => out = Some(PathBuf::from(at)),
            ("--clean", "text") => clean = switch(&v).map_err(said)?,
            ("--engine", "text") => engine = match &v[..] { "auto" => text::Engine::Auto, "layer" => text::Engine::Layer, "ndlocr" => text::Engine::Ocr, _ => return Err(said(format!("auto, layer or ndlocr, not {v}")).into()) },
            _ => return Err(format!("no such option: {a} (--help)").into()),
        }
    }
    let of_path = |p: &Path| quoted(&p.to_string_lossy());
    match (what, &files[..]) {
        ("text", [from]) => {
            if let Some(o) = &out {
                if o.exists() && o.canonicalize().ok() == from.canonicalize().ok() { return Err("the PDF itself is there".to_string().into()); }
                if o.exists() && !force { return Err(format!("{} is there already (--force)", o.display()).into()); }
            }
            let b = pdf::Book::open(from)?;
            let l = text::pages(span.as_deref(), b.papers().len())?;
            let (s, by) = text::markdown(&b, &l, engine, clean, |i, n| progress(json, "ndlocr", i, n))?;
            if let Some(o) = &out { std::fs::write(o, &s).map_err(|e| format!("{}: {e}", o.display()))?; }
            if json {
                let by = by.iter().map(|(p, e)| format!("\"{}\":\"{}\"", p + 1, text::named(*e))).collect::<Vec<_>>().join(",");
                println!("{{\"event\":\"result\",\"src\":{},\"pages\":{},\"engines\":{{{by}}},\"out\":{}}}", of_path(from), l.len(), match &out { Some(o) => of_path(o), None => format!("null,\"text\":{}", quoted(&s)) });
            } else if out.is_none() { std::io::stdout().write_all(s.as_bytes()).map_err(|e| e.to_string())?; }
        }
        ("pictures", [from, to]) => {
            let b = pdf::Book::open(from)?;
            let l = text::pages(span.as_deref(), b.papers().len())?;
            let f = text::pictures(&b, &l, dpi, to, |i, n| progress(json, "pictures", i, n))?;
            if json { println!("{{\"event\":\"result\",\"src\":{},\"pages\":{},\"pictures\":[{}]}}", of_path(from), l.len(), f.iter().map(|p| of_path(p)).collect::<Vec<_>>().join(",")); }
        }
        _ => return Err(format!("{what}: which files? (--help)").into()),
    }
    Ok(())
}
/// What else is done than a book: images, rows, upscale, guard. args: after the word.
fn other(what: &str, args: &[OsString], json: bool) -> Result<(), String> {
    let (mut files, mut o, mut size, mut o_gpu) = (vec![], images::How { out: PathBuf::new(), map: PathBuf::new(), plain: None, want: Default::default(), dpi: None, deskew: true, dewarp: Choice::Off, quality: 90, compact: false, workers: 0 }, None, Choice::Auto);
    let mut l = args.iter();
    while let Some(file) = l.next() {
        let a = file.to_string_lossy();
        if !a.starts_with("--") { files.push(PathBuf::from(file)); continue; }
        if a == "--" { files.extend(l.map(PathBuf::from)); break; }
        if a == "--json" { continue; }
        let Some(at) = l.next() else { return Err(format!("{a}: of what? (--help)")) };
        let v = at.to_string_lossy();
        let said = |e: String| format!("{a}: {e}");
        match &a[..] {
            "--workers" => o.workers = number(&v, 1, 64).map_err(said)?,
            _ if what != "images" => return Err(format!("no such option: {a} (--help)")),
            "--out" => o.out = at.into(),
            "--map" => o.map = at.into(),
            "--plain" => o.plain = Some(at.into()),
            "--size" => { if v != "auto" && !SIZES.iter().any(|s| s.0 == v) { return Err(said(format!("no such paper: {v}"))); } size = Some(v.into_owned()).filter(|v| v != "auto"); }
            "--dpi" => o.want.dpi_most = number(&v, 50, 1200).map_err(said)? as f64,
            "--src-dpi" => o.dpi = Some(number(&v, 50, 2400).map_err(said)? as f64),
            "--binding" => o.want.from_right = match &v[..] { "left" => false, "right" => true, _ => return Err(said(format!("left or right, not {v}"))) },
            "--deskew" => o.deskew = switch(&v).map_err(said)?,
            "--dewarp" => o.dewarp = choice(&v).map_err(said)?,
            "--compact" => o.compact = switch(&v).map_err(said)?,
            "--quality" => o.quality = number(&v, 1, 100).map_err(said)? as u8,
            "--gpu" => o_gpu = choice(&v).map_err(said)?,
            _ => return Err(format!("no such option: {a} (--help)")),
        }
    }
    o.want.size = size.as_deref();
    o.workers = several(o.workers);
    let told = |t: sr::Told| format!("\"glyphs\":{},\"worst\":{:.3},\"changed\":{},\"where\":[{}]", t.glyphs, t.worst, t.bad.len(), t.bad.iter().take(50).map(|b| format!("[{},{},{},{},{}]", b.at[0], b.at[1], b.at[2], b.at[3], b.score)).collect::<Vec<_>>().join(","));
    let grey = |p: &Path| images::read(p).map(|g| if g.c == 3 { datspin_scan::img::grey(&g) } else { g });
    match (what, &files[..]) {
        ("images", [_, ..]) if !o.out.as_os_str().is_empty() => {
            if o.map.as_os_str().is_empty() { o.map = o.out.join("map.csv"); }
            let by = with_gpu(o_gpu)?;
            let (n, b) = images::lay_out(&images::listed(&files)?, &o, |make, i, n| progress(json, if make { "make" } else { "look" }, i, n))?;
            if json { println!("{{\"event\":\"result\",\"out\":{},\"map\":{},\"pages\":{n},\"size\":{},\"dpi\":{:.0},\"scale\":{:.3},\"gpu\":{}}}", quoted(&o.out.to_string_lossy()), quoted(&o.map.to_string_lossy()), quoted(b.size), b.dpi, b.scale, by.map_or("null".into(), |g| quoted(&g))); } else { eprintln!("{n} pages, {} at {:.0} dpi: {}", b.size.to_uppercase(), b.dpi, o.out.display()); }
        }
        ("images", _) => return Err("images PICTURE|FOLDER... --out DIR (--help)".into()),
        ("rows", [out, map, l @ ..]) => {
            let n = images::rows(out, map, l, o.workers, |i, n| progress(json, "rows", i, n))?;
            if json { println!("{{\"event\":\"result\",\"out\":{},\"pages\":{n}}}", quoted(&out.to_string_lossy())); }
        }
        ("guard", [a, b]) => {
            let t = sr::guard(&grey(a)?, &grey(b)?);
            let bad = t.bad.len();
            println!("{{{}{}}}", if json { "\"event\":\"result\"," } else { "" }, told(t));
            if bad > 0 { std::process::exit(1); }
        }
        ("upscale", [a, b]) => {
            if b.exists() { return Err(format!("{} is there already", b.display())); }
            let g = grey(a)?;
            let u = sr::Engine::find().ok_or("Real-ESRGAN is not there (--help)")?.enlarge(&g)?;
            let t = sr::guard(&g, &u);
            // one that changed a glyph is kept under another name, to be looked at
            let good = t.bad.is_empty();
            let to = if good { b.clone() } else { b.with_extension("rejected.png") };
            sr::write_png(&to, &u, 8)?;
            println!("{{{}\"out\":{},\"accepted\":{good},{}}}", if json { "\"event\":\"result\"," } else { "" }, quoted(&to.to_string_lossy()), told(t));
            if !good { std::process::exit(1); }
        }
        _ => return Err(format!("{what}: which files? (--help)")),
    }
    Ok(())
}

fn run(args: &[OsString], json: bool) -> Result<(), String> {
    let (mut files, mut o, mut force, mut size, mut tie, mut only) = (vec![], Options::default(), false, None, false, false);
    let (mut o_gpu, mut finer, mut below, mut target) = (Choice::Auto, false, 300., 400.);
    let mut l = args.iter();
    while let Some(a) = l.next() {
        let file = a;
        let a = a.to_string_lossy();
        if only || !a.starts_with("--") { files.push(PathBuf::from(file)); continue; }
        if a == "--" { only = true; continue; }
        if a == "--json" { continue; }
        if a == "--tied" { tie = true; continue; }
        if a == "--force" { force = true; continue; }
        let (name, v) = match a.split_once('=') { Some((n, v)) => (n, v.to_string()), None => (&a[..], l.next().map(|v| v.to_string_lossy().into_owned()).unwrap_or_default()) };
        let said = |e: String| format!("{name}: {e}");
        match name {
            "--size" => { if v != "auto" && !SIZES.iter().any(|s| s.0 == v) { return Err(said(format!("no such paper: {v}"))); } size = Some(v).filter(|v| v != "auto"); }
            "--dpi" => o.want.dpi_most = number(&v, 50, 1200).map_err(said)? as f64,
            "--binding" => o.want.from_right = match &v[..] { "left" => false, "right" => true, _ => return Err(said(format!("left or right, not {v}"))) },
            "--split" => o.split = choice(&v).map_err(said)?,
            "--dewarp" => o.dewarp = choice(&v).map_err(said)?,
            "--overhead" => o.overhead = choice(&v).map_err(said)?,
            "--layout" => o.layout = switch(&v).map_err(said)?,
            "--compact" => o.compact = switch(&v).map_err(said)?,
            "--fast" => o.fast = switch(&v).map_err(said)?,
            "--gpu" => o_gpu = choice(&v).map_err(said)?,
            "--sr" => finer = switch(&v).map_err(said)?,
            "--sr-below" => below = number(&v, 50, 1200).map_err(said)? as f64,
            "--sr-target" => target = number(&v, 50, 1200).map_err(said)? as f64,
            "--quality" => o.quality = number(&v, 1, 100).map_err(said)? as u8,
            "--workers" => o.workers = number(&v, 1, 64).map_err(said)?,
            _ => return Err(format!("no such option: {name} (--help)")),
        }
    }
    o.want.size = size.as_deref();
    let [from, to] = &files[..] else { return Err("IN.pdf and OUT.pdf (--help)".into()) };
    if to.exists() {
        let same = |p: &Path| p.canonicalize().ok();
        if same(from).is_some() && same(from) == same(to) { return Err("OUT.pdf is IN.pdf".into()); }
        if !force { return Err(format!("{} is there already (--force)", to.display())); }
    }
    let engine = if finer { Some(sr::Engine::find().ok_or("Real-ESRGAN is not there (--help)")?) } else { None };
    let src = pdf::Book::open(from)?;
    let mut name = to.file_name().ok_or("OUT.pdf has no name")?.to_os_string();
    name.push(format!(".{}.part", std::process::id()));
    let mut draft = Draft(Some(to.with_file_name(name)));
    let part = draft.0.clone().unwrap();
    let file = std::fs::OpenOptions::new().write(true).create_new(true).open(&part).map_err(|e| format!("{}: {e}", part.display()))?;
    if tie { tied(part.clone()); }
    let by = if o.fast { None } else { with_gpu(o_gpu)? };
    let to_file = std::io::BufWriter::new(file);
    let steps = |stage, i, n| { progress(json, if stage == Stage::Look { "look" } else { "make" }, i, n); true };
    let (w, n, book, sum) = match engine {
        Some(e) => { let s = sr::Finer::new(&src, &e, below, target, |i, n| { progress(json, "sharpen", i, n); true })?; let (w, n, b) = make(&s, to_file, &o, steps)?; (w, n, b, Some(s.sum)) }
        None => { let (w, n, b) = make(&src, to_file, &o, steps)?; (w, n, b, None) }
    };
    w.into_inner().map_err(|e| e.to_string())?.sync_all().map_err(|e| e.to_string())?;
    std::fs::rename(&part, to).map_err(|e| format!("{}: {e}", to.display()))?;
    draft.0 = None;
    // counted from 1 for people
    let from_one = |l: &[usize]| l.iter().map(|i| (i + 1).to_string()).collect::<Vec<_>>().join(", ");
    let scans = src.papers().len();
    if json {
        let b = book.map_or(String::new(), |b| format!(",\"size\":{},\"dpi\":{:.0},\"scale\":{:.3},\"odd_splits\":[{}],\"hands\":[{}]", quoted(b.size), b.dpi, b.scale, from_one(&b.odd_splits), from_one(&b.hands)));
        println!("{{\"event\":\"result\",\"out\":{},\"scans\":{scans},\"pages\":{n}{b},\"gpu\":{}{}}}", quoted(&to.to_string_lossy()), by.map_or("null".into(), |g| quoted(&g)), sum.map_or(String::new(), |s| format!(",\"sr\":{{\"used\":[{}],\"refused\":[{}],\"error\":{}}}", from_one(&s.used), from_one(&s.refused), s.error.map_or("null".into(), |e| quoted(&e)))));
    } else {
        eprintln!("{scans} scans, {n} pages: {}", to.display());
        if let Some(g) = by { eprintln!("the grain smoothed by {g}"); }
        if let Some(s) = sum {
            eprintln!("made finer: {} scans", s.used.len());
            if !s.refused.is_empty() { eprintln!("left as they were, a glyph would have changed: {}", from_one(&s.refused)); }
            if let Some(e) = s.error { eprintln!("the others stay as they were: {e}"); }
        }
        if let Some(b) = book {
            eprintln!("{} at {:.0} dpi", b.size.to_uppercase(), b.dpi);
            if !b.odd_splits.is_empty() { eprintln!("scans parted otherwise than those about them, to be looked at: {}", from_one(&b.odd_splits)); }
            if !b.hands.is_empty() { eprintln!("pages with a hand on the print: {}", from_one(&b.hands)); }
        }
    }
    Ok(())
}
fn main() {
    let a: Vec<OsString> = std::env::args_os().skip(1).collect();
    let said = a.iter().position(|a| a == "--").map_or(&a[..], |i| &a[..i]);
    if a.is_empty() || said.iter().any(|a| a == "--help" || a == "-h") { println!("{HELP}"); return; }
    if said.iter().any(|a| a == "--version") { println!("datspin-scan {}", env!("CARGO_PKG_VERSION")); return; }
    let json = said.iter().any(|a| a == "--json");
    let word = a[0].to_string_lossy().into_owned();
    if ["text", "pictures"].contains(&&word[..]) {
        if let Err(e) = words(&word, &a[1..], json) {
            if json { println!("{{\"event\":\"error\",\"message\":{},\"without_text\":[{}]}}", quoted(&e.why), e.bare.iter().map(|p| (p + 1).to_string()).collect::<Vec<_>>().join(",")); } else { eprintln!("datspin-scan: {}", e.why); }
            std::process::exit(1);
        }
        return;
    }
    if let Err(e) = if ["images", "rows", "upscale", "guard"].contains(&&word[..]) { other(&word, &a[1..], json) } else { run(&a, json) } {
        if json { println!("{{\"event\":\"error\",\"message\":{}}}", quoted(&e)); } else { eprintln!("datspin-scan: {e}"); }
        std::process::exit(1);
    }
}
