//! What is not saved yet is kept beside the settings, so that a crash or a power cut does not take it: marks, texts being
//! typed, form fields, the edited order of pages. The PDF itself is not touched. A record goes as soon as its changes are
//! saved or given up; one that is still there when its PDF is opened is offered. Written on a thread of its own, a moment
//! after the last change.
use super::*;
use crate::marks::Mark as Made;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::sync::mpsc::Sender;

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Record {
    pub path: String, pub stamp: Option<(std::time::SystemTime, u64)>,
    pub items: Vec<(usize, Made)>, pub gone: Vec<(usize, usize)>, pub said: Vec<(usize, usize, String)>, pub forms: Vec<(usize, String)>,
    #[serde(default)] pub edit: Option<editing::Order>,
}
/// How long after the last change it is written, and at the latest after the first one.
const REST: Duration = Duration::from_millis(700);
const MOST: Duration = Duration::from_secs(4);
type Slip = (PathBuf, Option<Record>);
#[derive(Default)]
pub struct Keeper {
    to: Option<(Sender<Slip>, std::thread::JoinHandle<()>)>,
    /// the records of this window, and the locks that say so to others
    own: HashMap<PathBuf, (PathBuf, std::fs::File)>, ever: std::collections::HashSet<PathBuf>,
    /// PDFs whose old record is to wait
    later: std::collections::HashSet<PathBuf>,
    seen: u64, fresh: Option<(u64, Instant, Instant)>, pub found: Option<(PathBuf, Record)>,
}
fn place() -> Option<PathBuf> { Some(kept_file()?.parent()?.join("unsaved")) }
/// k: 1 for a second record, beside one that waits.
fn name(p: &Path, k: u8) -> Option<PathBuf> {
    // FNV: the same in every version of the program
    let h = p.to_string_lossy().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    Some(place()?.join(format!("{h:016x}-{k}.json")))
}
fn lock(f: &Path) -> Option<std::fs::File> { let l = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(f.with_extension("lock")).ok()?; l.try_lock().is_ok().then_some(l) }
/// A record nobody works on.
fn left(p: &Path) -> Option<(PathBuf, Record)> {
    (0..2).find_map(|k| {
        let f = name(p, k)?;
        if !f.exists() { return None; }
        let _mine = lock(&f)?;
        let r: Record = serde_json::from_slice(&std::fs::read(&f).ok()?).ok()?;
        (Path::new(&r.path) == p).then_some((f, r))
    })
}
/// A new file for the user's eyes only (on Windows the folder sees to that).
pub fn mine(f: &Path) -> Option<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.create(true).truncate(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(f).ok()
}
fn away(f: &Path) { let _ = std::fs::remove_file(f); let _ = std::fs::remove_file(f.with_extension("lock")); }
pub fn waits(p: &Path) -> bool { (0..2).any(|k| name(p, k).is_some_and(|f| f.exists())) }

