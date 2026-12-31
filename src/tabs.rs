//! Several PDFs in one window. The one on the screen lives in App itself; the others keep here all they need to be back at
//! once, the pictures on the screen included. The engine has one document: it reads the file again behind the picture.
use super::*;

/// The measures of Chromium (layout_constants.cc, tab_style.cc; the user, 2026-12-29): the strip 41 high with tabs of 35, a tab 232
/// wide at most, its corners 10; buttons of 34 in a bar of 48. Words in buttons have 12 at both sides, as in Bootstrap.
pub const STRIP: f64 = 41.;
const TAB: f64 = 232.;
/// How the pages are laid out: two beside each other (1: the first at the left, 2: at the right), the first page alone;
/// turned by quarters, for looking only.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Default, Debug)]
pub struct Lay { #[serde(default)] pub pair: u8, #[serde(default)] pub cover: bool, #[serde(default)] pub spin: u8, /** the comments are beside the pages */ #[serde(default)] pub lane: bool,
    /// saved by itself; None: as its kind is, a note is and a PDF is not
    #[serde(default)] pub auto: Option<bool> }
#[derive(Default)]
pub struct Tab { doc: Option<Doc>, m: Option<marking::Marking>, word: Option<String>, back: Vec<Place>, forth: Vec<Place>, place: Place }
impl Tab {
    pub fn dirty(&self) -> bool { self.m.as_ref().is_some_and(marking::Marking::pending) }
    pub fn empty(&self) -> bool { self.doc.is_none() }
    pub fn parts(&mut self) -> (Option<&mut Doc>, Option<&mut marking::Marking>) { (self.doc.as_mut(), self.m.as_mut()) }
}

/// The window's own frame goes with the colours chosen; none: as the system.
pub fn frame_theme(n: u8) -> Option<Theme> { match n { 1 => Some(Theme::Light), 2 => Some(Theme::Dark), _ => None } }
impl App {
    /// The row at the top: the tabs, and what is done with files.
    pub fn strip(&self) -> f64 { (STRIP * self.s).round() }
    /// false: not now (page edits wait to be saved)
    fn settle(&mut self, next: Next) -> bool {
        self.commit();
        if self.p.is_some() { self.show_mode(false); }
        if self.e.is_some() && !self.edit_mode(false) { self.next = Some(next); return false; }
        self.marking_off();
        true
    }
    fn stash(&mut self) {
        // one on its way first, then what came since; that is told to the tab when it is done
        self.auto_leave();
        self.protect(true);
        self.keep();
        // where it was going to, if it is still being read
        let (place, seen) = (self.place.take().unwrap_or_else(|| self.here()), self.on_screen());
        if let Some(d) = &mut self.doc { d.pics.retain(|i, _| seen.contains(i)); d.texts.clear(); }
        self.m.layers.clear();
        let m = std::mem::replace(&mut self.m, marking::Marking::new());
        self.tabs[self.tab] = Tab { doc: self.doc.take(), m: Some(m), word: self.word.take(), back: std::mem::take(&mut self.back), forth: std::mem::take(&mut self.forth), place };
        self.marked = None;
        self.message.clear();
    }
    fn unstash(&mut self) {
        self.auto_take(true);
        let t = std::mem::take(&mut self.tabs[self.tab]);
        (self.back, self.forth, self.word) = (t.back, t.forth, t.word);
        self.m = t.m.unwrap_or_else(marking::Marking::new);
        (self.zoom, self.side, self.lay) = (t.place.zoom, t.place.side, t.place.lay);
        self.find = Find { on: self.find.on, field: std::mem::take(&mut self.find.field), ..Default::default() };
        self.doc = t.doc;
        self.take_row();
        let Some((path, was)) = self.doc.as_ref().map(|d| (d.path.clone(), d.stamp)) else { self.shelf.looked = None; self.field(); self.engine.close(); self.name_window(); self.wake(); return };
        self.arrange();
        self.go(&t.place);
        if stamp(&path) != was && !self.m.dirty() && whole(&path) { self.again(path, t.place); return; }
        self.gen += 1;
        self.asked = Instant::now();
        if self.m.base.is_some() { self.m.apart = Some(false); }
        self.engine.open(self.gen, self.source().unwrap_or(path), self.word.clone(), None, self.lay.spin);
        self.engine_hides();
        if self.find.on { self.seek(); }
        self.name_window();
        self.wake();
    }
    pub fn to_tab(&mut self, i: usize) {
        if i == self.tab || i >= self.tabs.len() || !self.settle(Next::Tab(i)) { return; }
        self.stash();
        self.tab = i;
        self.unstash();
    }
    /// A place for another PDF: this tab when it is empty.
    pub fn new_tab(&mut self) {
        if self.doc.is_none() { return; }
        self.stash();
        // the engine is free for the shelf: first pages, words; the tab's file is opened again when one comes back
        self.engine.close();
        self.tab += 1;
        self.tabs.insert(self.tab, Tab::default());
        self.m = marking::Marking::new();
        self.after_strip();
    }
    /// Is a file open in a tab already?
    pub fn tab_of(&self, p: &Path) -> Option<usize> { (0..self.tabs.len()).find(|&i| (if i == self.tab { self.doc.as_ref() } else { self.tabs[i].doc.as_ref() }).is_some_and(|d| d.path == p)) }
    pub fn close_tab(&mut self, i: usize) {
        if i != self.tab {
            if self.tabs[i].dirty() { self.to_tab(i); } else { self.tabs.remove(i); if i < self.tab { self.tab -= 1; } self.after_strip(); return; }
        }
        if !self.settle(Next::Shut) { return; }
        self.auto_end();
        if self.m.pending() { self.next = Some(Next::Shut); self.ask = Some((Ask::Leave, Field::default())); self.wake(); return; }
        self.stash();
        if self.tabs.len() == 1 { self.tabs[0] = Tab::default(); } else { self.tabs.remove(self.tab); self.tab = self.tab.min(self.tabs.len() - 1); }
        self.unstash();
        self.after_strip();
    }
    /// The strip came or went: the pages have another height.
    fn after_strip(&mut self) { let p = self.here(); self.arrange(); self.go(&p); self.wake(); }
    /// One with marks that are not saved, this one first.
    pub fn unsaved(&self) -> Option<usize> { if self.pending() { Some(self.tab) } else { (0..self.tabs.len()).find(|&i| i != self.tab && self.tabs[i].dirty()) } }
    /// The file of a tab; a paper of Zotero's by its authors and title.
    pub fn tab_name(&self, i: usize) -> String {
        let doc = if i == self.tab { self.doc.as_ref() } else { self.tabs.get(i).and_then(|t| t.doc.as_ref()) };
        let paper = doc.and_then(|d| d.zot.as_ref()).and_then(|z| self.papers.get(&z.key)).and_then(|a| if let crate::zotero::Answer::Paper(p) = a { Some(p.line()) } else { None });
        paper.filter(|l| !l.is_empty()).unwrap_or_else(|| doc.map_or(tr("書庫").into(), |d| d.path.file_name().unwrap_or_default().to_string_lossy().into_owned()))
    }
    /// The window's three buttons, at the right end of the row (Windows). How wide they are. DATSPIN_FRAME: to look at them elsewhere.
    fn draw_caption(&mut self, c: &mut Canvas, k: &Colours, w: i32, h: i32) -> i32 {
        #[cfg(windows)]
        let (over, full) = { use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle}; (crate::frame::over(), self.window.as_ref().and_then(|w| w.window_handle().ok()).is_some_and(|h| matches!(h.as_raw(), RawWindowHandle::Win32(h) if crate::frame::full(h.hwnd.get() as _)))) };
        #[cfg(not(windows))]
        let (over, full) = { let Some(v) = std::env::var_os("DATSPIN_FRAME") else { return 0 }; (Some(crate::frame::Part::Close).filter(|_| v == "close"), v == "full") };
        let z = self.dpi;
        let each = (crate::frame::WIDE * z).round() as i32;
        let awake = self.window.as_ref().is_none_or(|w| w.has_focus());
        for (i, p) in [crate::frame::Part::Small, crate::frame::Part::Full, crate::frame::Part::Close].into_iter().enumerate() {
            let r = Rect::new(w - (3 - i as i32) * each, 0, each, h);
            let on = over == Some(p);
            if on { c.fill(r, if p == crate::frame::Part::Close { 0xc42b1c } else { paint::mix(k.line, k.soft, 60) }); }
            let col = if on && p == crate::frame::Part::Close { 0xffffff } else if awake || on { k.text } else { k.soft };
            // whole dots, one wide: thin and sharp as the system's
            let (t, d) = ((z.round() as i32).max(1), (10. * z).round() as i32);
            let (x, y) = (r.x + (r.w - d) / 2, r.y + (r.h - d) / 2);
            match p {
                crate::frame::Part::Small => c.fill(Rect::new(x, y + d / 2, d, t), col),
                crate::frame::Part::Full if full => {
                    let q = (2. * z).round() as i32;
                    c.frame(Rect::new(x, y + q, d - q, d - q), col, t);
                    c.fill(Rect::new(x + q, y, d - q, t), col);
                    c.fill(Rect::new(x + d - t, y, t, d - q), col);
                }
                crate::frame::Part::Full => c.frame(Rect::new(x, y, d, d), col, t),
                _ => { let (x, y, d) = (x as f32, y as f32, d as f32); for (a, b) in [((x, y), (x + d, y + d)), ((x + d, y), (x, y + d))] { c.line(&[a, b], 1.1 * z as f32, col, false); } }
            }
        }
        3 * each
    }
    pub fn draw_strip(&mut self, c: &mut Canvas, k: &Colours) {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let (w, h) = (self.size.0 as i32, self.strip() as i32);
        // darker than the bar: the tab that is seen is of the bar
        let ground = if k.panel > k.line { k.line } else { k.back };
        c.fill(Rect::new(0, 0, w, h), ground);
        let left = px(8.) + self.press_place(c, k, px(8.), h / 2, tr("書庫"), Do::Home, self.doc.is_none(), false, false) + px(6.);
        // from the right: what is done with this file, for as long as the tabs keep their room; the rest is under "more"
        let (e, dirty) = (self.e.is_some(), self.pending());
        let mut l: Vec<(&'static str, Do, bool, bool)> = vec![];
        if self.doc.is_some() && self.p.is_none() {
            if !self.m.locked && dirty && !(self.auto_offered() && self.auto_on() && !self.m.no_auto && !self.blacks()) { l.push((tr("上書き保存"), if e { Do::EditSave } else { Do::Save }, true, true)); }
        }
        let room = (self.tabs.len() as i32 * px(110.)).min(w / 2);
        let cap = self.draw_caption(c, k, w, h);
        let mut end = w - cap - px(10.);
        self.over.clear();
        for (t, d, on, ok) in l {
            // what is not saved is told in words, too
            let wide = self.press_wide(t, d, on);
            if end - wide - left < room || !self.over.is_empty() { self.over.push((t.into(), d, false)); continue; }
            end -= wide;
            if ok { self.press_place(c, k, end, h / 2, t, d, on, on, false); } else { icons::draw(c, s as f32, d, ((end + px(17.)) as f32, (h / 2) as f32), paint::mix(ground, k.soft, 90)); }
            end -= px(2.);
        }
        if self.auto_offered() {
            let (t, z, on) = (tr("自動保存"), 13. * s as f32, self.auto_on());
            let words = f64::from(w) >= 760. * s;
            let wide = px(50.) + if words { self.words.wide(t, z) as i32 + px(8.) } else { 0 };
            end -= wide;
            let r = Rect::new(end, h / 2 - px(16.), wide, px(32.));
            c.flat(r, false, r.has(self.mouse.0, self.mouse.1), k, px(8.));
            if words { self.words.put(c, t, (r.x + px(8.)) as f32, h / 2, z, k.soft); }
            let q = Rect::new(r.x + r.w - px(42.), h / 2 - px(9.), px(34.), px(18.));
            let col = if on { k.main } else { paint::mix(ground, k.soft, 130) };
            c.button(q, col, col, px(9.));
            c.button(Rect::new(if on { q.x + q.w - px(16.) } else { q.x + px(2.) }, q.y + px(2.), px(14.), px(14.)), 0xffffff, 0xffffff, px(7.));
            self.buttons.push((r, Do::Auto));
            end -= px(4.);
        }
        // less often: under "more"
        if self.doc.is_some() && self.p.is_none() {
            if !e { self.over.extend([(tr("PDF を開く").into(), Do::Open, false), (tr("名前を変える").into(), Do::Rename, false)]); }
            if !self.m.locked { self.over.push((tr("別名で保存").into(), if e { Do::EditAs } else { Do::SaveAs }, false)); }
            if !e { self.over.push((tr("印刷").into(), Do::Print, false)); }
        }
        // nothing is open: no tab
        if self.tabs.len() == 1 && self.doc.is_none() { return; }
        // something to hold the window by
        if cap > 0 { end -= px(60.); }
        let each = ((end - px(44.) - left) / self.tabs.len() as i32).min(px(TAB));
        let z = 13. * s as f32;
        // one more, after them
        { let x = left + each * self.tabs.len() as i32 + px(4.); if x + px(34.) <= end { self.press_place(c, k, x, h / 2, tr("新しいタブ"), Do::NewTab, false, false, false); } }
        for i in 0..self.tabs.len() {
            let on = i == self.tab;
            let dirty = if on { self.told_unsaved() } else { self.tabs[i].dirty() && !self.auto_for(i) };
            let name = self.tab_name(i);
            let r = Rect::new(left + each * i as i32, px(6.), each, h - px(6.));
            let over = r.has(self.mouse.0, self.mouse.1);
            // the one that is seen is one piece with the bar under it
            if on {
                let up = std::mem::replace(&mut c.clip, Rect::new(0, 0, w, h));
                c.button(Rect::new(r.x, r.y, r.w, r.h + px(12.)), k.panel, k.panel, px(10.));
                c.clip = up;
                for right in [false, true] { c.foot(if right { r.x + r.w } else { r.x - px(8.) }, h - px(8.), px(8.), right, k.panel); }
            } else if over { c.flat(Rect::new(r.x + px(3.), r.y + px(1.), r.w - px(6.), r.h - px(7.)), false, true, k, px(8.)); }
            else if i + 1 != self.tab && i + 1 < self.tabs.len() { c.fill(Rect::new(r.x + r.w - 1, r.y + (r.h - px(4.) - px(16.)) / 2, px(1.).max(1), px(16.)), paint::mix(ground, k.soft, 110)); }
            self.buttons.push((r, Do::Tab(i)));
            let x = Rect::new(r.x + r.w - px(24.), r.y + (r.h - px(20.)) / 2, px(20.), px(20.));
            let all = std::mem::replace(&mut c.clip, Rect::new(r.x + px(8.), r.y, r.w - px(34.), r.h));
            // as much of the name as there is room for
            let (mut t, room) = (format!("{}{name}", if dirty { "● " } else { "" }), (r.w - px(38.)) as f32);
            if self.words.wide(&t, z) > room { while t.pop().is_some() && self.words.wide(&t, z) + self.words.wide("…", z) > room {} t.push('…'); }
            self.words.put(c, &t, (r.x + px(10.)) as f32, r.y + r.h / 2, z, if on { k.text } else { k.soft });
            c.clip = all;
            if on || over {
                if x.has(self.mouse.0, self.mouse.1) { c.button(x, k.line, k.line, px(6.)); }
                icons::draw(c, s as f32, Do::ShutTab(i), ((x.x + x.w / 2) as f32, (x.y + x.h / 2) as f32), k.soft);
                self.buttons.push((x, Do::ShutTab(i)));
            }
        }
    }
    /// How to look at it: size, two pages, turned, dark.
    pub fn draw_look(&mut self, c: &mut Canvas, k: &Colours, top: i32) {
        if !self.looking || self.doc.is_none() { return; }
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let from = self.buttons.iter().find(|b| b.1 == Do::Look).map_or(Rect::new(self.size.0 as i32, 0, 0, 0), |b| b.0);
        let z = 14. * s as f32;
        let (w, h) = (px(420.).min(self.size.0 as i32 - px(8.)), px(16. + 8. * 38.));
        let b = Rect::new((from.x + from.w / 2 - w / 2).min(self.size.0 as i32 - w - px(8.)).max(px(4.)), top + px(6.), w, h);
        c.button(b, k.panel, k.line, px(8.));
        self.buttons.push((b, Do::List));
        let paper = self.kept.paper;
        let (lay, zoom, theme, parts) = (self.lay, self.zoom, self.kept.theme, self.kept.parts);
        let rows: [(&str, Vec<(&str, Do, bool)>); 8] = [
            (tr("大きさ"), vec![(tr("自動"), Do::Size2(0), zoom == Zoom::Auto), (tr("幅"), Do::Size2(1), zoom == Zoom::Width), (tr("ページ全体"), Do::Size2(2), zoom == Zoom::Page), ("100%", Do::Size2(3), zoom == Zoom::At(1.))]),
            (tr("見開き"), vec![(tr("なし"), Do::Pair(0), lay.pair == 0), (tr("左から右"), Do::Pair(1), lay.pair == 1), (tr("右から左"), Do::Pair(2), lay.pair == 2)]),
            (tr("表紙"), vec![(tr("1 ページ目だけ離す"), Do::Cover, lay.cover && lay.pair > 0)]),
            (tr("回転"), vec![(tr("左へ"), Do::Spin(3), false), (tr("右へ"), Do::Spin(1), false), (tr("元の向き"), Do::Spin(0), lay.spin == 0)]),
            (tr("配色"), vec![(tr("自動"), Do::Theme(0), theme == 0), (tr("明るい"), Do::Theme(1), theme == 1), (tr("暗い"), Do::Theme(2), theme == 2)]),
            (tr("ボタン"), vec![(tr("自動"), Do::Parts(0), parts == 0), (tr("小さめ"), Do::Parts(1), parts == 1), (tr("標準"), Do::Parts(2), parts == 2), (tr("大きめ"), Do::Parts(3), parts == 3)]),
            (tr("ノートの紙"), vec![(tr("罫線"), Do::Paper(0), paper == 0), (tr("方眼"), Do::Paper(1), paper == 1), (tr("無地"), Do::Paper(2), paper == 2)]),
            (tr("ページ"), vec![(tr("白黒を反転"), Do::Night, self.kept.night)]),
        ];
        for (i, (n, l)) in rows.into_iter().enumerate() {
            let mid = b.y + px(8. + 19. + 38. * i as f64);
            self.words.put(c, n, (b.x + px(16.)) as f32, mid, z, k.soft);
            let mut x = b.x + px(86.);
            for (t, d, on) in l { x += self.small(c, k, x, mid, t, d, on) + px(5.); }
        }
    }
    pub fn act_look(&mut self, what: Do) {
        // a press meant for the view that was there a moment ago
        if (self.p.is_some() || self.e.is_some()) && !matches!(what, Do::Theme(_) | Do::Parts(_) | Do::Paper(_) | Do::Lang(_)) { self.looking = false; return; }
        match what {
            Do::Look => self.looking = !self.looking,
            Do::Size2(i) => self.set_zoom([Zoom::Auto, Zoom::Width, Zoom::Page, Zoom::At(1.)][i as usize], None),
            Do::Pair(n) => { let p = self.here(); if n > 0 && self.lay.pair == 0 { self.lay.cover = true; } self.lay.pair = n; self.arrange(); self.go(&p); }
            Do::Cover => { let p = self.here(); self.lay.cover = !self.lay.cover; self.arrange(); self.go(&p); }
            Do::Spin(n) => {
                let to = if n == 0 { 0 } else { (self.lay.spin + n) & 3 };
                if to == self.lay.spin { return; }
                self.auto_settle();
                if self.m.dirty() { self.message = tr("書き込みを保存してから回転してください。").into(); self.wake(); return; }
                self.marking_off();
                let (mut p, path) = (self.here(), self.doc.as_ref().map(|d| d.path.clone()));
                p.lay.spin = to;
                p.part = 0.5;
                if let Some(f) = path { let w = self.word.clone(); self.load(f, w, Some(p)); }
            }
            Do::Paper(n) => self.kept.paper = n,
            Do::Parts(n) => { self.kept.parts = n; self.fit_screen(); }
            Do::Theme(n) => { self.kept.theme = n; if let Some(w) = &self.window { w.set_theme(frame_theme(n)); } self.dress_up(); }
            Do::Night => self.kept.night = !self.kept.night,
            Do::Snap => self.snap_begin(),
            Do::Lang(n) => { self.kept.lang = n; crate::lang::set(n); self.words = Words::new(crate::lang::english(), crate::marking::NOTO); }
            _ => {}
        }
        self.wake();
    }
    pub fn dress_up(&mut self) { self.dark = match self.kept.theme { 1 => false, 2 => true, _ => self.window.as_ref().is_some_and(|w| w.theme() == Some(Theme::Dark)) }; }
}
