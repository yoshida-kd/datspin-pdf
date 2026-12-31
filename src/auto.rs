//! Saving by itself (the user, 2026-12-29): a moment after the pen rests the file has what was written. The window goes on with the
//! file as it was opened and all that was done since, so that everything can still be undone; a copy of that first state is kept
//! beside the settings for whoever reads the file again meanwhile (the helpers, a tab one comes back to). All the work is done on
//! a thread of its own: the pen never waits for it.
//! In steps: the copy is made; the engine reads it from then on and lets go of the file (Windows gives no file away that somebody
//! holds); then the file is replaced as often as it is needed.
//! A switch beside the tabs, for each file: on for notes, off for PDFs until it is switched (the user, 2026-12-29).
//! Not by itself: what is to be blacked out, edited pages, protected files, the PDF as Zotero got it.
use super::*;
use crate::marking::{Draft, Marking};
use std::sync::mpsc::Receiver;

const REST: Duration = Duration::from_millis(800);
const MOST: Duration = Duration::from_secs(5);
/// In a folder of a service, which sends the whole file each time; on Android another program is given all of it.
const FAR: (Duration, Duration) = (Duration::from_secs(3), Duration::from_secs(20));
type Stamp = Option<(std::time::SystemTime, u64)>;
/// One on its way: the file, what it will have, where the copy of the first state is.
/// key: None while it is only the copy.
pub struct Going { path: PathBuf, key: Option<u64>, items: HashMap<u64, std::sync::Arc<Mark>>, base: PathBuf, told: Receiver<Result<Stamp, String>> }
use crate::marks::Mark;
/// The copy of the first state; it goes when it is needed no more.
pub struct Base(pub PathBuf);
impl Drop for Base { fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); } }