impl Keeper {
    fn send(&mut self, s: Slip) {
        let (to, _) = self.to.get_or_insert_with(|| {
            let (to, from) = channel::<Slip>();
            (to, std::thread::spawn(move || for (f, r) in from {
                let Some(r) = r else { away(&f); continue };
                let t = f.with_extension("new");
                // whole or not at all
                if serde_json::to_vec(&r).ok().and_then(|b| { let mut o = mine(&t)?; o.write_all(&b).ok()?; o.sync_all().ok() }).is_some() { let _ = std::fs::rename(&t, &f); }
            }))
        });
        let _ = to.send(s);
    }
    /// A change waits to be written.
    pub fn rests(&self) -> bool { self.fresh.is_some() }
    /// Everything is written; the program may end.
    pub fn finish(&mut self) { if let Some((to, t)) = self.to.take() { drop(to); let _ = t.join(); } }
}
impl App {
    /// Something is there that a crash would take.
    fn at_stake(&self) -> bool { self.pending() || self.m.drafting() }
    /// At each turn of the loop: is there something to write, or a record that is needed no more?
    pub fn protect(&mut self, now: bool) {
        if self.keeper.own.is_empty() && !self.at_stake() { return; }
        let Some(p) = self.doc.as_ref().map(|d| d.path.clone()) else { self.sweep(); return };
        self.sweep();
        if !self.at_stake() { self.keeper.fresh = None; self.keeper.seen = 0; return; }
        let mut h = std::hash::DefaultHasher::new();
        p.hash(&mut h);
        self.m.trace(&mut h);
        if let Some(e) = &self.e { e.trace(&mut h); }
        let key = h.finish();
        if key == self.keeper.seen { self.keeper.fresh = None; return; }
        let t = Instant::now();
        let (was, first, last) = self.keeper.fresh.unwrap_or((key, t, t));
        let last = if was == key { last } else { t };
        self.keeper.fresh = Some((key, first, last));
        if !now && last.elapsed() < REST && first.elapsed() < MOST { return; }
        (self.keeper.seen, self.keeper.fresh) = (key, None);
        if !self.keeper.own.contains_key(&p) {
            let Some(f) = name(&p, self.keeper.later.contains(&p).into()) else { return };
            let _ = std::fs::create_dir_all(f.parent().unwrap());
            // another window works on the same PDF and keeps its own
            let Some(l) = lock(&f) else { return };
            self.keeper.own.insert(p.clone(), (f, l));
            self.keeper.ever.insert(p.clone());
        }
        let f = self.keeper.own[&p].0.clone();
        let (items, gone, said) = self.unsaved_marks();
        let r = Record { path: p.to_string_lossy().into_owned(), stamp: self.doc.as_ref().and_then(|d| d.stamp), items, gone, said, forms: self.m.forms.values(), edit: self.e.as_ref().and_then(|e| e.order()) };
        self.keeper.send((f, Some(r)));
    }
    /// Records of PDFs that are saved, given up or closed.
    fn sweep(&mut self) {
        let done: Vec<PathBuf> = self.keeper.own.keys().filter(|p| match self.tab_of(p) { Some(i) if i == self.tab => !self.at_stake(), Some(i) => !self.tabs[i].dirty(), None => true }).cloned().collect();
        for p in done { if let Some((f, _lock)) = self.keeper.own.remove(&p) { self.keeper.send((f, None)); } }
    }
    pub fn keeper_ends(&mut self) { self.sweep(); self.keeper.finish(); }
    /// The PDF has been opened: is there something of it from before?
    pub fn look_for_left(&mut self) {
        let Some(p) = self.doc.as_ref().map(|d| d.path.clone()) else { return };
        if self.at_stake() || self.m.locked || self.keeper.ever.contains(&p) || self.keeper.later.contains(&p) { return; }
        if let Some(x) = left(&p) { self.keeper.found = Some(x); self.ask = Some((Ask::Left, Field::default())); self.wake(); }
    }
    /// yes: brought back; None: it goes; no: it waits.
    pub fn take_left(&mut self, yes: Option<bool>) {
        let Some((f, r)) = self.keeper.found.take() else { return };
        let Some(d) = &self.doc else { return };
        let (p, same) = (d.path.clone(), d.stamp == r.stamp);
        match yes {
            Some(false) => { self.keeper.later.insert(p); return; }
            None => { self.keeper.ever.insert(p); self.keeper.send((f, None)); return; }
            Some(true) => {}
        }
        // this window's from now on; written again with the next look
        if let Some(l) = lock(&f) { self.keeper.own.insert(p.clone(), (f, l)); }
        self.keeper.ever.insert(p);
        let first = r.items.iter().map(|i| i.0).min();
        if self.lay.spin != 0 { self.act_look(Do::Spin(0)); }
        if same { self.bring_back(r.items, r.gone, r.said); self.m.forms.put_later(r.forms); self.form_come(); } else { self.bring_back(r.items, vec![], vec![]); }
        if let (Some(o), true) = (r.edit, same) { self.bring_order(o); }
        else if let Some(i) = first { self.jump(&Goes::Page(i, None)); }
        self.message = if same { tr("保存していなかった分を戻しました。残すには保存してください。") } else { tr("ファイルが前と変わっているので、足した書き込みだけを戻しました。") }.into();
        self.name_window();
        self.wake();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_record_comes_back_as_it_was() {
        let m: Made = serde_json::from_str(r##"{"t":"ink","p":[1.25,2.5,3.1,4.0],"w":1.5,"v":[1.0,2.0],"c":"#e0312d","s":"x"}"##).unwrap();
        let r = Record { path: "/a/日本.pdf".into(), stamp: Some((std::time::SystemTime::now(), 7)), items: vec![(3, m)], gone: vec![(1, 2)], said: vec![(0, 1, "言葉".into())], forms: vec![(4, "値".into())], edit: None };
        let b: Record = serde_json::from_slice(&serde_json::to_vec(&r).unwrap()).unwrap();
        assert!(b.stamp == r.stamp && b.items == r.items && b.gone == r.gone && b.said == r.said && b.forms == r.forms && b.path == r.path);
    }
}
