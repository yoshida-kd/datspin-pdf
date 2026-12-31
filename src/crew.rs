//! Helpers for drawing: PDFium works on one page at a time in a program, so when scrolling is faster than it, this program
//! starts itself a few times more (`--draw`), without a window. They take pages from the same desk as the engine and send
//! the pictures back through a pipe. None is there at the start, and none stays once there is nothing to draw.
use crate::pdf::{Api, Desk, Doc, News, Pic};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc::Sender, Arc, Condvar, Mutex};
use std::time::Duration;

const IDLE: Duration = Duration::from_secs(4);
#[derive(Serialize, Deserialize, Clone)]
pub struct Task { pub lib: PathBuf, pub path: PathBuf, pub password: Option<String>, pub spin: u8 }
/// Those at work. closed: the document they have was let go.
#[derive(Default)]
pub struct Crew { of: Mutex<(u64, Vec<Child>)> }
impl Crew {
    pub fn here(&self) -> bool { !self.of.lock().unwrap().1.is_empty() }
    /// All go, and their hold on the file with them.
    pub fn dismiss(&self) { let mut c = self.of.lock().unwrap(); c.0 += 1; for mut p in c.1.drain(..) { let _ = p.kill(); let _ = p.wait(); } }
}
/// DATSPIN_ALONE: none, to compare.
pub fn how_many() -> usize { if std::env::var_os("DATSPIN_ALONE").is_some() { return 0; } std::thread::available_parallelism().map_or(1, usize::from).saturating_sub(1).min(5) }

pub fn call(crew: &Arc<Crew>, desk: &Arc<(Mutex<Desk>, Condvar)>, news: &Sender<News>, wake: &Arc<dyn Fn() + Send + Sync>, task: &Task, gen: u64) {
    let (Ok(me), Ok(line)) = (std::env::current_exe(), serde_json::to_string(task)) else { return };
    let mut c = crew.of.lock().unwrap();
    if !c.1.is_empty() { return; }
    c.0 += 1;
    let turn = c.0;
    for _ in 0..how_many() {
        let mut p = Command::new(&me);
        p.arg("--draw").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut p, 0x0800_0000 | 0x4000);      // no console; below the window's own work
        let Ok(mut p) = p.spawn() else { return };
        let (Some(mut to), Some(from)) = (p.stdin.take(), p.stdout.take()) else { let _ = p.kill(); return };
        let id = p.id();
        c.1.push(p);
        let (crew, desk, news, wake, line) = (crew.clone(), desk.clone(), news.clone(), wake.clone(), line.clone());
        std::thread::spawn(move || {
            let mut from = BufReader::with_capacity(1 << 16, from);
            if writeln!(to, "{line}").is_ok() {
                // until nothing is wanted for a while, or the document is another
                while let Some((job, hide)) = next(&desk, &crew, turn) {
                    let (kind, page, w, h, of) = job;
                    let pic = ask(&mut to, &mut from, page, w, h, &hide);
                    desk.0.lock().unwrap().now.retain(|n| *n != (kind, page, w, h));
                    let Some(pic) = pic else { break };
                    let _ = news.send(match kind { Kind::Page => News::Page { gen, page, pic, turn: of }, Kind::Thumb => News::Thumb { gen, page, pic }, Kind::Tile => News::Tile { src: 0, page, pic } });
                    wake();
                }
            }
            drop(to);
            let mut c = crew.of.lock().unwrap();
            if c.0 == turn { if let Some(k) = c.1.iter().position(|p| p.id() == id) { let mut p = c.1.remove(k); let _ = p.kill(); let _ = p.wait(); } }
        });
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Page, Thumb, Tile }
type Job = (Kind, usize, usize, usize, u64);
fn next(desk: &(Mutex<Desk>, Condvar), crew: &Crew, turn: u64) -> Option<(Job, Vec<usize>)> {
    let mut d = desk.0.lock().unwrap();
    loop {
        if crew.of.try_lock().is_ok_and(|c| c.0 != turn) { return None; }
        if let Some((k, p, w, h)) = d.take_any() {
            let hide = if k == Kind::Thumb { vec![] } else { d.hide.1.iter().filter(|x| x.0 == p).map(|x| x.1).collect() };
            return Some(((k, p, w, h, d.hide.0), hide));
        }
        let (e, t) = desk.1.wait_timeout(d, IDLE).unwrap();
        d = e;
        if t.timed_out() { return None; }
    }
}
fn ask(to: &mut impl Write, from: &mut impl Read, page: usize, w: usize, h: usize, hide: &[usize]) -> Option<Pic> {
    writeln!(to, "{}", serde_json::to_string(&(page, w, h, hide)).ok()?).ok()?;
    to.flush().ok()?;
    let mut ok = [0u8];
    from.read_exact(&mut ok).ok()?;
    let mut px = vec![0xff_ffffu32; w * h];
    // SAFETY: a u32 is four bytes of any value
    if ok[0] == 1 { from.read_exact(unsafe { std::slice::from_raw_parts_mut(px.as_mut_ptr().cast::<u8>(), px.len() * 4) }).ok()?; }
    Some(Pic { w, h, px })
}

/// The program as a helper: the task in the first line, then a page a line. It ends with its input.
pub fn work() {
    let mut lines = std::io::stdin().lock().lines();
    let Some(t) = lines.next().and_then(Result::ok).and_then(|l| serde_json::from_str::<Task>(&l).ok()) else { return };
    let Some(api) = Api::load(&t.lib) else { return };
    let Ok(mut doc) = Doc::open(&api, &t.path, t.password.as_deref()) else { return };
    doc.spin = t.spin;
    let mut out = std::io::stdout().lock();
    for l in lines {
        let Some((page, w, h, hide)) = l.ok().and_then(|l| serde_json::from_str::<(usize, usize, usize, Vec<usize>)>(&l).ok()) else { return };
        let r = match doc.draw(page, w, h, &hide) {
            // SAFETY: as above
            Some(p) => out.write_all(&[1]).and_then(|()| out.write_all(unsafe { std::slice::from_raw_parts(p.px.as_ptr().cast::<u8>(), p.px.len() * 4) })),
            None => out.write_all(&[0]),
        };
        if r.and_then(|()| out.flush()).is_err() { return; }
    }
}