fn base_place() -> Option<PathBuf> {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let d = kept_file()?.parent()?.join("unsaved");
    std::fs::create_dir_all(&d).ok()?;
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // what a crash left
    if n == 0 { for f in std::fs::read_dir(&d).ok()?.flatten() { if f.file_name().to_string_lossy().starts_with("base-") && f.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|t| t.as_secs() > 3 * 86_400) { let _ = std::fs::remove_file(f.path()); } } }
    Some(d.join(format!("base-{}-{n}.pdf", std::process::id())))
}
impl Marking {
    pub fn key(&self) -> u64 { use std::hash::Hasher; let mut h = std::hash::DefaultHasher::new(); self.trace(&mut h); h.finish() }
    /// All that was done is in the file already.
    pub fn filed_now(&self) -> bool { self.filed.as_ref().is_some_and(|f| f.0 == self.key()) }
    /// Is there something the file has not? (All undone after it was filed is such a thing, too.)
    pub fn pending(&self) -> bool { if self.filed.is_some() { !self.filed_now() } else { self.dirty() } }
}
impl App {
    /// Something is not in the file yet.
    pub fn pending(&self) -> bool { self.m.pending() || self.e.as_ref().is_some_and(editing::Editing::dirty) }
    /// The file as this window knows it: the copy, once the file itself has more.
    pub fn source(&self) -> Option<PathBuf> { self.m.base.as_ref().map(|b| b.0.clone()).or_else(|| self.doc.as_ref().map(|d| d.path.clone())) }
    /// The switch in the strip, for each file by itself.
    pub fn auto_on(&self) -> bool { self.lay.auto.unwrap_or(self.is_note() || test::on() && std::env::var_os("DATSPIN_AUTO").is_some()) }
    /// Can it be switched here?
    pub fn auto_offered(&self) -> bool { self.doc.is_some() && self.e.is_none() && self.p.is_none() && !self.m.locked && self.word.is_none() && !self.doc.as_ref().is_some_and(|d| d.zot.as_ref().is_some_and(|z| z.first) && !self.agreed.contains(&d.path)) }
    fn auto_may(&self) -> bool {
        self.auto_on()
            && self.e.is_none() && !self.m.locked && self.word.is_none() && !self.m.no_auto && !self.blacks() && self.blacking.is_none()
            && self.doc.as_ref().is_some_and(|d| !d.sheets.is_empty() && !(d.zot.as_ref().is_some_and(|z| z.first) && !self.agreed.contains(&d.path)))
    }
    fn auto_pace(&self) -> (Duration, Duration) { if self.doc.as_ref().is_some_and(|d| shelf::cloudy(&d.path)) || cfg!(target_os = "android") && !self.is_note() { FAR } else { (REST, MOST) } }
    /// When something is to be saved next.
    pub fn auto_next(&self) -> Option<Instant> { let (rest, most) = self.auto_pace(); self.m.stir.filter(|_| self.auto.is_none() && self.auto_may()).map(|(_, first, last)| (last + rest).min(first + most)) }
    /// Is the person to be told that something is not saved? Not while it is on its way by itself (the user, 2026-12-30: the dot came and went).
    pub fn told_unsaved(&self) -> bool { self.pending() && !(self.auto_may() && self.e.is_none()) }
    /// At each turn of the loop. now: without waiting for a rest.
    pub fn auto_save(&mut self, now: bool) {
        self.auto_take(false);
        if self.auto.is_some() || !self.m.pending() || self.m.typing() || !matches!(self.inking(), None) || !self.auto_may() { return; }
        let key = self.m.key();
        if self.m.filed.as_ref().is_some_and(|f| f.0 == key) { self.m.stir = None; return; }
        let t = Instant::now();
        let (was, first, last) = self.m.stir.unwrap_or((key, t, t));
        let last = if was == key { last } else { t };
        self.m.stir = Some((key, first, last));
        let (rest, most) = self.auto_pace();
        if !now && last.elapsed() < rest && first.elapsed() < most { return; }
        if self.m.base.is_none() { self.auto_copy(); return; }
        // the engine is still changing over
        if self.m.apart != Some(true) { return; }
        self.m.stir = None;
        let (Some((path, seen)), Some(base)) = (self.doc.as_ref().map(|d| (d.path.clone(), d.stamp)), self.m.base.as_ref().map(|b| b.0.clone())) else { return };
        let (drafts, blanks, held) = (self.drafts(), self.m.forms.changed(), self.m.held.take());
        let (tell, told) = channel();
        let (proxy, file, source) = (self.proxy.clone(), path.clone(), base.clone());
        // the first state goes through the thread and stays at hand
        self.m.held = Some(std::thread::spawn(move || {
            let bytes = held.and_then(|h| h.join().ok().flatten()).or_else(|| std::fs::read(source).ok());
            let run = || -> Result<Stamp, String> {
                let b = bytes.as_ref().ok_or("read")?;
                let b = if blanks.is_empty() { b.clone() } else { crate::forms::fill(b.clone(), &blanks, marking::NOTO)? };
                let l: Vec<crate::marks::Change> = drafts.into_iter().map(Draft::change).collect();
                let b = if l.is_empty() { b } else { crate::marks::write(b, &l, marking::NOTO)? };
                if stamp(&file) != seen { return Err("changed".into()); }
                marking::put(&file, &b).map_err(|e| e.to_string())?;
                // and to where it came from; if it is not taken there, that is told (auto_refused)
                #[cfg(target_os = "android")]
                droid::kept(&file);
                Ok(stamp(&file))
            };
            let _ = tell.send(run());
            if let Some(p) = proxy.get() { let _ = p.send_event(()); }
            bytes
        }));
        self.auto = Some(Going { path, key: Some(key), items: self.m.arcs(), base, told });
    }
    /// Android: the program a file belongs to did not take it. What was written is here only: by hand from now on, that asks where to.
    #[cfg(target_os = "android")]
    pub fn auto_refused(&mut self, p: &Path) {
        self.auto_take(true);
        let Some(i) = self.tab_of(p) else { return };
        let m = if i == self.tab { Some(&mut self.m) } else { self.tabs[i].parts().1 };
        if let Some(m) = m { (m.no_auto, m.filed) = (true, None); }
        self.message = tr("元の場所には自動で保存できませんでした。「上書き保存」か「別名で保存」で保存先を選んでください。").into();
        self.name_window();
        self.wake();
    }
    /// The first step: the state from before the marks, beside the settings.
    fn auto_copy(&mut self) {
        let (Some(path), Some(base), held) = (self.doc.as_ref().map(|d| d.path.clone()), base_place(), self.m.held.take()) else { return };
        let (tell, told) = channel();
        let (proxy, source, copy) = (self.proxy.clone(), path.clone(), base.clone());
        let seen = self.doc.as_ref().and_then(|d| d.stamp);
        self.m.held = Some(std::thread::spawn(move || {
            let bytes = held.and_then(|h| h.join().ok().flatten()).or_else(|| std::fs::read(source).ok());
            let run = || -> Result<Stamp, String> { let mut f = crate::keeping::mine(&copy).ok_or("copy")?; std::io::Write::write_all(&mut f, bytes.as_ref().ok_or("read")?).map_err(|e| e.to_string())?; Ok(seen) };
            let _ = tell.send(run());
            if let Some(p) = proxy.get() { let _ = p.send_event(()); }
            bytes
        }));
        self.auto = Some(Going { path, key: None, items: HashMap::new(), base, told });
    }
    /// The engine reads the copy from now on.
    pub fn auto_part(&mut self) {
        let Some(p) = self.source() else { return };
        self.m.apart = Some(false);
        self.engine.open(self.gen, p, self.word.clone(), None, self.lay.spin);
        self.engine_hides();
        if self.find.on { self.seek(); }
        self.wake();
    }
    /// What the tab was left with is being written.
    pub fn auto_for(&self, i: usize) -> bool { self.auto.as_ref().is_some_and(|g| g.key.is_some() && self.tab_of(&g.path) == Some(i)) }
    /// What the thread has to tell. wait: until it is done.
    pub fn auto_take(&mut self, wait: bool) {
        let Some(g) = &self.auto else { return };
        let r = if wait { g.told.recv().unwrap_or(Err("thread".into())) } else { match g.told.try_recv() { Ok(r) => r, Err(std::sync::mpsc::TryRecvError::Empty) => return, Err(_) => Err("thread".into()) } };
        let g = self.auto.take().unwrap();
        let Some(i) = self.tab_of(&g.path) else { let _ = std::fs::remove_file(&g.base); return };
        let (doc, m) = if i == self.tab { (self.doc.as_mut(), Some(&mut self.m)) } else { self.tabs[i].parts() };
        let (Some(d), Some(m)) = (doc, m) else { return };
        match r {
            Ok(s) => match g.key {
                Some(k) => { d.stamp = s; m.filed = Some((k, g.items)); self.shelf_stale(); }
                None => { m.base = Some(Base(g.base)); m.apart = Some(true); if i == self.tab { self.auto_part(); } }
            },
            // somebody else wrote it: both are kept, if it can be
            Err(e) if e == "changed" && i == self.tab && whole(&g.path) && self.auto_merge() => {}
            Err(e) => {
                let (_, Some(m)) = (if i == self.tab { (None, Some(&mut self.m)) } else { self.tabs[i].parts() }) else { return };
                // from now on as before: by hand, and with a question when it is closed
                m.no_auto = true;
                if g.key.is_none() { let _ = std::fs::remove_file(&g.base); }
                if e != "changed" { self.message = tr("自動では保存できませんでした。「上書き保存」で保存してください。").into(); }
            }
        }
        self.name_window();
        self.wake();
    }
    /// The file was written on another machine (or by another window) while this one has marks, too: the file is read again and ours are
    /// put on it, those it has already left out. Nothing of either is lost; what was taken away here is there again. false: not this way.
    pub fn auto_merge(&mut self) -> bool {
        if !(self.is_note() || self.auto_on()) || self.m.locked || self.word.is_some() || self.e.is_some() || self.p.is_some() || self.m.typing() || self.m.pad.open || self.inking().is_some() || self.m.forms.dirty() || self.blacks() { return false; }
        let Some(path) = self.doc.as_ref().map(|d| d.path.clone()) else { return false };
        // the first state: the copy, or what was read when the pen was taken
        let first = match &self.m.base { Some(b) => std::fs::read(&b.0).ok(), None => self.m.held.take().and_then(|h| h.join().ok().flatten()) };
        let same = first.as_ref().and_then(|b| crate::marks::made(b).ok()).zip(std::fs::read(&path).ok().and_then(|b| crate::marks::made(&b).ok()));
        if self.m.base.is_none() { self.m.held = Some(std::thread::spawn(move || first)); }
        let Some(((was, _), (pages, there))) = same else { return false };
        let ours = self.m.all_made();
        // something else is printed there now: our marks would lie on the wrong words
        if ours.iter().any(|o| pages.get(o.0).is_none_or(|p| was.get(o.0) != Some(p))) { return false; }
        let ours: Vec<(usize, Mark)> = ours.into_iter().filter(|o| !there.contains(o)).collect();
        let (some, gone) = (!ours.is_empty(), self.m.took_away());
        let (place, tool, by) = (self.here(), self.m.tool, self.m.by_pen);
        self.m.anew(false);
        self.again(path, place);
        (self.m.on, self.m.tool, self.m.by_pen) = (true, tool, by);
        self.bring_back(ours, vec![], vec![]);
        self.message = if gone { tr("ほかの端末での書き込みと合わせました。こちらで消したものは戻っています。") } else if some { tr("ほかの端末での書き込みと合わせました。") } else { tr("ほかの端末で書いたものを読み込みました。") }.into();
        self.wake();
        true
    }
    /// Before the file is left: what is not in it yet goes there now. The engine is without a file afterwards (true) if it had to be.
    pub fn auto_leave(&mut self) -> bool {
        self.auto_take(true);
        if !self.m.pending() || !self.auto_may() { return false; }
        self.commit();
        if self.m.base.is_none() { self.auto_copy(); self.auto_take(true); }
        if self.m.base.is_none() { return false; }
        self.engine.close();
        self.m.apart = Some(true);
        self.auto_save(true);
        true
    }
    /// The same, and it is waited for.
    pub fn auto_end(&mut self) { if self.auto_leave() { self.auto_take(true); self.auto_part(); } }
    /// For what needs the file itself (editing its pages, turning): it is read again with what was written. Undoing ends here.
    pub fn auto_settle(&mut self) {
        if !self.m.dirty() && self.m.filed.is_none() || !self.auto_may() { return; }
        self.auto_end();
        if !self.m.filed_now() { return; }
        let Some(p) = self.doc.as_ref().map(|d| d.path.clone()) else { return };
        let place = self.here();
        self.m.anew(true);
        self.again(p, place);
    }
}
