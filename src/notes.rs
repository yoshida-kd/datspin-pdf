//! Speaker notes: a .pdfpc file beside the PDF (pdfpc's format 2) and the little Markdown notes are written in.
use std::collections::HashMap;

#[derive(Default)]
pub struct Notes { pub of: HashMap<usize, String>, pub markdown: bool }
/// None when the file is not one. Missing and unknown keys are let pass.
pub fn read(text: &str) -> Option<Notes> {
    let d: serde_json::Value = serde_json::from_str(text).ok()?;
    let mut n = Notes { markdown: d["disableMarkdown"] != true, ..Default::default() };
    for p in d["pages"].as_array().into_iter().flatten() {
        if let (Some(i), Some(s)) = (p["idx"].as_u64(), p["note"].as_str()) { if !s.trim().is_empty() { n.of.insert(i as usize, s.to_string()); } }
    }
    Some(n)
}
/// The file's text with the note of a page changed (empty: none); everything else in it stays. None: it is not such a file.
pub fn with(text: Option<&str>, page: usize, note: &str) -> Option<String> {
    let mut d: serde_json::Value = match text { Some(t) => serde_json::from_str(t).ok()?, None => serde_json::json!({ "pdfpcFormat": 2, "disableMarkdown": false, "pages": [] }) };
    let o = d.as_object_mut()?;
    let l = o.entry("pages").or_insert_with(|| serde_json::json!([])).as_array_mut()?;
    match l.iter_mut().find(|p| p["idx"].as_u64() == Some(page as u64)) {
        Some(p) => { p.as_object_mut()?.insert("note".into(), note.into()); }
        None if note.is_empty() => {}
        None => { let at = l.iter().position(|p| p["idx"].as_u64().is_some_and(|i| i > page as u64)).unwrap_or(l.len()); l.insert(at, serde_json::json!({ "idx": page, "label": (page + 1).to_string(), "overlay": 0, "note": note })); }
    }
    serde_json::to_string_pretty(&d).ok()
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look { Plain, Bold, Lean, Code }
/// A paragraph: how far in it lies, what stands before it, its letters each with its look; a heading is larger.
#[derive(PartialEq, Debug)]
pub struct Para { pub deep: usize, pub mark: String, pub text: Vec<(char, Look)>, pub head: bool }

fn inline(s: &str, look: Look, out: &mut Vec<(char, Look)>) {
    let c: Vec<char> = s.chars().collect();
    let find = |from: usize, what: &[char]| (from..c.len().saturating_sub(what.len() - 1)).find(|&i| c[i..i + what.len()] == *what);
    let text = |a: usize, b: usize| c[a..b].iter().collect::<String>();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '`' {
            let n = c[i..].iter().take_while(|x| **x == '`').count();
            if let Some(e) = find(i + n, &vec!['`'; n]).filter(|e| *e > i + n) { out.extend(c[i + n..e].iter().map(|x| (*x, Look::Code))); i = e + n; continue; }
        } else if c[i..].starts_with(&['*', '*']) {
            if let Some(e) = find(i + 2, &['*', '*']).filter(|e| *e > i + 2) { inline(&text(i + 2, e), Look::Bold, out); i = e + 2; continue; }
        } else if c[i] == '*' && c.get(i + 1).is_some_and(|x| !x.is_whitespace() && *x != '*') {
            if let Some(e) = find(i + 1, &['*']).filter(|e| !c[*e - 1].is_whitespace()) { inline(&text(i + 1, e), Look::Lean, out); i = e + 1; continue; }
        } else if c[i] == '$' {
            if let Some(e) = find(i + 1, &['$']).filter(|e| *e > i + 1) { out.extend(c[i..=e].iter().map(|x| (*x, look))); i = e + 1; continue; }
        } else if c[i] == '[' {
            // a link: its words
            if let Some(e) = find(i + 1, &[']', '(']) { if let Some(z) = find(e + 2, &[')']) { inline(&text(i + 1, e), look, out); i = z + 1; continue; } }
        }
        out.push((c[i], look));
        i += 1;
    }
}
pub fn paragraphs(text: &str, markdown: bool) -> Vec<Para> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    if !markdown { return text.split('\n').map(|l| Para { deep: 0, mark: String::new(), text: l.chars().map(|c| (c, Look::Plain)).collect(), head: false }).collect(); }
    let mut out: Vec<Para> = vec![];
    let (mut open, mut fence, mut lists) = (false, false, Vec::<usize>::new());
    for line in text.split('\n') {
        let bare = line.trim_start();
        if bare.starts_with("```") { fence = !fence; open = false; continue; }
        if fence { out.push(Para { deep: 0, mark: String::new(), text: line.chars().map(|c| (c, Look::Code)).collect(), head: false }); continue; }
        if bare.is_empty() { open = false; continue; }
        let digits = bare.chars().take_while(char::is_ascii_digit).count();
        let item = if let Some(r) = ["- ", "* ", "+ "].iter().find_map(|m| bare.strip_prefix(m)) { Some(("・".to_string(), r)) }
            else if digits > 0 && (bare[digits..].starts_with(". ") || bare[digits..].starts_with(") ")) { Some((format!("{}. ", &bare[..digits]), &bare[digits + 2..])) } else { None };
        let mut t = vec![];
        if let Some((mark, rest)) = item {
            let deep = line[..line.len() - bare.len()].replace('\t', "    ").len();
            while lists.last().is_some_and(|d| *d > deep) { lists.pop(); }
            if lists.last().is_none_or(|d| *d < deep) { lists.push(deep); }
            inline(rest.trim(), Look::Plain, &mut t);
            out.push(Para { deep: lists.len(), mark, text: t, head: false });
            open = true;
            continue;
        }
        let h = bare.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&h) && bare[h..].starts_with(' ') {
            inline(bare[h..].trim(), Look::Bold, &mut t);
            out.push(Para { deep: 0, mark: String::new(), text: t, head: true });
            (open, lists) = (false, vec![]);
            continue;
        }
        inline(line.trim(), Look::Plain, &mut t);
        match out.last_mut().filter(|_| open) {
            Some(p) => { p.text.push(('\n', Look::Plain)); p.text.extend(t); }
            None => { lists.clear(); out.push(Para { deep: 0, mark: String::new(), text: t, head: false }); open = true; }
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_sample_is_read() {
        let n = read(&std::fs::read_to_string("tests/data/sample.pdfpc").unwrap()).unwrap();
        let p = paragraphs(&n.of[&1], n.markdown);
        let s = |p: &Para| p.text.iter().map(|c| c.0).collect::<String>();
        assert_eq!(p.iter().map(s).collect::<Vec<_>>(), ["はじめに結論を言う。", "例を一つ挙げる", "式は $x^2 + y^2 = 1$", "最後に質問を受ける。"]);
        assert_eq!((p[0].text[4], p[1].deep, p[1].mark.as_str(), p[3].deep), (('結', Look::Bold), 1, "・", 0));
        assert!(read("{").is_none() && read("[1]").unwrap().of.is_empty());
    }
    #[test]
    fn a_note_is_written_back() {
        let t = std::fs::read_to_string("tests/data/sample.pdfpc").unwrap();
        let t = with(Some(&t), 0, "はじめに").unwrap();
        let n = read(&t).unwrap();
        assert_eq!((n.of[&0].as_str(), n.of.len()), ("はじめに", 2));
        assert_eq!(read(&with(Some(&t), 1, "").unwrap()).unwrap().of.len(), 1);
        assert_eq!(read(&with(None, 3, "x").unwrap()).unwrap().of[&3], "x");
        assert!(with(Some("[]"), 0, "x").is_none());
    }
    #[test]
    fn marks_that_are_not_closed_stay() {
        let p = paragraphs("2 * 3 = 6, `a\n1) one\n   - two\n# Head [x](y)", true);
        let s: Vec<String> = p.iter().map(|p| p.text.iter().map(|c| c.0).collect()).collect();
        assert_eq!(s, ["2 * 3 = 6, `a", "one", "two", "Head x"]);
        assert_eq!((p[1].mark.as_str(), p[2].deep, p[3].head), ("1. ", 2, true));
    }
}
