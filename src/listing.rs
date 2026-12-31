//! The marks on all pages in a list at the side. The pages' texts (and with them
//! their marks) come from the engine one after the other while the list is open.
use super::*;
use crate::marking::{Id, Tool};

pub struct Row { pub id: Id, pub page: usize, pub at: [f32; 4], pub colour: u32, pub tool: Tool, pub words: String }
pub const TALL: f64 = 46.;
/// The letters under boxes (x, y, width, height in shares of the page).
fn under(t: &crate::pdf::Text, l: &[[f32; 4]], most: usize) -> String {
    let mut out = String::new();
    for (c, b) in t.chars.iter().zip(&t.boxes) {
        let (x, y) = ((b[0] + b[2]) / 2., (b[1] + b[3]) / 2.);
        if l.iter().any(|q| x >= q[0] && x <= q[0] + q[2] && y >= q[1] && y <= q[1] + q[3]) { out.push(if c.is_control() { ' ' } else { *c }); if out.chars().count() >= most { break; } }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
impl App {
    pub fn lists(&self) -> bool { self.side == Some(Side::Notes) }
    /// All pages have been read.
    pub fn read_all(&self) -> bool { self.doc.as_ref().is_some_and(|d| d.texts.len() >= d.sizes.len()) }
    /// For the reading notes: page, how far down it, the words under a mark, and its note.
    pub fn memo_marks(&self) -> Vec<(usize, f32, String, String)> {
        let Some(d) = &self.doc else { return vec![] };
        self.all_marks().into_iter().filter(|m| m.1 < d.sizes.len()).map(|(_, page, at, _, tool, boxes, note)| {
            let (w, h) = d.sizes[page];
            let q: Vec<[f32; 4]> = boxes.iter().map(|b| [b[0] / w, b[1] / h, b[2] / w, b[3] / h]).collect();
            let words = if matches!(tool, Tool::Highlight | Tool::Underline | Tool::Strike) { d.texts.get(&page).map_or(String::new(), |t| under(t, &q, 5000)) } else { String::new() };
            (page, at[1] / h, words, note)
        }).collect()
    }
    /// Brings the list up to date.
    pub fn list_marks(&mut self) {
        let Some(d) = &self.doc else { return };
        let key = (self.gen, self.marks_now(), d.texts.len());
        if self.m.listed == key { return; }
        let mut l: Vec<Row> = self.all_marks().into_iter().filter(|m| m.1 < d.sizes.len()).map(|(id, page, at, colour, tool, boxes, words)| {
            let words = if words.trim().is_empty() && matches!(tool, Tool::Highlight | Tool::Underline | Tool::Strike) {
                let (w, h) = d.sizes[page];
                let q: Vec<[f32; 4]> = boxes.iter().map(|b| [b[0] / w, b[1] / h, b[2] / w, b[3] / h]).collect();
                d.texts.get(&page).map_or(String::new(), |t| under(t, &q, 60))
            } else { words.split_whitespace().collect::<Vec<_>>().join(" ") };
            Row { id, page, at, colour, tool, words }
        }).collect();
        l.sort_by(|a, b| a.page.cmp(&b.page).then(((a.at[1] / 6.) as i32).cmp(&((b.at[1] / 6.) as i32))).then(a.at[0].total_cmp(&b.at[0])));
        (self.m.list, self.m.listed) = (l, key);
    }
    pub fn go_mark(&mut self, i: usize) {
        let Some((id, page, at)) = self.m.list.get(i).map(|r| (r.id, r.page, r.at)) else { return };
        self.commit();
        let part = (at[1] / self.points(page).1 - 0.12).max(0.);
        self.jump(&Goes::Page(page, Some(part)));
        self.pick(id);
    }
    pub fn draw_note(&mut self, c: &mut Canvas, k: &Colours, i: usize, b: Rect) {
        let s = self.s;
        let px = |v: f64| (v * s).round() as i32;
        let r = &self.m.list[i];
        let (tool, col, page) = (r.tool, r.colour, r.page);
        let words = if r.words.is_empty() { Tool::name(tool).to_string() } else { r.words.clone() };
        c.fill(Rect::new(b.x + px(8.), b.y + px(9.), px(4.), b.h - px(18.)), col);
        let (x, z) = (b.x + px(20.), 13. * s as f32);
        let wide = (b.x + b.w - x - px(8.)) as f32;
        let mut t = words;
        if self.words.wide(&t, z) > wide { while !t.is_empty() && self.words.wide(&format!("{t}…"), z) > wide { t.pop(); } t.push('…'); }
        self.words.put(c, &t, x as f32, b.y + px(15.), z, k.text);
        self.words.put(c, &say!("{} ページ　{}", "Page {}  {}", page + 1, Tool::name(tool)), x as f32, b.y + px(33.), 11.5 * s as f32, k.soft);
        c.fill(Rect::new(b.x + px(8.), b.y + b.h - 1, b.w - px(16.), 1), k.line);
        self.buttons.push((b, Do::Go(i)));
    }
}
