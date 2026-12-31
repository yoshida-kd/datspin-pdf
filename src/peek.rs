//! Where a link leads, in a small window beside the pointer: a reference or a figure is looked at without leaving the page.
//! For a link to the web, its address.
use super::*;
use std::sync::mpsc::TryRecvError;

/// How long the pointer rests on a link before.
const AFTER: Duration = Duration::from_millis(600);
/// The page is that much wider than the window for it: only its margins are cut.
const LARGER: f32 = 1.16;
pub struct Peek { goes: Goes, at: (f64, f64), since: Instant, come: Option<Receiver<Option<Pic>>>, pic: Option<Pic>, over: bool }
impl App {
    /// The pointer is here: over which link?
    pub fn peek_at(&mut self, x: f64, y: f64) {
        let new = if self.p.is_some() || self.e.is_some() || self.draws() || self.ask.is_some() || self.extra || self.looking || self.button_at(x, y).is_some() { None } else { self.link(x, y).cloned() };
        if new.as_ref() == self.peek.as_ref().map(|p| &p.goes) { return; }
        if self.peek.take().is_some_and(|p| p.pic.is_some() || p.over) { self.wake(); }
        self.peek = new.map(|goes| Peek { goes, at: (x, y), since: Instant::now(), come: None, pic: None, over: false });
    }
    /// Its size: as wide as the page is well read, not larger than the window.
    fn peek_size(&self) -> (i32, i32) { self.peek_gap().map_or(((720. * self.s).min(self.size.0 * 0.8) as i32, (250. * self.s).min(self.size.1 * 0.4) as i32), |g| (g.1, (g.1 as f64 * 0.7).min(self.view().3 * 0.7) as i32)) }
    /// Beside the page, where there is room enough to read it: from where on, how wide.
    fn peek_gap(&self) -> Option<(i32, i32)> {
        let r = self.sheet(self.on_screen().next()?);
        let (left, _, vw, _) = self.view();
        let by = (12. * self.s) as i32;
        let end = if self.lane() > 0. { r.x + r.w } else { (left + vw - ROLL * self.s) as i32 };
        [(r.x + r.w + by, end - r.x - r.w - 2 * by), (left as i32 + by, r.x - left as i32 - 2 * by)].into_iter().find(|g| f64::from(g.1) >= 340. * self.s).map(|g| (g.0, g.1.min((720. * self.s) as i32)))
    }
    /// At each turn of the loop. When to look again.
    pub fn peek_come(&mut self) -> Option<Instant> {
        let wide = (self.peek_size().0 as f32 * LARGER) as i32;
        // the engine does one thing at a time that is asked of it, and a new one takes the place of one that waits
        let free = self.blacking.is_none() && self.busy.is_none();
        let sizes = self.doc.as_ref().map(|d| &d.sizes);
        let p = self.peek.as_mut()?;
        if p.pic.is_some() || p.over { return None; }
        let due = p.since + AFTER;
        if Instant::now() < due { return Some(due); }
        let mut wake = false;
        match (&p.goes, &p.come) {
            (Goes::Web(_), _) => { p.over = true; wake = true; }
            (Goes::Page(i, _), None) if free => {
                let z = *sizes?.get(*i)?;
                p.come = Some(self.engine.picture_begin(*i, wide as usize, ((wide as f32 * z.1 / z.0) as usize).clamp(1, 20_000)));
            }
            (Goes::Page(..), None) => {}
            (Goes::Page(..), Some(r)) => match r.try_recv() {
                Ok(Some(q)) => { p.pic = Some(q); wake = true; }
                Ok(None) | Err(TryRecvError::Disconnected) => p.over = true,
                Err(TryRecvError::Empty) => {}
            },
        }
        if wake { self.wake(); return None; }
        Some(Instant::now() + Duration::from_millis(8))
    }
    pub fn draw_peek(&mut self, c: &mut Canvas, k: &Colours) {
        let Some(p) = self.peek.take() else { return };
        let (s, (w, h)) = (self.s, self.peek_size());
        let px = |v: f64| (v * s).round() as i32;
        let (left, top, vw, vh) = self.view();
        // under the pointer, or above it where there is no room; the link itself stays in sight
        let place = |w: i32, h: i32| { let x = (p.at.0 as i32 - w / 3).min((left + vw) as i32 - w - px(16.)).max(left as i32 + px(4.)); let y = p.at.1 as i32 + px(22.); Rect::new(x, if y + h > (top + vh) as i32 { (p.at.1 as i32 - h - px(18.)).max(top as i32) } else { y }, w, h) };
        match (&p.goes, &p.pic) {
            (Goes::Web(u), _) if p.over => {
                let z = 13. * s as f32;
                let mut t: String = u.chars().filter(|c| !c.is_control()).take(300).collect();
                while self.words.wide(&t, z) > w as f32 && t.pop().is_some() {}
                let b = place(self.words.wide(&t, z) as i32 + px(20.), px(28.));
                c.button(b, k.panel, k.line, px(5.));
                self.words.put(c, &t, (b.x + px(10.)) as f32, b.y + b.h / 2, z, k.text);
            }
            (Goes::Page(i, part), Some(q)) => {
                let h = h.min(q.h as i32);
                let b = self.peek_gap().map_or_else(|| place(w + 2, h + 2), |g| Rect::new(g.0, (p.at.1 as i32 - h / 3).min((top + vh) as i32 - h - px(8.)).max(top as i32 + px(6.)), w + 2, h + 2));
                // a little above the place, so that its first line is whole
                let from = ((part.unwrap_or(0.) * q.h as f32) as i32 - px(10.)).clamp(0, q.h as i32 - h);
                c.fill(Rect::new(b.x - 1, b.y - 1, b.w + 2, b.h + 2), k.line);
                let all = c.clip;
                c.clip = b.within(all);
                c.picture(Rect::new(b.x + 1 - (q.w as i32 - w) / 2, b.y + 1 - from, q.w as i32, q.h as i32), q);
                if c.night { c.invert(b); }
                let t = say!("{} ページ", "page {}", i + 1);
                let z = 12. * s as f32;
                let tw = self.words.wide(&t, z) as i32 + px(12.);
                let r = Rect::new(b.x + b.w - tw - px(5.), b.y + px(5.), tw, px(20.));
                c.button(r, k.main, k.main, px(4.));
                self.words.put(c, &t, (r.x + px(6.)) as f32, r.y + r.h / 2, z, 0xffffff);
                c.clip = all;
            }
            _ => {}
        }
        self.peek = Some(p);
    }
    /// Where the words chosen end, or are seen last; the page they are on.
    fn chosen_end(&self) -> Option<(usize, Rect)> {
        if self.draws() || self.p.is_some() || self.e.is_some() || self.ask.is_some() || self.extra || self.looking || self.drag != Drag::None { return None; }
        let (a, b) = self.range().filter(|(a, b)| a != b)?;
        let page = (a.0..=b.0).rev().find(|i| self.on_screen().contains(i))?;
        let t = self.doc.as_ref().and_then(|d| d.texts.get(&page))?;
        let l = lines(t, if page == a.0 { a.1 } else { 0 }, if page == b.0 { b.1 } else { t.chars.len() });
        let r = self.sheet(page);
        let (_, top, _, h) = self.view();
        let on = |q: &[f32; 4]| { let f = |v: f32, o: i32, z: i32| o + (v * z as f32) as i32; let (x, y) = (f(q[0], r.x, r.w), f(q[1], r.y, r.h)); Rect::new(x, y, f(q[2], r.x, r.w) - x, f(q[3], r.y, r.h) - y) };
        l.iter().rev().map(on).find(|q| f64::from(q.y + q.h) > top && f64::from(q.y) < top + h).map(|q| (page, q))
    }
    const DONE: [(&'static str, u8); 4] = [("コピー", 0), ("引用つき", 1), ("蛍光ペン", 2), ("コメント", 3)];
    fn chosen_wide(&self) -> i32 { ((if lang::english() { 124. } else { 104. }) * self.s) as i32 }
    /// Is there no room for them beside the page? Then they are in the bar.
    pub fn beside_no(&self) -> bool { self.one_bar() && self.chosen_end().is_some_and(|(p, _)| { let r = self.sheet(p); r.x + r.w + self.chosen_wide() + (22. * self.s) as i32 > self.size.0 as i32 }) }
    /// What can be done with the words just chosen, from x on.
    pub fn draw_words(&mut self, c: &mut Canvas, k: &Colours, mut x: i32, mid: i32) -> i32 { for (t, n) in Self::DONE { x += self.small(c, k, x, mid, tr(t), Do::Chosen(n), false) + (5. * self.s) as i32; } x }
    /// The same on the height of the words, beside the page: nothing lies on what is read. In a small window under the words.
    pub fn draw_chosen(&mut self, c: &mut Canvas, k: &Colours) {
        let Some((page, at)) = self.chosen_end() else { return };
        if self.beside_no() { return; }
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        if self.one_bar() {
            let (r, w, (_, top, _, h)) = (self.sheet(page), self.chosen_wide(), self.view());
            let tall = px(34.) * 4 + px(8.);
            let b = Rect::new(r.x + r.w + px(6.), at.y.min((top + h) as i32 - tall - px(6.)).max(top as i32 + px(6.)), w, tall);
            c.button(b, k.panel, k.line, px(8.));
            self.buttons.push((b, Do::List));
            for (i, (t, n)) in Self::DONE.into_iter().enumerate() {
                let q = Rect::new(b.x + px(4.), b.y + px(4.) + px(34.) * i as i32, w - px(8.), px(34.));
                c.flat(q, false, q.has(self.mouse.0, self.mouse.1), k, px(6.));
                self.words.put(c, tr(t), (q.x + px(10.)) as f32, q.y + q.h / 2, 14. * s as f32, k.text);
                self.buttons.push((q, Do::Chosen(n)));
            }
            return;
        }
        let z = 14. * s as f32;
        let w = Self::DONE.iter().map(|q| self.words.wide(tr(q.0), z) as i32 + px(25.)).sum::<i32>() + px(11.);
        let gap = px(6.);
        let b = self.next_to(Rect::new(at.x, at.y - gap, at.w, at.h + 2 * gap), w, px(40.));
        c.button(b, k.panel, k.line, px(7.));
        self.buttons.push((b, Do::List));
        self.draw_words(c, k, b.x + px(8.), b.y + b.h / 2);
    }
    pub fn act_chosen(&mut self, n: u8) {
        match n {
            0 => { self.copy(); self.message = tr("コピーしました。").into(); self.marked = None; }
            1 => { self.act_paper(Do::Quote); self.marked = None; }
            2 => { self.mark_chosen(); self.marked = None; }
            _ => self.comment_chosen(),
        }
        self.wake();
    }
}
