//! Pages with many marks, kept as pictures: what is drawn once is not drawn again. When marks come or go, only the place
//! they cover is made anew. A page with thousands of pen strokes then costs no more than an empty one while it is written on.
use crate::marks::Mark;
use crate::paint::{Canvas, Rect};
use crate::pdf::Pic;
use std::collections::HashSet;
use std::sync::Arc;

/// Fewer marks than this are drawn each time.
pub const MANY: usize = 24;
/// from: the page's own picture that is under it; solid: how places to be blacked out look; used: when it was last shown.
pub struct Layer { pub page: usize, from: usize, solid: bool, used: u64, marks: Vec<Arc<Mark>>, pub pic: Pic }
#[derive(Default)]
pub struct Layers { l: Vec<Layer>, turn: u64 }

fn union(a: Option<Rect>, b: Rect) -> Rect { a.map_or(b, |a| { let (x, y) = (a.x.min(b.x), a.y.min(b.y)); Rect::new(x, y, (a.x + a.w).max(b.x + b.w) - x, (a.y + a.h).max(b.y + b.h) - y) }) }
pub fn meet(a: Rect, b: Rect) -> bool { a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h }

/// What has to be made anew for `new` to be there in place of `old`: a place, and whether the marks from this number on can
/// simply be put on top. None: nothing. place: where a mark is.
fn anew(old: &[Arc<Mark>], new: &[Arc<Mark>], all: Rect, place: impl Fn(&Mark) -> Rect) -> Option<(Rect, Option<usize>)> {
    let same = old.iter().zip(new).take_while(|(a, b)| Arc::ptr_eq(a, b)).count();
    if same == old.len() {
        return new[same..].iter().fold(None, |r, m| Some(union(r, place(m)))).map(|r| (r, Some(same)));
    }
    let set = |l: &[Arc<Mark>]| -> HashSet<*const Mark> { l.iter().map(Arc::as_ptr).collect() };
    let (was, now) = (set(&old[same..]), set(&new[same..]));
    let stay = |l: &[Arc<Mark>], other: &HashSet<*const Mark>| -> Vec<*const Mark> { l[same..].iter().map(Arc::as_ptr).filter(|p| other.contains(p)).collect() };
    // those that stay lie over one another as before; else all of it
    if stay(old, &now) != stay(new, &was) { return Some((all, None)); }
    let gone = old[same..].iter().filter(|m| !now.contains(&Arc::as_ptr(m)));
    let come = new[same..].iter().filter(|m| !was.contains(&Arc::as_ptr(m)));
    gone.chain(come).fold(None, |r, m| Some(union(r, place(m)))).map(|r| (r, None))
}
impl Layers {
    /// Those not shown for some frames go.
    pub fn next(&mut self) { self.turn += 1; let t = self.turn; self.l.retain(|l| l.used + 6 > t); }
    pub fn drop_page(&mut self, page: usize) { self.l.retain(|l| l.page != page); }
    pub fn clear(&mut self) { self.l.clear(); }
    /// The layer of a page of this size, or a new one of the page alone, taken out to be brought up to date.
    pub fn take(&mut self, page: usize, base: &Pic, solid: bool) -> Layer {
        let from = base.px.as_ptr() as usize;
        match self.l.iter().position(|l| l.page == page && (l.pic.w, l.pic.h) == (base.w, base.h)) {
            Some(i) => { let l = self.l.swap_remove(i); if l.from == from && l.solid == solid { return l; } }
            None => {}
        }
        Layer { page, from, solid, used: 0, marks: vec![], pic: Pic { w: base.w, h: base.h, px: base.px.clone() } }
    }
    pub fn put(&mut self, mut l: Layer) { l.used = self.turn; self.l.push(l); }
}
impl Layer {
    /// Makes it show `new`; where it has changed. draw: one mark, on a page that begins at 0, 0.
    pub fn show(&mut self, base: &Pic, new: Vec<Arc<Mark>>, place: impl Fn(&Mark) -> Rect, mut draw: impl FnMut(&mut Canvas, &Mark)) -> Option<Rect> {
        let all = Rect::new(0, 0, base.w as i32, base.h as i32);
        let change = anew(&self.marks, &new, all, &place);
        if let Some((r, top)) = change {
            let mut c = Canvas { px: &mut self.pic.px, w: all.w, h: all.h, clip: r, night: false, glow: false };
            if top.is_none() { c.picture(all, base); }
            for m in &new[top.unwrap_or(0)..] { if meet(place(m), r) { draw(&mut c, m); } }
        }
        self.marks = new;
        change.map(|c| c.0)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::marks::What;
    fn note(x: f32) -> Arc<Mark> { Arc::new(Mark { what: What::Note { x, y: 0. }, c: "#ff0000".into(), s: String::new(), m: String::new(), own: String::new(), hand: vec![] }) }
    fn at(m: &Mark) -> Rect { if let What::Note { x, .. } = m.what { Rect::new(x as i32, 0, 10, 10) } else { panic!() } }
    #[test]
    fn only_what_changed_is_made_anew() {
        let l: Vec<_> = (0..5).map(|i| note(i as f32 * 20.)).collect();
        let all = Rect::new(0, 0, 100, 10);
        assert_eq!(anew(&l, &l, all, at), None);
        assert_eq!(anew(&l[..3], &l, all, at), Some((Rect::new(60, 0, 30, 10), Some(3))));
        assert_eq!(anew(&l, &[l[0].clone(), l[2].clone(), l[3].clone(), l[4].clone()], all, at), Some((Rect::new(20, 0, 10, 10), None)));
        // one that comes below the others, as a highlight does; and two that changed places
        assert_eq!(anew(&l[1..], &l, all, at), Some((Rect::new(0, 0, 10, 10), None)));
        assert_eq!(anew(&l[..2], &[l[1].clone(), l[0].clone()], all, at), Some((all, None)));
        assert_eq!(anew(&l[..1], &[], all, at), Some((Rect::new(0, 0, 10, 10), None)));
    }
    #[test]
    fn a_layer_looks_as_if_all_were_drawn() {
        let base = Pic { w: 100, h: 10, px: vec![0xffffff; 1000] };
        let draw = |c: &mut Canvas, m: &Mark| { let r = at(m); c.marker(Rect::new(r.x, r.y, r.w, r.h), 0x8080ff); };
        // they lie over one another
        let l: Vec<_> = (0..12).map(|i| note(i as f32 * 7.)).collect();
        let mut s = Layers::default();
        for n in [12usize, 3, 7, 0, 12] {
            let new: Vec<_> = l.iter().enumerate().filter(|(i, _)| n == 12 || i % (n + 1) != 1).map(|x| x.1.clone()).collect();
            let mut a = s.take(4, &base, false);
            a.show(&base, new.clone(), at, draw);
            let mut px = base.px.clone();
            let mut c = Canvas { px: &mut px, w: 100, h: 10, clip: Rect::new(0, 0, 100, 10), night: false, glow: false };
            for m in &new { draw(&mut c, m); }
            assert!(a.pic.px == px, "{n}");
            s.put(a);
        }
    }
}
