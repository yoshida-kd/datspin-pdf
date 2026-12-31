//! PDFS=a file with paths: `cargo test --release corpus -- --ignored --nocapture`. Marks, a page less, numbers and smaller
//! pictures on each of them: does it still open, and does the page look as before?
use crate::pdf::{Api, Doc, Leaf, Pic};
use crate::{marks, press, tidy};

fn off(a: &Pic, b: &Pic, by: u32) -> usize { if (a.w, a.h) != (b.w, b.h) { return usize::MAX; } a.px.iter().zip(&b.px).filter(|(p, q)| [16, 8, 0].iter().any(|s| (**p >> s & 255).abs_diff(**q >> s & 255) > by)).count() }
fn look(api: &Api, b: &[u8], p: usize) -> Result<(usize, Pic), String> {
    let d = Doc::of_bytes(api, b.to_vec()).map_err(|_| "does not open")?;
    let z = d.size(p);
    let k = 600. / z.0.max(z.1);
    Ok((unsafe { (api.FPDF_GetPageCount)(d.doc) } as usize, d.draw(p, ((z.0 * k) as usize).max(1), ((z.1 * k) as usize).max(1), &[]).ok_or("draw")?))
}
#[test]
#[ignore]
fn corpus() {
    let _alone = crate::pdf::alone();
    let api = Api::here();
    let mut good = 0;
    for f in std::fs::read_to_string(std::env::var("PDFS").unwrap()).unwrap().lines() {
        let step = std::cell::Cell::new("");
        let one = || -> Result<(), String> {
            let b = std::fs::read(f).map_err(|e| e.to_string())?;
            step.set("open");
            let (n, first) = look(&api, &b, 0)?;
            step.set("forms");
            let _ = crate::forms::find(&b);
            step.set("marks");
            let z = Doc::of_bytes(&api, b.clone()).map_err(|_| "open")?.size(0);
            let c = |s: &str| -> marks::Change { serde_json::from_str(&format!(r##"{{"page":0,"w":{},"h":{},{s}}}"##, z.0, z.1)).unwrap() };
            let add = c(r##""add":[{"t":"ink","p":[5,5,9,9,12,5],"w":1,"c":"#e0312d","s":"x","m":"D:20260101000000Z"}]"##);
            match marks::write(b.clone(), &[add], crate::marking::NOTO) {
                Ok(m) => { let (k, q) = look(&api, &m, 0)?; if k != n { return Err(format!("pages {n} -> {k}")); } let o = off(&first, &q, 60); if o > 900 { return Err(format!("page 1 looks different: {o}")); } if o == 0 { return Err("the mark is not seen".into()); } }
                Err(e) if e == "protected" || e == "damaged" || e.starts_with("read") => {}
                Err(e) => return Err(e),
            }
            if n > 1 {
                step.set("a page less");
                let was = look(&api, &b, 1)?.1;
                let l: Vec<Leaf> = (1..n).map(|page| Leaf { src: 0, page, turn: 0, cut: [0.; 4] }).collect();
                let new = crate::pdf::build(&api, &[f.into()], &l)?;
                let new = tidy::tidy(&new, &tidy::Plan { labels: None, removed: true, added: vec![] })?;
                let (k, q) = look(&api, &new, 0)?;
                if k != n - 1 { return Err(format!("pages {n} -> {k}")); }
                let o = off(&was, &q, 20);
                if o > 0 { return Err(format!("page 2 looks different: {o}")); }
            }
            step.set("numbers");
            // the program does these after PDFium wrote the file, or when its table is right
            let b = if marks::whole_file(&b) { b } else { println!("  not sound: {f}"); Doc::of_bytes(&api, b).map_err(|_| "open")?.copy().ok_or("copy")? };
            match press::number(&b, press::Numbers { place: 1, form: 0, skip: 0, from: 1 }, &[], crate::marking::NOTO) {
                Ok(m) => { if let Ok(d) = std::env::var("TO") { std::fs::write(format!("{d}/{}", std::path::Path::new(f).file_name().unwrap().to_string_lossy()), &m).unwrap(); } let (k, q) = look(&api, &m, 0)?; if k != n { return Err(format!("pages {n} -> {k}")); } let o = off(&first, &q, 60); if o > 900 || o == 0 { return Err(format!("page 1: {o}")); }
                    // the other pages, some of them: the number and nothing else
                    for p in (1..n).step_by((n / 6).max(1)) { let o = off(&look(&api, &b, p)?.1, &look(&api, &m, p)?.1, 60); if o > 900 { return Err(format!("page {}: {o}", p + 1)); } } }
                Err(e) => println!("  number: {e}: {f}"),
            }
            step.set("smaller");
            match press::lighter(&b, press::LEVELS[0]) {
                Ok(m) => { let (k, q) = look(&api, &m, 0)?; if k != n { return Err(format!("pages {n} -> {k}")); } let o = off(&first, &q, 90); if o * 300 > first.px.len() { return Err(format!("page 1 looks different: {o}")); } }
                Err(e) => println!("  smaller: {e}: {f}"),
            }
            Ok(())
        };
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(one)) { Ok(Ok(())) => good += 1, Ok(Err(e)) => println!("! {}: {e}: {f}", step.get()), Err(_) => println!("PANIC {}: {f}", step.get()) }
    }
    println!("{good} good");
}
/// PDFS=a file with paths, ROUNDS: the same files with bytes changed at random. Nothing may panic, hang or eat the memory.
#[test]
#[ignore]
fn broken() {
    let _alone = crate::pdf::alone();
    let api = Api::here();
    let rounds: u64 = std::env::var("ROUNDS").map_or(20, |v| v.parse().unwrap());
    let mut r = 0x9e37_79b9_7f4a_7c15u64 ^ std::env::var("SEED").map_or(0, |v| v.parse().unwrap());
    let mut dice = |n: usize| { r ^= r << 13; r ^= r >> 7; r ^= r << 17; (r >> 11) as usize % n.max(1) };
    let mut done = 0;
    for f in std::fs::read_to_string(std::env::var("PDFS").unwrap()).unwrap().lines() {
        let Ok(whole) = std::fs::read(f) else { continue };
        for k in 0..rounds {
            let mut b = whole.clone();
            for _ in 0..1 + dice(12) {
                let i = dice(b.len());
                match dice(6) {
                    0 => b[i] = dice(256) as u8,
                    // figures: numbers of objects, lengths, places
                    1 => if let Some(j) = (i..b.len()).find(|j| b[*j].is_ascii_digit()) { b[j] = b'0' + dice(10) as u8; },
                    2 => { let j = (i + dice(200)).min(b.len()); b.drain(i..j); }
                    3 => { let (j, n) = (dice(b.len()), dice(200)); let part: Vec<u8> = b[j..(j + n).min(b.len())].to_vec(); b.splice(i..i, part); }
                    4 => if let Some(j) = (i..b.len().saturating_sub(4)).find(|j| b[*j..].starts_with(b" 0 R")) { if j > 0 { b[j - 1] = b'0' + dice(10) as u8; } },
                    _ => if dice(8) == 0 { b.truncate(i.max(100)); },
                }
                if b.len() < 50 { break; }
            }
            let t = std::time::Instant::now();
            let step = std::cell::Cell::new("");
            let one = || {
                step.set("forms"); let _ = crate::forms::find(&b);
                step.set("marks"); let _ = marks::write(b.clone(), &[serde_json::from_str(r##"{"page":0,"w":600,"h":800,"add":[{"t":"note","x":5,"y":5,"c":"#e0312d","s":"x","m":"D:20260101000000Z"}],"remove":[0]}"##).unwrap()], crate::marking::NOTO);
                step.set("smaller"); let _ = press::lighter(&b, press::LEVELS[2]);
                step.set("numbers"); let _ = press::number(&b, press::Numbers { place: 1, form: 0, skip: 0, from: 1 }, &[], crate::marking::NOTO);
                step.set("tidy"); let _ = tidy::tidy(&b, &tidy::Plan { labels: Some(vec!["i".into()]), removed: true, added: vec![] });
                step.set("black"); let _ = crate::blackout::out(&api, b.clone(), &[(0, [0.2, 0.2, 0.5, 0.3])]);
            };
            let bad = std::panic::catch_unwind(std::panic::AssertUnwindSafe(one)).is_err();
            if bad || t.elapsed().as_secs_f64() > 4. { println!("{} {} after {:.1} s: {f} round {k}", if bad { "PANIC" } else { "SLOW" }, step.get(), t.elapsed().as_secs_f64()); std::fs::write(format!("work/black/bad/{done}.pdf"), &b).unwrap(); }
            done += 1;
        }
    }
    println!("{done} done");
}
