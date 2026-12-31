//! Writing over several lines: a text on the page, the words of a note.
use winit::keyboard::{Key, NamedKey};

#[derive(Default, Clone)]
pub struct Area { pub text: Vec<char>, pub caret: usize, pub all: bool, pub compose: String }
/// where the text may be broken: not before these, not after those
const CLOSE: &str = "、。，．・：；？！ー」』）］｝〕〉》】々ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮヵヶ),.:;?!]}%”’";
const OPEN: &str = "「『（［｛〔〈《【([{“‘";
/// The lines of a text in a width: from where to where each goes (without its line end).
pub fn lines(t: &[char], width: f32, step: impl Fn(char) -> f32) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let (mut from, mut x, mut good) = (0, 0., None);
    let mut i = 0;
    while i < t.len() {
        if t[i] == '\n' { out.push((from, i)); i += 1; from = i; x = 0.; good = None; continue; }
        if i > from {
            let (p, c) = (t[i - 1], t[i]);
            let word = |c: char| c.is_ascii_graphic();
            if !(word(p) && word(c) && p != '-') && !CLOSE.contains(c) && !OPEN.contains(p) && c != ' ' { good = Some(i); }
        }
        let w = step(t[i]);
        if x + w > width && i > from && t[i] != ' ' {
            let b = good.unwrap_or(i);
            out.push((from, b));
            from = b;
            x = t[b..i].iter().map(|c| step(*c)).sum();
            good = None;
        }
        x += w;
        i += 1;
    }
    out.push((from, t.len()));
    out
}
impl Area {
    pub fn of(s: &str) -> Area { let text: Vec<char> = s.chars().collect(); Area { caret: text.len(), text, ..Default::default() } }
    /// All of it, also what the input method is still making: Android's keyboards settle a word only when the next one begins.
    pub fn string(&self) -> String { self.shown().0.into_iter().collect() }
    /// What is being made becomes a part of the text.
    pub fn settle(&mut self) -> Option<String> { let t = std::mem::take(&mut self.compose); (!t.is_empty()).then(|| { self.write(&t); t }) }
    fn clear(&mut self) { self.text.clear(); self.caret = 0; self.all = false; }
    pub fn write(&mut self, s: &str) {
        if self.all { self.clear(); }
        for c in s.replace("\r\n", "\n").replace('\r', "\n").replace('\t', "    ").chars().filter(|c| *c == '\n' || !c.is_control()) { self.text.insert(self.caret, c); self.caret += 1; }
    }
    pub fn compose(&mut self, s: String) { if self.all && !s.is_empty() { self.clear(); } self.compose = s; }
    /// The text with what the input method is making, and the caret after it.
    pub fn shown(&self) -> (Vec<char>, usize) {
        let mut t = self.text.clone();
        let c: Vec<char> = self.compose.chars().collect();
        let n = c.len();
        t.splice(self.caret..self.caret, c);
        (t, self.caret + n)
    }
    pub fn key(&mut self, key: &Key, text: Option<&str>, rows: &[(usize, usize)]) {
        let n = self.text.len();
        let row = rows.iter().rposition(|r| r.0 <= self.caret).unwrap_or(0);
        let all = std::mem::take(&mut self.all);
        match key {
            Key::Named(NamedKey::Enter) => { self.all = all; self.write("\n"); }
            Key::Named(NamedKey::Backspace) => { if all { self.clear(); } else if self.caret > 0 { self.caret -= 1; self.text.remove(self.caret); } }
            Key::Named(NamedKey::Delete) => { if all { self.clear(); } else if self.caret < n { self.text.remove(self.caret); } }
            Key::Named(NamedKey::ArrowLeft) => self.caret = if all { 0 } else { self.caret.saturating_sub(1) },
            Key::Named(NamedKey::ArrowRight) => self.caret = if all { n } else { (self.caret + 1).min(n) },
            Key::Named(k @ (NamedKey::ArrowUp | NamedKey::ArrowDown)) => {
                let to = if *k == NamedKey::ArrowUp { row.checked_sub(1) } else { Some(row + 1) };
                match (to.and_then(|t| rows.get(t)), rows.get(row)) { (Some(t), Some(r)) => self.caret = (t.0 + self.caret - r.0).min(t.1).min(n), _ => self.caret = if *k == NamedKey::ArrowUp { 0 } else { n } }
            }
            Key::Named(NamedKey::Home) => self.caret = rows.get(row).map_or(0, |r| r.0),
            Key::Named(NamedKey::End) => self.caret = rows.get(row).map_or(n, |r| r.1),
            _ => { self.all = all; if let Some(t) = text.filter(|t| !t.chars().all(char::is_control)) { self.write(t); } }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn cut(s: &str, w: f32) -> Vec<String> { let t: Vec<char> = s.chars().collect(); lines(&t, w, |c| if c.is_ascii() { 0.5 } else { 1. }).into_iter().map(|(a, b)| t[a..b].iter().collect()).collect() }
    #[test]
    fn lines_break_as_they_should() {
        assert_eq!(cut("あいうえお", 3.), ["あいう", "えお"]);
        assert_eq!(cut("あいう。え", 3.), ["あい", "う。え"]);             // no full stop at a line's beginning
        assert_eq!(cut("one two three", 4.), ["one two ", "three"]);
        assert_eq!(cut("a\n\nb", 9.), ["a", "", "b"]);
        assert_eq!(cut("abcdefghij", 2.), ["abcd", "efgh", "ij"]);        // a word longer than the line
        assert_eq!(cut("", 9.), [""]);
    }
    #[test]
    fn words_being_made_are_not_lost() {
        let mut a = Area::of("ab");
        a.caret = 1;
        a.compose("漢字".into());
        assert_eq!(a.string(), "a漢字b");
        assert_eq!((a.settle().as_deref(), a.string().as_str(), a.caret, a.settle()), (Some("漢字"), "a漢字b", 3, None));
    }
    #[test]
    fn the_caret_goes_up_and_down() {
        let mut a = Area::of("あいうえお");
        let r = lines(&a.text, 3., |_| 1.);
        a.key(&Key::Named(NamedKey::ArrowUp), None, &r);
        assert_eq!(a.caret, 2);
        a.write("か\r\nき");
        assert_eq!(a.string(), "あいか\nきうえお");
    }
}
