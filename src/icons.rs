//! The pictures on the buttons: lines as wide as those of the tools (marking.rs, icon), in a box of 20.
use super::*;

/// The picture of what a button does, about its middle; false: it has none, its words are shown.
pub fn draw(c: &mut Canvas, s: f32, d: Do, (x, y): (f32, f32), col: u32) -> bool {
    let w = 1.5 * s;
    let mut l = |p: &[(f32, f32)], w: f32| c.line(&p.iter().map(|q| (x + q.0 * s, y + q.1 * s)).collect::<Vec<_>>(), w, col, false);
    // straight pieces, so that corners stay
    macro_rules! path { ($($p:expr),+) => { for e in [$($p),+].windows(2) { l(e, w); } } }
    macro_rules! ring { ($x:expr, $y:expr, $r:expr) => { l(&(0..=24).map(|i| { let t = i as f32 / 24. * std::f32::consts::TAU; ($x + $r * t.cos(), $y + $r * t.sin()) }).collect::<Vec<_>>(), w) } }
    match d {
        Do::Open => path!((-8., 6.5), (-8., -6.), (-3., -6.), (-1., -3.5), (8., -3.5), (8., 6.5), (-8., 6.5)),
        Do::Home => { path!((-8., -0.5), (0., -7.5), (8., -0.5)); path!((-6., -2.), (-6., 7.5), (6., 7.5), (6., -2.)); path!((-1.8, 7.5), (-1.8, 2.5), (1.8, 2.5), (1.8, 7.5)); }
        Do::ShelfAt(0) => { ring!(0., 0., 7.5); path!((0., -4.5), (0., 0.), (3.5, 2.)); }
        Do::ShelfAt(1) | Do::ShelfStar(0) => { let p: Vec<(f32, f32)> = (0..=10).map(|i| { let (t, r) = (i as f32 * std::f32::consts::PI / 5., if i % 2 == 0 { 8. } else { 3.5 }); (r * t.sin(), -r * t.cos()) }).collect(); for e in p.windows(2) { l(e, w); } }
        Do::ShelfStar(_) => { let p: Vec<(f32, f32)> = (0..10).map(|i| { let (t, r) = (i as f32 * std::f32::consts::PI / 5., if i % 2 == 0 { 8. } else { 3.6 }); (x + r * t.sin() * s, y - r * t.cos() * s) }).collect(); c.outlines(&[p], col, false); }
        Do::ShelfPick(1..) => { l(&[(-4., 5.5), (-7.5, 4.), (-8., 1.), (-6., -1.5), (-4.5, -1.8), (-3.5, -4.8), (0., -6.3), (3.4, -4.8), (4.6, -1.6), (7., -0.8), (8.2, 2.), (7., 4.8), (4.5, 5.5)], w); path!((-4., 5.5), (4.5, 5.5)); }
        Do::ShelfAt(3..) | Do::ShelfDir(_) | Do::ShelfPick(_) | Do::ShelfOf(_) => path!((-8., 6.5), (-8., -6.), (-3., -6.), (-1., -3.5), (8., -3.5), (8., 6.5), (-8., 6.5)),
        Do::ShelfRows(true) => for y in [-6., 0., 6.] { path!((-7., y), (7., y)); },
        Do::ShelfRows(false) => for (a, b) in [(-7., -7.), (1.5, -7.), (-7., 1.5), (1.5, 1.5)] { path!((a, b), (a + 5.5, b), (a + 5.5, b + 5.5), (a, b + 5.5), (a, b)); },
        Do::Thumbs => { path!((-8., -7.), (8., -7.), (8., 7.), (-8., 7.), (-8., -7.)); path!((-2.5, -7.), (-2.5, 7.)); path!((-5.8, -3.5), (-4.7, -3.5)); path!((-5.8, 0.), (-4.7, 0.)); }
        Do::Marks => for (y, a) in [(-5.5, -3.5), (0., -0.5), (5.5, -0.5)] { path!((a, y), (8., y)); path!((a - 4., y), (a - 3.9, y)); },
        Do::Notes | Do::ShelfAt(2) => { path!((-6.5, -8.), (6.5, -8.), (6.5, 8.), (-6.5, 8.), (-6.5, -8.)); path!((-3., -4.), (3., -4.)); path!((-3., 0.), (3., 0.)); path!((-3., 4.), (0.5, 4.)); }
        Do::SketchBack => { path!((-7., -2.), (3., -2.)); l(&[(3., -2.), (6.4, -0.4), (7.4, 2.2), (6.4, 4.8), (3., 6.4)], w); path!((3., 6.4), (-3., 6.4)); path!((-3., -6.), (-7., -2.), (-3., 2.)); }
        Do::Back => { path!((7., 0.), (-7., 0.)); path!((-1.5, -5.5), (-7., 0.), (-1.5, 5.5)); }
        Do::Forth => { path!((-7., 0.), (7., 0.)); path!((1.5, -5.5), (7., 0.), (1.5, 5.5)); }
        Do::Less => path!((-5., 0.), (5., 0.)),
        Do::More | Do::NewTab => { path!((-5., 0.), (5., 0.)); path!((0., -5.), (0., 5.)); }
        Do::Look => { for k in [-1., 1.] { l(&[(-8.5, 0.), (-5.5, 3.8 * k), (0., 6. * k), (5.5, 3.8 * k), (8.5, 0.)], w); } ring!(0., 0., 2.4); }
        Do::Find => { ring!(-1.5, -1.5, 5.8); path!((2.7, 2.7), (7.5, 7.5)); }
        Do::Lane => path!((-8., -7.), (8., -7.), (8., 4.), (0.5, 4.), (-3.5, 8.), (-3.5, 4.), (-8., 4.), (-8., -7.)),
        Do::Marking | Do::ShelfName(_) => { path!((-7., 7.5), (-5.2, 2.), (4., -7.5), (7.5, -4.), (-1.7, 5.7), (-7., 7.5)); path!((-5.2, 2.), (-1.7, 5.7)); }
        Do::Extra | Do::Kit => for x in [-6., 0., 6.] { l(&[(x, 0.)], 2.6 * s); },
        Do::Print => { path!((-4.5, -3.), (-4.5, -8.), (4.5, -8.), (4.5, -3.)); path!((-4.5, 4.), (-8., 4.), (-8., -3.), (8., -3.), (8., 4.), (4.5, 4.)); path!((-4.5, 1.), (4.5, 1.), (4.5, 8.), (-4.5, 8.), (-4.5, 1.)); }
        Do::Save | Do::EditSave => { path!((-7.5, -7.5), (4., -7.5), (7.5, -4.), (7.5, 7.5), (-7.5, 7.5), (-7.5, -7.5)); path!((-4., 7.5), (-4., 1.5), (4., 1.5), (4., 7.5)); path!((-3.5, -7.5), (-3.5, -3.5), (2.5, -3.5), (2.5, -7.5)); }
        Do::SaveAs | Do::EditAs => { path!((-0.5, 7.5), (-7.5, 7.5), (-7.5, -7.5), (4., -7.5), (7.5, -4.), (7.5, -1.)); path!((-3.5, -7.5), (-3.5, -3.5), (2.5, -3.5), (2.5, -7.5)); path!((5., 1.8), (5., 8.2)); path!((1.8, 5.), (8.2, 5.)); }
        Do::Undo => { l(&[(-7., -3.), (2.5, -3.), (6., -1.5), (7.2, 1.7), (6., 5.), (2.5, 6.5), (-2., 6.5)], w); path!((-3., -7.), (-7., -3.), (-3., 1.)); }
        Do::Redo => { l(&[(7., -3.), (-2.5, -3.), (-6., -1.5), (-7.2, 1.7), (-6., 5.), (-2.5, 6.5), (2., 6.5)], w); path!((3., -7.), (7., -3.), (3., 1.)); }
        Do::Before => path!((-5., 2.5), (0., -2.5), (5., 2.5)),
        Do::Next => path!((-5., -2.5), (0., 2.5), (5., -2.5)),
        Do::Shut | Do::ShutTab(_) => { path!((-3.8, -3.8), (3.8, 3.8)); path!((3.8, -3.8), (-3.8, 3.8)); }
        _ => return false,
    }
    true
}
pub trait Flat { fn flat(&mut self, r: Rect, on: bool, over: bool, k: &Colours, round: i32); }
impl Flat for Canvas<'_> {
    /// Where one can press: nothing of its own to be seen, a breath of colour under the pointer, a tint while it is on.
    fn flat(&mut self, r: Rect, on: bool, over: bool, k: &Colours, round: i32) { if on || over { let c = if on { k.tint } else { k.over }; self.button(r, c, c, round); } }
}
impl App {
    /// A button of the bars at x, from the right side or the left: its picture, its words, or both. How wide it is.
    #[allow(clippy::too_many_arguments)]
    pub fn press_place(&mut self, c: &mut Canvas, k: &Colours, x: i32, mid: i32, t: &str, d: Do, on: bool, words: bool, right: bool) -> i32 {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let z = 14. * s as f32;
        let w = self.press_wide(t, d, words);
        let r = Rect::new(if right { x - w } else { x }, mid - px(17.), w, px(34.));
        c.flat(r, on, r.has(self.mouse.0, self.mouse.1), k, px(8.));
        let col = if on { k.ink } else { k.text };
        let seen = draw(c, s as f32, d, ((r.x + px(if words { 19. } else { 17. })) as f32, mid as f32), if on { k.ink } else { k.soft });
        if !seen || words { self.words.put(c, t, (r.x + px(if seen { 35. } else { 12. })) as f32, mid, z, col); }
        self.buttons.push((r, d));
        w
    }
    pub fn press_wide(&mut self, t: &str, d: Do, words: bool) -> i32 { wide(&mut self.words, self.s, t, d, words) }
}
pub fn wide(w: &mut Words, s: f64, t: &str, d: Do, words: bool) -> i32 {
    let px = |v: f64| (v * s).round() as i32;
    let seen = has(d);
    if seen && !words { return px(34.); }
    w.wide(t, 14. * s as f32) as i32 + px(if seen { 47. } else { 24. })
}
pub fn has(d: Do) -> bool { matches!(d, Do::Home | Do::SketchBack | Do::ShelfRows(_) | Do::Open | Do::Thumbs | Do::Marks | Do::Notes | Do::Back | Do::Forth | Do::Less | Do::More | Do::Look | Do::Find | Do::Lane | Do::Marking | Do::Extra | Do::Kit | Do::NewTab | Do::Print | Do::Save | Do::EditSave | Do::SaveAs | Do::EditAs | Do::Undo | Do::Redo | Do::Before | Do::Next | Do::Shut | Do::ShutTab(_)) }
