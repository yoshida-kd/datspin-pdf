//! The shelf: what the window shows while no PDF is open. A folder of the person's own, the PDFs and notes in it with their first
//! pages; what was used last; what has a star. The folder may be one that OneDrive, Google Drive, Dropbox or another service keeps the
//! same on several machines: for us it is a folder as any other, sending and fetching is their work. A file that is not on this machine
//! yet is shown by its name only: to look into it would fetch it.
//! Looking through folders and making pictures is done on other threads, and not at all when the program is started with a PDF.
use super::*;

const LEFT: f64 = 232.;
const CARD: f64 = 176.;
const MANY: usize = 30_000;
/// How often the folders are looked through while they are seen.
const LOOK: Duration = Duration::from_secs(20);

pub struct Item { pub path: PathBuf, name: String, find: Vec<char>, when: std::time::SystemTime, /* something of it was not saved */ left: bool, away: bool, inside: bool, /* where its words are kept */ words: Option<PathBuf> }
#[derive(Clone, PartialEq, Default)]
pub enum At { #[default] Recent, Stars, Notes, All, Dir(PathBuf) }
/// What a look through the folders found. todo: files whose words are not kept yet.
pub struct Found { todo: Vec<PathBuf>, items: Vec<Item>, dirs: Vec<(PathBuf, usize)>, clouds: Vec<(&'static str, PathBuf)> }
#[derive(Default)]
pub struct Shelf {
    items: Vec<Item>, dirs: Vec<(PathBuf, usize)>, pub clouds: Vec<(&'static str, PathBuf)>, at: At, y: f64, tall: f64, pub field: Field, pub typing: bool,
    /// by path: when the file was written that it is of, the picture, None: there is none
    covers: HashMap<PathBuf, (std::time::SystemTime, Option<Pic>)>, wide: usize,
    pub sketch: marking::Sketch,
    /// one of the files was written while the folders are being looked through: once more
    pub stale: bool,
    told: Option<Receiver<Found>>, pub looked: Option<Instant>, shown: Vec<usize>, menu: Option<(usize, i32, i32)>, pub naming: Option<PathBuf>,
    /// files whose words are still to be read, how many there were; what is being looked for in them, and what was found
    todo: Vec<PathBuf>, all: usize, reading: bool, asks: std::sync::Arc<std::sync::atomic::AtomicU64>, seek: Option<Receiver<(u64, HashMap<PathBuf, (usize, usize)>)>>, hits: HashMap<PathBuf, (usize, usize)>,
}
/// Is it only a name yet, its bytes still at the service?
#[cfg(windows)]
fn away(m: &std::fs::Metadata) -> bool { use std::os::windows::fs::MetadataExt; m.file_attributes() & (0x1000 | 0x4_0000 | 0x40_0000) != 0 }
/// macOS: the file is there, its bytes are not (SF_DATALESS).
#[cfg(target_os = "macos")]
fn away(m: &std::fs::Metadata) -> bool { use std::os::macos::fs::MetadataExt; m.st_flags() & 0x4000_0000 != 0 }
#[cfg(not(any(windows, target_os = "macos")))]
fn away(_: &std::fs::Metadata) -> bool { false }
/// Google's drive of its own (G:) tells nothing about single files: all of them count as not here.
#[cfg(windows)]
fn streamed(p: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetVolumeInformationW;
    let Some(std::path::Component::Prefix(d)) = p.components().next() else { return false };
    let root: Vec<u16> = d.as_os_str().encode_wide().chain([b'\\'.into(), 0]).collect();
    let mut name = [0u16; 64];
    // SAFETY: a text that ends in 0, and room for the answer with its length
    let ok = unsafe { GetVolumeInformationW(root.as_ptr(), name.as_mut_ptr(), 64, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), 0) } != 0;
    ok && String::from_utf16_lossy(&name).starts_with("Google Drive")
}
#[cfg(not(windows))]
fn streamed(_: &Path) -> bool { false }
/// The folders of the services on this machine.
fn clouds() -> Vec<(&'static str, PathBuf)> {
    let mut l: Vec<(&'static str, PathBuf)> = vec![];
    let mut put = |n: &'static str, p: PathBuf| if p.is_dir() && !l.iter().any(|x| x.1 == p) { l.push((n, p)); };
    for v in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] { if let Some(p) = std::env::var_os(v) { put("OneDrive", p.into()); } }
    #[cfg(windows)]
    for d in 'D'..='Z' { for n in ["\u{30de}\u{30a4}\u{30c9}\u{30e9}\u{30a4}\u{30d6}", "My Drive"] { let p = PathBuf::from(format!("{d}:\\{n}")); if Path::new(&format!("{d}:\\")).is_dir() { put("Google Drive", p); } } }
    if let Some(h) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from) {
        #[cfg(target_os = "macos")]
        for (n, p) in crate::mac::clouds(&h) { put(n, p); }
        for (n, d) in [("OneDrive", "OneDrive"), ("Google Drive", "\u{30de}\u{30a4}\u{30c9}\u{30e9}\u{30a4}\u{30d6}"), ("Google Drive", "My Drive"), ("Google Drive", "Google Drive"), ("Dropbox", "Dropbox"), ("iCloud Drive", "iCloudDrive"), ("Box", "Box"), ("Nextcloud", "Nextcloud")] { put(n, h.join(d)); }
    }
    l
}
/// Is this in a folder of a service, by its name? Then it is sent away each time it is written.
pub fn cloudy(p: &Path) -> bool { p.components().any(|c| { let c = c.as_os_str().to_string_lossy(); c.starts_with("OneDrive") || cfg!(target_os = "macos") && (c == "CloudStorage" || c == "Mobile Documents") || ["\u{30de}\u{30a4}\u{30c9}\u{30e9}\u{30a4}\u{30d6}", "My Drive", "Google Drive", "Dropbox", "iCloudDrive", "Box", "Nextcloud"].contains(&&*c) }) }
fn item(p: PathBuf, m: &std::fs::Metadata, all_away: bool, inside: bool) -> Item {
    let name = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    Item { find: plain(name.chars()).0, name, when: m.modified().unwrap_or(std::time::UNIX_EPOCH), left: false, away: all_away || away(m), inside, words: words_file(&p, m), path: p }
}
fn look(root: Option<PathBuf>, more: Vec<PathBuf>) -> Found {
    let (mut items, mut count): (Vec<Item>, BTreeMap<PathBuf, usize>) = (vec![], BTreeMap::new());
    if let Some(root) = &root {
        let far = streamed(root);
        let mut todo = vec![(root.clone(), 0)];
        while let Some((d, deep)) = todo.pop() {
            let Ok(l) = std::fs::read_dir(&d) else { continue };
            if d != *root { count.entry(d.clone()).or_default(); }
            for e in l.flatten() {
                if items.len() >= MANY { break; }
                let n = e.file_name();
                if n.to_string_lossy().starts_with(['.', '~', '$']) { continue; }
                // on Windows this is what the list itself told: no file is touched
                let Ok(m) = e.metadata() else { continue };
                if m.is_dir() { if deep < 12 { todo.push((e.path(), deep + 1)); } continue; }
                if !Path::new(&n).extension().is_some_and(|x| x.eq_ignore_ascii_case("pdf")) { continue; }
                *count.entry(d.clone()).or_default() += 1;
                items.push(item(e.path(), &m, far, true));
            }
        }
        count.remove(root);
    }
    // what was used elsewhere, and notes from before there was a shelf
    let left: Vec<PathBuf> = more.iter().filter(|p| keeping::waits(p)).cloned().collect();
    for p in more { if !items.iter().any(|i| i.path == p) { if let Ok(m) = std::fs::metadata(&p) { items.push(item(p, &m, false, false)); } } }
    for i in &mut items { i.left = left.contains(&i.path); }
    let have: std::collections::HashSet<std::ffi::OsString> = words_place().and_then(|d| std::fs::read_dir(d).ok()).map(|l| l.flatten().map(|e| e.file_name()).collect()).unwrap_or_default();
    // words of files that are gone or were written since
    if !items.is_empty() { if let Some(d) = words_place() {
        let used: std::collections::HashSet<&std::ffi::OsStr> = items.iter().filter_map(|i| i.words.as_ref()?.file_name()).collect();
        for n in have.iter().filter(|n| !used.contains(&n[..])) { let _ = std::fs::remove_file(d.join(n)); }
    } }
    // the newest first: they are looked for most
    let mut l: Vec<&Item> = items.iter().filter(|i| !i.away && i.words.as_ref().and_then(|w| w.file_name()).is_some_and(|n| !have.contains(n))).collect();
    l.sort_by_key(|i| i.when);
    let todo = l.into_iter().map(|i| i.path.clone()).collect();
    Found { todo, items, dirs: count.into_iter().collect(), clouds: clouds() }
}
fn words_place() -> Option<PathBuf> { Some(kept_file()?.parent()?.join("words")) }
fn mark_of(p: &Path, m: &std::fs::Metadata, more: usize) -> Option<u64> {
    let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
    Some(format!("{}|{t}|{}|{more}", p.to_string_lossy(), m.len()).bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)))
}
fn words_file(p: &Path, m: &std::fs::Metadata) -> Option<PathBuf> { Some(words_place()?.join(format!("{:016x}.txt", mark_of(p, m, 0)?))) }
/// Files that have every one of the words, the first page with one of them, and how many pages have. The words as `plain` makes them.
fn seek(l: Vec<(PathBuf, PathBuf)>, words: &[String], stop: impl Fn() -> bool) -> HashMap<PathBuf, (usize, usize)> {
    let mut out = HashMap::new();
    for (path, at) in l {
        if stop() { break; }
        let Ok(t) = std::fs::read_to_string(at) else { continue };
        if !words.iter().all(|w| t.contains(&w[..])) { continue; }
        // the first of the pages that have most of them
        let (mut best, mut n) = ((0, 0), 0);
        for (i, p) in t.split('\u{c}').enumerate() { let k = words.iter().filter(|w| p.contains(&w[..])).count(); n += usize::from(k > 0); if k > best.1 { best = (i, k); } }
        if n > 0 { out.insert(path, (best.0, n)); }
    }
    out
}
/// Where the picture of a first page is kept.
pub fn cover_file(p: &Path, wide: usize) -> Option<PathBuf> {
    let m = std::fs::metadata(p).ok()?;
    let h = mark_of(p, &m, wide)?;
    Some(kept_file()?.parent()?.join("covers").join(format!("{h:016x}.jpg")))
}
fn day(t: std::time::SystemTime) -> String {
    let ago = t.elapsed().map_or(0, |d| d.as_secs());
    match ago { 0..=59 => tr("たった今").into(), 60..=3599 => say!("{} 分前", "{} min ago", ago / 60), 3600..=86_399 => say!("{} 時間前", "{} h ago", ago / 3600), 86_400..=2_591_999 => say!("{} 日前", "{} days ago", ago / 86_400), 2_592_000..=31_535_999 => say!("{} か月前", "{} months ago", ago / 2_592_000), _ => say!("{} 年前", "{} years ago", ago / 31_536_000) }
}
impl App {
    pub fn on_shelf(&self) -> bool { self.doc.is_none() }
    /// The folder chosen, if it is there.
    pub fn shelf_root(&self) -> Option<PathBuf> { self.kept.shelf.as_ref().map(PathBuf::from) }
    /// At each turn of the loop, while the shelf is seen.
    pub fn shelf_come(&mut self) {
        if !self.on_shelf() || self.p.is_some() { return; }
        if let Some(r) = &self.shelf.told { match r.try_recv() {
            Ok(f) => {
                (self.shelf.items, self.shelf.dirs, self.shelf.clouds, self.shelf.told, self.shelf.looked) = (f.items, f.dirs, f.clouds, None, if self.shelf.stale { None } else { Some(Instant::now()) });
                self.shelf.stale = false;
                (self.shelf.all, self.shelf.todo, self.shelf.reading) = (f.todo.len(), f.todo, false);
                self.words_on();
                self.words_seek();
                if let At::Dir(d) = &self.shelf.at { if !self.shelf.dirs.iter().any(|x| x.0 == *d) { self.shelf.at = At::All; } }
                self.shelf_sift();
                self.wake();
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(_) => self.shelf.told = None,
        } }
        if let Some((n, l)) = self.shelf.seek.as_ref().and_then(|r| r.try_recv().ok()) { if n == self.shelf.asks.load(std::sync::atomic::Ordering::Relaxed) { (self.shelf.hits, self.shelf.seek) = (l, None); self.shelf_sift(); self.wake(); } }
        if self.shelf.told.is_none() && self.shelf.looked.is_none_or(|t| t.elapsed() >= LOOK) { self.shelf_look(); }
    }
    /// When the folders are looked through next, if nothing happens before.
    pub fn shelf_next(&self) -> Option<Instant> { (self.on_shelf() && self.p.is_none() && self.shelf.told.is_none()).then(|| self.shelf.looked.map_or_else(Instant::now, |t| t + LOOK)) }
    /// A file of the shelf was written by this window.
    pub fn shelf_stale(&mut self) { self.shelf.looked = None; self.shelf.stale = self.shelf.told.is_some(); }
    pub fn shelf_look(&mut self) {
        let (tell, told) = channel();
        let (root, proxy) = (self.shelf_root(), self.proxy.clone());
        let mut more: Vec<PathBuf> = self.kept.recent.iter().chain(&self.kept.stars).map(PathBuf::from).collect();
        let notes = note::folder_name(None);
        std::thread::spawn(move || {
            if let Some(l) = notes.and_then(|d| std::fs::read_dir(d).ok()) { more.extend(l.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "pdf"))); }
            let _ = tell.send(look(root, more));
            if let Some(p) = proxy.get() { let _ = p.send_event(()); }
        });
        self.shelf.told = Some(told);
    }
    /// The next file whose words are read. Only while the shelf is seen: a PDF that is open has the engine for itself.
    fn words_on(&mut self) {
        if self.shelf.reading || !self.on_shelf() { return; }
        while let Some(p) = self.shelf.todo.pop() {
            let Some(to) = self.shelf.items.iter().find(|i| i.path == p).and_then(|i| i.words.clone()) else { continue };
            self.shelf.reading = true;
            self.engine.words(p, to);
            return;
        }
    }
    pub fn words_came(&mut self, _: &Path) {
        self.shelf.reading = false;
        self.words_on();
        // what is looked for may be in it
        if self.shelf.todo.is_empty() || self.shelf.todo.len() % 25 == 0 { self.words_seek(); }
        self.wake();
    }
    fn typed(&self) -> Vec<String> { self.shelf.field.string().split_whitespace().map(|w| plain(w.chars()).0.into_iter().collect::<String>()).filter(|w| !w.is_empty()).collect() }
    /// Looks into the files on a thread of its own; what was asked before is given up.
    pub fn words_seek(&mut self) {
        use std::sync::atomic::Ordering::Relaxed;
        let (n, words) = (self.shelf.asks.fetch_add(1, Relaxed) + 1, self.typed());
        // one letter is in every file
        if words.iter().map(|w| w.chars().count()).max().unwrap_or(0) < 2 { self.shelf.hits.clear(); self.shelf.seek = None; return; }
        let l: Vec<(PathBuf, PathBuf)> = self.shelf.items.iter().filter_map(|i| Some((i.path.clone(), i.words.clone()?))).collect();
        let (tell, told) = channel();
        let (asks, proxy) = (self.shelf.asks.clone(), self.proxy.clone());
        std::thread::spawn(move || { let r = seek(l, &words, || asks.load(Relaxed) != n); let _ = tell.send((n, r)); if let Some(p) = proxy.get() { let _ = p.send_event(()); } });
        self.shelf.seek = Some(told);
    }
    /// Which are shown: of the place that is looked at, with what is typed in their names.
    pub fn shelf_sift(&mut self) {
        let words: Vec<Vec<char>> = self.shelf.field.string().split_whitespace().map(|w| plain(w.chars()).0).filter(|w| !w.is_empty()).collect();
        let s = &self.shelf;
        let homes: Vec<PathBuf> = [note::folder_name(None), self.shelf_root().and_then(|r| note::folder_name(Some(r)))].into_iter().flatten().collect();
        let mut l: Vec<usize> = (0..s.items.len()).filter(|&i| {
            let it = &s.items[i];
            // what is typed is looked for everywhere
            let here = !words.is_empty() || match &s.at { At::Recent => self.kept.recent.iter().any(|r| Path::new(r) == it.path), At::Stars => self.starred(&it.path), At::Notes => homes.iter().any(|h| it.path.starts_with(h)), At::All => it.inside, At::Dir(d) => it.path.parent() == Some(d) };
            here && (words.iter().all(|w| it.find.windows(w.len()).any(|x| x == &w[..])) || s.hits.contains_key(&it.path))
        }).collect();
        match (&s.at, words.is_empty(), self.kept.by_name) {
            (At::Recent, true, _) => l.sort_by_key(|&i| self.kept.recent.iter().position(|r| Path::new(r) == s.items[i].path)),
            (.., true) => l.sort_by(|&a, &b| s.items[a].find.cmp(&s.items[b].find)),
            _ => l.sort_by_key(|&i| std::cmp::Reverse(s.items[i].when)),
        }
        // first those that have it in their names
        if !words.is_empty() { l.sort_by_key(|&i| !words.iter().all(|w| s.items[i].find.windows(w.len()).any(|x| x == &w[..]))); }
        self.shelf.shown = l;
        self.shelf.menu = None;
    }
    /// All of a name, with the folders of the shelf it is in.
    pub fn shelf_name(&self, i: usize) -> Option<String> {
        let p = &self.shelf.items.get(*self.shelf.shown.get(i)?)?.path;
        Some(self.shelf_root().and_then(|r| p.strip_prefix(r).ok().map(|q| q.to_string_lossy().into_owned())).unwrap_or_else(|| p.file_name().unwrap_or_default().to_string_lossy().into_owned()))
    }
    fn starred(&self, p: &Path) -> bool { self.kept.stars.iter().any(|s| Path::new(s) == p) }
    pub fn cover_came(&mut self, path: PathBuf, when: std::time::SystemTime, wide: usize, pic: Option<Pic>) {
        let q = (path, wide, when);
        self.engine.cover_had(&q);
        // the window has another size since
        if self.shelf.wide != wide + 2 { return; }
        if self.shelf.covers.len() > 600 { self.shelf.covers.clear(); }
        self.shelf.covers.insert(q.0, (when, pic));
    }
    pub fn shelf_roll(&mut self, by: f64) { let h = self.size.1 - self.view().1; self.shelf.y = (self.shelf.y + by).clamp(0., (self.shelf.tall - h).max(0.)); self.shelf.menu = None; self.wake(); }
    /// The shelf, in the tab that has it or in one more.
    /// What is open over it is closed; was there something?
    pub fn shelf_shut(&mut self) -> bool { let was = self.shelf.menu.take().is_some() || self.extra || self.info || self.looking; (self.extra, self.info, self.looking) = (false, false, false); if was { self.wake(); } was }
    pub fn go_shelf(&mut self) {
        if self.on_shelf() { return; }
        match (0..self.tabs.len()).find(|&i| i != self.tab && self.tabs[i].empty()) { Some(i) => self.to_tab(i), None => self.new_tab() }
        self.shelf.looked = None;
        self.wake();
    }
    pub fn act_shelf(&mut self, what: Do) {
        let path = |s: &Shelf, i: usize| s.shown.get(i).and_then(|k| s.items.get(*k)).map(|x| x.path.clone());
        let menu = self.shelf.menu.take();
        match what {
            Do::ShelfAt(n) => { self.shelf.at = [At::Recent, At::Stars, At::Notes, At::All][usize::from(n.min(3))].clone(); self.shelf.field.clear(); self.shelf.y = 0.; self.shelf_sift(); }
            Do::ShelfDir(i) => if let Some(d) = self.shelf.dirs.get(i).map(|d| d.0.clone()) { self.shelf.at = At::Dir(d); self.shelf.field.clear(); self.shelf.y = 0.; self.shelf_sift(); },
            Do::ShelfItem(i) => if let Some(p) = path(&self.shelf, i) { if p.is_file() {
                // found in its words: there, with the words marked
                let hit = self.shelf.hits.get(&p).map(|h| h.0).filter(|_| !self.shelf.field.text.is_empty());
                // one place in the text is marked at a time: the longest of several words
                let mut words = Field::default();
                words.write(self.shelf.field.string().split_whitespace().max_by_key(|w| w.chars().count()).unwrap_or(""));
                if let Some(page) = hit { self.open_at(p, Some(page + 1)); self.find.on = true; self.find.field = words; self.field(); self.seek(); } else { self.open(p); }
            } else { self.message = tr("このファイルは見つかりませんでした。").into(); self.shelf.looked = None; } },
            Do::ShelfMenu(i) => { let (x, y) = self.mouse; self.shelf.menu = (menu.map(|m| m.0) != Some(i)).then_some((i, x as i32, y as i32)); }
            Do::ShelfStar(i) => if let Some(p) = path(&self.shelf, i) { let n = p.to_string_lossy().into_owned(); if self.starred(&p) { self.kept.stars.retain(|s| *s != n); } else { self.kept.stars.push(n); } if self.shelf.at == At::Stars { self.shelf_sift(); } },
            Do::ShelfName(i) => if let Some(p) = path(&self.shelf, i) { self.ask_name(p); },
            Do::ShelfOf(i) => if let Some(d) = path(&self.shelf, i).and_then(|p| p.parent().map(Path::to_path_buf)) { let _ = opener::open(d); },
            Do::ShelfPick(n) => {
                if test::on() { return; }
                let mut d = rfd::FileDialog::new();
                if let Some(w) = &self.window { d = d.set_parent(&**w); }
                // of a service: from its folder on, where one of one's own is chosen or made
                if let Some(c) = n.checked_sub(1).and_then(|n| self.shelf.clouds.get(n)) { d = d.set_directory(&c.1); }
                #[cfg(not(target_os = "android"))]
                if let Some(p) = d.pick_folder() { self.shelf_is(p); }
                #[cfg(target_os = "android")]
                let _ = d;
            }
            Do::ShelfRows(r) => { self.kept.rows = r; self.shelf.y = 0.; }
            Do::ShelfSort => { self.kept.by_name = !self.kept.by_name; self.shelf_sift(); }
            Do::ShelfField => { self.shelf.typing = true; self.shelf.field.all = true; self.field(); }
            _ => {}
        }
        self.wake();
    }
    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub fn shelf_is(&mut self, p: PathBuf) {
        self.kept.shelf = Some(p.to_string_lossy().into_owned());
        (self.shelf.at, self.shelf.items, self.shelf.shown, self.shelf.y, self.shelf.told) = (At::All, vec![], vec![], 0., None);
        self.shelf_look();
    }
    // ---- names
    pub fn ask_name(&mut self, p: PathBuf) {
        let mut f = Field::default();
        f.write(&p.file_stem().unwrap_or_default().to_string_lossy());
        f.all = true;
        self.shelf.naming = Some(p);
        self.ask = Some((Ask::Name, f));
        self.field();
        self.wake();
    }
    pub fn rename(&mut self, to: &str) {
        let Some(from) = self.shelf.naming.take() else { return };
        // what Windows does not take in a name is not taken anywhere: the folder may be on several machines
        let name: String = to.trim().chars().map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
        let name = name.trim_end_matches(['.', ' ']);
        if name.is_empty() || Some(name) == from.file_stem().and_then(|s| s.to_str()) { return; }
        let new = from.with_file_name(format!("{name}.pdf"));
        // another way to write the same name in capitals is the same file on Windows
        if new.exists() && new.to_string_lossy().to_lowercase() != from.to_string_lossy().to_lowercase() { self.message = tr("同じ名前のファイルがあります。別の名前にしてください。").into(); return; }
        let here = self.doc.as_ref().is_some_and(|d| d.path == from);
        if !here && self.tab_of(&from).is_some() { self.message = tr("このファイルは別のタブで開いています。そのタブで名前を変えてください。").into(); return; }
        if here { self.commit(); self.auto_end(); if self.pending() && !self.save(false) { return; } self.engine.close(); }
        let r = std::fs::rename(&from, &new);
        let now = if r.is_ok() { new.clone() } else { from.clone() };
        match r {
            Ok(()) => {
                let (a, b) = (from.to_string_lossy().into_owned(), new.to_string_lossy().into_owned());
                for n in self.kept.recent.iter_mut().chain(&mut self.kept.stars) { if *n == a { n.clone_from(&b); } }
                if let Some(p) = self.kept.files.remove(&a) { self.kept.files.insert(b, p); }
                if let Some(c) = self.shelf.covers.remove(&from) { self.shelf.covers.insert(new.clone(), c); }
                for i in &mut self.shelf.items { if i.path == from { i.path.clone_from(&new); i.name = name.into(); i.find = plain(name.chars()).0; } }
            }
            Err(e) => self.message = say!("名前を変えられませんでした: {e}", "Could not rename it: {e}"),
        }
        if here {
            let (place, tool) = (self.here(), self.m.tool);
            self.m.anew(true);
            self.again(now, place);
            if self.m.on { self.m.tool = tool; }
        } else { self.shelf_sift(); }
        self.name_window();
        self.wake();
    }
    // ---- drawing
    pub fn draw_shelf(&mut self, c: &mut Canvas, k: &Colours) {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let (w, h, top) = (self.size.0 as i32, self.size.1 as i32, self.view().1 as i32);
        let z = 14. * s as f32;
        let all = c.clip;
        let mouse = self.mouse;
        let narrow = f64::from(w) < 700. * s;
        let left = if narrow { 0 } else { px(LEFT) };
        // where one looks: a column, or on a telephone a row
        let places = [(Do::ShelfAt(0), tr("最近使ったもの"), At::Recent), (Do::ShelfAt(1), tr("星をつけたもの"), At::Stars), (Do::ShelfAt(2), tr("ノート"), At::Notes)];
        c.fill(Rect::new(left, top, w - left, h - top), k.panel);
        if !narrow {
            c.fill(Rect::new(0, top, left, h - top), k.back);
            c.fill(Rect::new(left - 1, top, 1, h - top), k.line);
            let mut y = top + px(12.);
            y = self.shelf_field(c, k, Rect::new(px(12.), y, left - px(24.), px(34.))) + px(10.);
            if !self.shelf.field.text.is_empty() && !self.shelf.todo.is_empty() { y = self.shelf_says(c, &say!("本文を読んでいます。残り {} / {}", "Reading the files. {} of {} left", self.shelf.todo.len() + 1, self.shelf.all), px(18.), y - px(6.), left - px(32.), k.soft) + px(4.); }
            for (d, t, at) in places {
                let on = self.shelf.at == at && self.shelf.field.text.is_empty();
                self.shelf_place(c, k, Rect::new(px(8.), y, left - px(16.), px(36.)), d, t, on, 0, None);
                y += px(38.);
            }
            y += px(8.);
            c.fill(Rect::new(px(16.), y, left - px(32.), 1), k.line);
            y += px(10.);
            if let Some(root) = self.shelf_root() {
                let n = root.file_name().map_or_else(|| root.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
                let many = self.shelf.items.iter().filter(|i| i.inside).count();
                let on = self.shelf.at == At::All && self.shelf.field.text.is_empty();
                self.shelf_place(c, k, Rect::new(px(8.), y, left - px(16.), px(36.)), Do::ShelfAt(3), &n, on, 0, Some(many));
                y += px(38.);
                let deep = root.components().count();
                let l: Vec<(usize, String, usize, usize, bool)> = self.shelf.dirs.iter().enumerate().map(|(i, d)| (i, d.0.file_name().unwrap_or_default().to_string_lossy().into_owned(), d.0.components().count() - deep, d.1, self.shelf.at == At::Dir(d.0.clone()) && self.shelf.field.text.is_empty())).collect();
                for (i, n, d, many, on) in l {
                    if y + px(36.) > h - px(48.) { break; }
                    self.shelf_place(c, k, Rect::new(px(8.), y, left - px(16.), px(36.)), Do::ShelfDir(i), &n, on, d.min(4), (many > 0).then_some(many));
                    y += px(38.);
                }
                if !cfg!(target_os = "android") { self.shelf_place(c, k, Rect::new(px(8.), h - px(44.), left - px(16.), px(36.)), Do::ShelfPick(0), tr("フォルダーを変える"), false, 0, None); }
            } else if !cfg!(target_os = "android") {
                y = self.shelf_says(c, tr("フォルダーを選ぶと、中の PDF とノートがここに並びます。"), px(16.), y, left - px(32.), k.soft) + px(8.);
                self.shelf_place(c, k, Rect::new(px(8.), y, left - px(16.), px(36.)), Do::ShelfPick(0), tr("フォルダーを選ぶ"), false, 0, None);
                y += px(38.);
                for (i, (n, p)) in self.shelf.clouds.clone().into_iter().enumerate() {
                    // two of one service (home and work): the folder's own name tells them apart
                    let t = p.file_name().map_or(n.to_string(), |f| { let f = f.to_string_lossy(); if f.contains(n) { f.into_owned() } else { n.into() } });
                    self.shelf_place(c, k, Rect::new(px(8.), y, left - px(16.), px(36.)), Do::ShelfPick(i + 1), &t, false, 0, None);
                    y += px(38.);
                }
            }
        }
        // ---- what there is
        let area = Rect::new(left, top, w - left, h - top);
        c.clip = area.within(all);
        let pad = px(if narrow { 14. } else { 26. });
        let (x0, wide) = (left + pad, w - left - 2 * pad);
        let mut y = top + px(14.) - self.shelf.y as i32;
        if narrow {
            y = self.shelf_field(c, k, Rect::new(x0, y, wide, px(38.))) + px(8.);
            let mut x = x0;
            for (d, t, at) in [(Do::ShelfAt(0), tr("最近"), At::Recent), (Do::ShelfAt(1), tr("星"), At::Stars), (Do::ShelfAt(2), tr("ノート"), At::Notes)] { let on = self.shelf.at == at; x += self.small(c, k, x, y + px(16.), t, d, on) + px(4.); }
            y += px(40.);
        }
        // paper that waits for the pen
        if self.shelf.field.text.is_empty() && matches!(self.shelf.at, At::Recent | At::Notes) {
            y = self.draw_sketch(c, k, x0, y - px(6.), wide, h - top);
        } else { self.shelf.sketch.at = Rect::default(); self.shelf.sketch.hide(); }
        let shown = self.shelf.shown.clone();
        if shown.is_empty() {
            let t = if self.shelf.told.is_some() && self.shelf.looked.is_none() { tr("探しています…") } else if !self.shelf.field.text.is_empty() { tr("見つかりませんでした。") } else { match self.shelf.at { At::Stars => tr("一覧の右クリックか長押しで、星をつけられます。"), At::Recent => tr("まだありません。PDF をこの窓に落としても開けます。"), _ => tr("PDF はまだありません。") } };
            self.words.put(c, t, x0 as f32, y + px(14.), z, k.soft);
        }
        let rows = self.kept.rows;
        let cols = if rows { 1 } else { ((wide + px(18.)) / px(CARD + 18.)).max(2) };
        let cw = if rows { wide } else { (wide - (cols - 1) * px(18.)) / cols };
        let ch = if rows { px(46.) } else { (f64::from(cw) * 1.28) as i32 };
        let step = if rows { px(50.) } else { ch + px(58.) };
        if !rows && self.shelf.wide != cw as usize { self.shelf.wide = cw as usize; self.shelf.covers.clear(); }
        let mut wanted = vec![];
        for (n, &i) in shown.iter().enumerate() {
            let (col, row) = (n as i32 % cols, n as i32 / cols);
            let (x, y) = (x0 + col * (cw + px(18.)), y + row * step);
            if y > h || y + step < top { continue; }
            let it = &self.shelf.items[i];
            let (name, when, gone, left_over, path) = (it.name.clone(), it.when, it.away, it.left, it.path.clone());
            let star = self.starred(&path);
            let whole = Rect::new(x, y, cw, if rows { ch } else { ch + px(46.) });
            let over = whole.has(mouse.0, mouse.1);
            self.buttons.push((whole, Do::ShelfItem(n)));
            let (tx, ty, room);
            if rows {
                if over { c.flat(whole, false, true, k, px(8.)); }
                icons::draw(c, s as f32, if gone { Do::ShelfPick(1) } else { Do::Notes }, ((x + px(22.)) as f32, (y + ch / 2) as f32), k.soft);
                (tx, ty, room) = (x + px(44.), y + ch / 2, cw - px(260.));
                self.words.put(c, &day(when), (x + cw - px(150.)) as f32, ty, 13. * s as f32, k.soft);
            } else {
                let b = Rect::new(x, y, cw, ch);
                c.button(b, 0xffffff, if over { k.main } else { k.line }, px(8.));
                // the file was written since: the old picture stays until the new one is there
                let had = self.shelf.covers.get(&path);
                if !gone && had.is_none_or(|h| h.0 != when) { wanted.push((path.clone(), cw as usize - 2, when)); }
                match had {
                    Some((_, Some(p))) => {
                        // the head of the page, under the round corners of the frame
                        let ph = (p.h as i32).min(ch - 2);
                        let cl = c.clip;
                        c.clip = Rect::new(b.x + 1, b.y + 1, b.w - 2, b.h - 2).within(cl);
                        c.picture(Rect::new(b.x + 1, b.y + 1 + (ch - 2 - ph) / 2, p.w as i32, p.h as i32), p);
                        c.clip = cl;
                        c.frame(b, if over { k.main } else { k.line }, px(1.).max(1));
                    }
                    _ => {}
                }
                if gone { icons::draw(c, 1.6 * s as f32, Do::ShelfPick(1), ((b.x + b.w / 2) as f32, (b.y + b.h / 2) as f32), 0x9aa3ae); }
                (tx, ty, room) = (x + px(2.), y + ch + px(16.), cw - px(if star { 26. } else { 4. }));
                let hit = self.shelf.hits.get(&path).copied().filter(|_| !self.shelf.field.text.is_empty());
                if let Some((p, n)) = hit { let t = if n > 1 { say!("本文 {} ページ、ほか {}", "in it: page {}, {} more", p + 1, n - 1) } else { say!("本文 {} ページ", "in it: page {}", p + 1) }; self.words.put(c, &t, tx as f32, ty + px(20.), 12. * s as f32, k.ink); }
                else if left_over { self.words.put(c, tr("保存していない変更があります"), tx as f32, ty + px(20.), 12. * s as f32, 0xd07000); } else { self.words.put(c, &day(when), tx as f32, ty + px(20.), 12. * s as f32, k.soft); }
            }
            let (mut t, z) = (name, 13.5 * s as f32);
            if self.words.wide(&t, z) > room as f32 { while t.pop().is_some() && self.words.wide(&t, z) + self.words.wide("…", z) > room as f32 {} t.push('…'); }
            self.words.put(c, &t, tx as f32, ty, z, k.text);
            if star { icons::draw(c, 0.8 * s as f32, Do::ShelfStar(1), ((x + cw - px(12.)) as f32, ty as f32), 0xf0a800); }
        }
        let count = (shown.len() as i32 + cols - 1) / cols;
        self.shelf.tall = f64::from(y - top) + self.shelf.y + f64::from(count * step) + 20. * s;
        // one's own folder has no words of its own to say what can be done
        if let Some((n, mx, my)) = self.shelf.menu { self.shelf_menu(c, k, n, mx, my); }
        c.clip = all;
        self.engine.covers(wanted);
    }
    fn shelf_field(&mut self, c: &mut Canvas, k: &Colours, r: Rect) -> i32 {
        let px = |v: f64| (v * self.s).round() as i32;
        let (q, z) = (px(14.), 14. * self.s as f32);
        let f = self.shelf.field.clone();
        if f.text.is_empty() && f.compose.is_empty() {
            c.button(r, k.panel, if self.shelf.typing { k.main } else { k.line }, px(8.));
            icons::draw(c, 0.85 * self.s as f32, Do::Find, ((r.x + q + px(3.)) as f32, (r.y + r.h / 2) as f32), k.soft);
            self.words.put(c, tr("名前と本文で探す"), (r.x + px(32.)) as f32, r.y + r.h / 2, z, k.soft);
            self.buttons.push((r, Do::ShelfField));
        } else { self.draw_field(c, k, r, &f, false, Do::ShelfField); }
        r.y + r.h
    }
    #[allow(clippy::too_many_arguments)]
    fn shelf_place(&mut self, c: &mut Canvas, k: &Colours, r: Rect, d: Do, t: &str, on: bool, deep: usize, many: Option<usize>) {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        c.flat(r, on, r.has(self.mouse.0, self.mouse.1), k, px(8.));
        let x = r.x + px(12.) + px(14.) * deep as i32;
        icons::draw(c, 0.9 * s as f32, d, ((x + px(9.)) as f32, (r.y + r.h / 2) as f32), if on { k.ink } else { k.soft });
        let part = Rect::new(r.x, r.y, r.w - px(if many.is_some() { 46. } else { 8. }), r.h).within(c.clip);
        let all = std::mem::replace(&mut c.clip, part);
        self.words.put(c, t, (x + px(28.)) as f32, r.y + r.h / 2, 14. * s as f32, if on { k.ink } else { k.text });
        c.clip = all;
        if let Some(n) = many { let (t, z) = (n.to_string(), 12. * s as f32); let w = self.words.wide(&t, z); self.words.put(c, &t, (r.x + r.w - px(10.)) as f32 - w, r.y + r.h / 2, z, k.soft); }
        self.buttons.push((r, d));
    }
    /// Words over several lines; where they end.
    fn shelf_says(&mut self, c: &mut Canvas, t: &str, x: i32, mut y: i32, w: i32, col: u32) -> i32 {
        let z = 13. * self.s as f32;
        let t: Vec<char> = t.chars().collect();
        for (a, b) in area::lines(&t, w as f32 / z, |c| self.words.step(c)) { y += (z * 1.6) as i32; self.words.base(c, &t[a..b].iter().collect::<String>(), x as f32, y, z, col); }
        y + (z * 0.5) as i32
    }
    fn shelf_menu(&mut self, c: &mut Canvas, k: &Colours, n: usize, x: i32, y: i32) {
        let Some(p) = self.shelf.shown.get(n).and_then(|i| self.shelf.items.get(*i)).map(|i| i.path.clone()) else { return };
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let mut l = vec![(if self.starred(&p) { tr("星を外す") } else { tr("星をつける") }, Do::ShelfStar(n)), (tr("名前を変える"), Do::ShelfName(n))];
        if !cfg!(target_os = "android") { l.push((tr("フォルダーを開く"), Do::ShelfOf(n))); }
        let z = 14. * s as f32;
        let w = l.iter().map(|t| self.words.wide(t.0, z) as i32).max().unwrap_or(0) + px(62.);
        let b = Rect::new(x.min(self.size.0 as i32 - w - px(6.)), y.min(self.size.1 as i32 - px(38.) * l.len() as i32 - px(16.)), w, px(38.) * l.len() as i32 + px(10.));
        c.button(b, k.panel, k.line, px(10.));
        self.buttons.push((b, Do::List));
        for (i, (t, d)) in l.into_iter().enumerate() { self.shelf_place(c, k, Rect::new(b.x + px(5.), b.y + px(5.) + px(38.) * i as i32, b.w - px(10.), px(38.)), d, t, false, 0, None); }
    }
    /// The bar while there is no PDF: what is looked at, and what can be done.
    pub fn draw_shelf_bar(&mut self, c: &mut Canvas, k: &Colours, mid: i32) {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let w = self.size.0 as i32;
        let narrow = f64::from(w) < 700. * s;
        let mut r = w - px(8.);
        r -= self.press_place(c, k, r, mid, tr("情報・言語"), Do::Info, self.info, false, true) + px(2.);
        r -= self.press_place(c, k, r, mid, tr("PDF を開く"), Do::Open, false, !narrow, true) + px(6.);
        // the one thing one is asked to do
        let (t, z) = (tr("新しいノート"), 14. * s as f32);
        let bw = self.words.wide(t, z) as i32 + px(48.);
        let b = Rect::new(r - bw, mid - px(17.), bw, px(34.));
        c.button(b, k.main, k.main, px(8.));
        icons::draw(c, 0.9 * s as f32, Do::More, ((b.x + px(18.)) as f32, mid as f32), 0xffffff);
        self.words.put(c, t, (b.x + px(33.)) as f32, mid, z, 0xffffff);
        self.buttons.push((b, Do::NewNote));
        r = b.x - px(12.);
        if narrow { self.words.put(c, tr("書庫"), px(14.) as f32, mid, 17. * s as f32, k.text); return; }
        for (d, on) in [(Do::ShelfRows(true), self.kept.rows), (Do::ShelfRows(false), !self.kept.rows)] { r -= self.press_place(c, k, r, mid, "", d, on, false, true) + px(2.); }
        r -= px(6.);
        r -= self.press_place(c, k, r, mid, if self.kept.by_name { tr("名前の順") } else { tr("新しい順") }, Do::ShelfSort, false, true, true) + px(8.);
        let t = if self.shelf.field.text.is_empty() { match &self.shelf.at { At::Recent => tr("最近使ったもの").into(), At::Stars => tr("星をつけたもの").into(), At::Notes => tr("ノート").into(), At::All => self.shelf_root().and_then(|r| r.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default(), At::Dir(d) => d.file_name().unwrap_or_default().to_string_lossy().into_owned() } } else { tr("見つかったもの").to_string() };
        let all = std::mem::replace(&mut c.clip, Rect::new(0, 0, r, self.size.1 as i32));
        let x = self.words.put(c, &t, (px(LEFT) + px(26.)) as f32, mid, 18. * s as f32, k.text);
        self.words.put(c, &say!("{} 件", "{}", self.shelf.shown.len()), x + 10. * s as f32, mid, 13. * s as f32, k.soft);
        c.clip = all;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn words_are_found_in_files() {
        let d = std::env::temp_dir().join(format!("datspin-words-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let l: Vec<(PathBuf, PathBuf)> = [("a", "序論\u{c}先行研究の整理\u{c}先行研究と比べる\u{c}"), ("b", "先行する例\u{c}"), ("c", "先行研究ocr\u{c}")].iter().map(|(n, t)| { let f = d.join(format!("{n}.txt")); std::fs::write(&f, t).unwrap(); (PathBuf::from(n), f) }).collect();
        let r = seek(l.clone(), &["先行研究".into()], || false);
        assert_eq!((r.len(), r[Path::new("a")], r[Path::new("c")]), (2, (1, 2), (0, 1)));
        assert_eq!(seek(l, &["先行研究".into(), "ocr".into()], || false).len(), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn a_folder_is_looked_through() {
        let d = std::env::temp_dir().join(format!("datspin-shelf-{}", std::process::id()));
        std::fs::create_dir_all(d.join("論文/古い")).unwrap();
        for f in ["a.pdf", "論文/b.PDF", "論文/古い/c.pdf", "論文/memo.txt", ".hidden.pdf", "~$x.pdf"] { std::fs::write(d.join(f), b"x").unwrap(); }
        let other = d.join("a.pdf");
        let f = look(Some(d.clone()), vec![other, d.join("none.pdf")]);
        let mut n: Vec<&str> = f.items.iter().map(|i| &i.name[..]).collect();
        n.sort_unstable();
        assert_eq!(n, ["a", "b", "c"]);
        assert_eq!(f.dirs, [(d.join("論文"), 1), (d.join("論文/古い"), 1)]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
