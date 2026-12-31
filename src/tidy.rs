//! What PDFium leaves undone when pages were removed, moved or added (it cannot write bookmarks or page labels).
//!
//! The PDF comes from PDFium's FPDF_SaveAsCopy: one revision, not encrypted. Pages that are no longer in the page tree
//! are emptied wherever something still points at them, so nothing of a removed page stays in the file: not its
//! content, its bookmark, its named destination, its form fields.
use crate::marks::words as text;
use lopdf::{Dictionary, Document, Object, ObjectId, StringFormat};
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};

type Res<T> = Result<T, String>;

#[derive(Deserialize, Default)]
pub struct Plan {
    /// pages of the document were removed
    #[serde(default)]
    pub removed: bool,
    /// the label of each page in the new order, when the PDF had labels and the order changed
    #[serde(default)]
    pub labels: Option<Vec<String>>,
    /// bookmarks of the PDFs that were added, their pages already counted in the new document
    #[serde(default)]
    pub added: Vec<Mark>,
}

#[derive(Deserialize, Default)]
pub struct Mark {
    pub title: String,
    pub page: Option<usize>,
    /// from the top of the page, 0 to 1
    #[serde(default)]
    pub y: Option<f64>,
    #[serde(default)]
    pub items: Vec<Mark>,
}

const DEEP: usize = 64;

pub fn tidy(bytes: &[u8], plan: &Plan) -> Res<Vec<u8>> {
    let mut d = Document::load_mem(bytes).map_err(|e| format!("read back: {e}"))?;
    let pages: Vec<ObjectId> = d.get_pages().into_values().collect();
    let live: HashSet<ObjectId> = pages.iter().copied().collect();
    let root = d.trailer.get(b"Root").and_then(Object::as_reference).map_err(|e| format!("catalog: {e}"))?;

    // resolved while the names are still there
    let names = named(&d, root);
    let first = dict(&d, root).and_then(|c| c.get(b"Outlines").ok()).and_then(|o| o.as_reference().ok());
    if plan.removed {
        if let Some(o) = first {
            let mut seen = HashSet::new();
            prune_marks(&mut d, o, &live, &names, &mut seen, 0);
        }
        prune_names(&mut d, root, &live);
        let widgets = live_widgets(&d, &pages);
        prune_fields(&mut d, root, &widgets);
        if let Some(c) = dict_mut(&mut d, root) {
            // the structure tree holds text of its own (alternative texts) for the removed pages too
            c.remove(b"StructTreeRoot");
            c.remove(b"MarkInfo");
            if !matches!(c.get(b"OpenAction"), Ok(Object::Dictionary(_))) { c.remove(b"OpenAction"); }
        }
    }
    drop_dead_links(&mut d, &pages, &live, &names);
    let gone: Vec<ObjectId> = d.objects.iter()
        .filter(|(id, o)| !live.contains(id) && o.as_dict().is_ok_and(|x| is_name(x, b"Type", b"Page")))
        .map(|(id, _)| *id).collect();
    for id in gone { d.objects.insert(id, Object::Null); }

    if let Some(l) = &plan.labels { set_labels(&mut d, root, l); }
    if !plan.added.is_empty() { add_marks(&mut d, root, &plan.added, &pages); }
    d.prune_objects();
    let mut out = Vec::new();
    d.save_to(&mut out).map_err(|e| format!("write: {e}"))?;
    Ok(out)
}

pub fn is_name(d: &Dictionary, key: &[u8], value: &[u8]) -> bool {
    d.get(key).and_then(Object::as_name).is_ok_and(|n| n == value)
}
fn dict(d: &Document, id: ObjectId) -> Option<&Dictionary> { d.get_object(id).ok()?.as_dict().ok() }
fn dict_mut(d: &mut Document, id: ObjectId) -> Option<&mut Dictionary> { d.get_object_mut(id).ok()?.as_dict_mut().ok() }
/// The object itself, through references.
pub fn real<'a>(d: &'a Document, o: &'a Object) -> &'a Object { d.dereference(o).map(|(_, o)| o).unwrap_or(&Object::Null) }

/// The page a destination ([page ...], or a name) points at; None when it points at no page object.
fn target(d: &Document, o: &Object, names: &BTreeMap<Vec<u8>, ObjectId>) -> Option<ObjectId> {
    match real(d, o) {
        Object::Array(a) => a.first()?.as_reference().ok(),
        Object::Dictionary(x) => target(d, x.get(b"D").ok()?, names),
        Object::Name(n) | Object::String(n, _) => names.get(n).copied(),
        _ => None,
    }
}

enum Goes { Nowhere, Outside, Page(Option<ObjectId>) }
/// Where a bookmark or a link leads: /Dest, or /A with a GoTo.
fn goes(d: &Document, x: &Dictionary, names: &BTreeMap<Vec<u8>, ObjectId>) -> Goes {
    if let Ok(o) = x.get(b"Dest") { return Goes::Page(target(d, o, names)); }
    let Some(a) = x.get(b"A").ok().and_then(|a| real(d, a).as_dict().ok()) else { return Goes::Nowhere };
    if !is_name(a, b"S", b"GoTo") { return Goes::Outside; }
    Goes::Page(a.get(b"D").ok().and_then(|o| target(d, o, names)))
}

// ---- named destinations: the catalog's /Dests, and the name tree /Names /Dests
/// Every name of the tree under `o` with what it stands for.
fn leaves<'a>(d: &'a Document, o: &'a Object, out: &mut Vec<(&'a [u8], &'a Object)>, deep: usize) {
    let Ok(x) = real(d, o).as_dict() else { return };
    if deep > DEEP { return; }
    let list = |k: &[u8]| x.get(k).ok().and_then(|o| real(d, o).as_array().ok()).map_or(&[][..], |a| a);
    for p in list(b"Names").chunks_exact(2) { if let Ok(k) = real(d, &p[0]).as_str() { out.push((k, &p[1])); } }
    for k in list(b"Kids") { leaves(d, k, out, deep + 1); }
}
fn under<'a>(d: &'a Document, x: &'a Dictionary, k: &[u8]) -> Option<&'a Dictionary> { real(d, x.get(k).ok()?).as_dict().ok() }

fn named(d: &Document, root: ObjectId) -> BTreeMap<Vec<u8>, ObjectId> {
    let none = BTreeMap::new();
    let Some(c) = dict(d, root) else { return none };
    let mut all: Vec<(&[u8], &Object)> = under(d, c, b"Dests").into_iter().flat_map(|x| x.iter()).map(|(k, v)| (&k[..], v)).collect();
    if let Some(o) = under(d, c, b"Names").and_then(|x| x.get(b"Dests").ok()) { leaves(d, o, &mut all, 0); }
    all.into_iter().filter_map(|(k, v)| Some((k.to_vec(), target(d, v, &none)?))).collect()
}

/// Rewrites both places with the destinations whose page is still there (one flat leaf for the tree).
fn prune_names(d: &mut Document, root: ObjectId, live: &HashSet<ObjectId>) {
    let none = BTreeMap::new();
    let (mut old, mut tree) = (None, None);
    if let Some(c) = dict(d, root) {
        let stays = |v: &Object| target(d, v, &none).is_some_and(|p| live.contains(&p));
        if let Some(x) = under(d, c, b"Dests") {
            let mut keep = Dictionary::new();
            for (k, v) in x.iter() { if stays(v) { keep.set(k.to_vec(), v.clone()); } }
            old = Some(keep);
        }
        if let Some((n, o)) = under(d, c, b"Names").and_then(|n| Some((n, n.get(b"Dests").ok()?))) {
            let mut all = vec![];
            leaves(d, o, &mut all, 0);
            all.retain(|x| stays(x.1));
            all.sort_by_key(|x| x.0);
            let mut n = n.clone();
            n.remove(b"Dests");
            if !all.is_empty() {
                let mut leaf = Dictionary::new();
                leaf.set("Names", Object::Array(all.into_iter().flat_map(|(k, v)| [Object::String(k.to_vec(), StringFormat::Literal), v.clone()]).collect()));
                n.set("Dests", Object::Dictionary(leaf));
            }
            tree = Some(n);
        }
    }
    let Some(c) = dict_mut(d, root) else { return };
    if let Some(x) = old { c.set("Dests", x); }
    if let Some(x) = tree { c.set("Names", x); }
}

// ---- bookmarks
/// The bookmarks directly under one, up to where the chain bites its tail or reaches one seen before.
fn row(d: &Document, parent: ObjectId, seen: &mut HashSet<ObjectId>) -> Vec<ObjectId> {
    let next = |id: ObjectId, k: &[u8]| dict(d, id)?.get(k).ok()?.as_reference().ok();
    let (mut kids, mut at) = (vec![], next(parent, b"First"));
    while let Some(id) = at.filter(|id| seen.insert(*id)) { kids.push(id); at = next(id, b"Next"); }
    kids
}
/// Drops the bookmarks under `parent` that lead to a removed page. One with bookmarks left under it stays (a chapter
/// whose first page went) and leads where its first one does. Returns how many are left directly under it.
fn prune_marks(d: &mut Document, parent: ObjectId, live: &HashSet<ObjectId>, names: &BTreeMap<Vec<u8>, ObjectId>,
               seen: &mut HashSet<ObjectId>, deep: usize) -> usize {
    let kids = row(d, parent, seen);
    let mut keep = vec![];
    for id in kids {
        let below = if deep < DEEP { prune_marks(d, id, live, names, seen, deep + 1) } else { 0 };
        let Some(x) = dict(d, id) else { continue };
        let dead = match goes(d, x, names) { Goes::Page(Some(p)) => !live.contains(&p), Goes::Page(None) => true, _ => false };
        if !dead { keep.push(id); continue; }
        if below == 0 { d.objects.insert(id, Object::Null); continue; }
        let child = dict(d, id).and_then(|x| x.get(b"First").ok()).and_then(|o| o.as_reference().ok()).and_then(|c| dict(d, c));
        let (dest, act) = child.map(|c| (c.get(b"Dest").ok().cloned(), c.get(b"A").ok().cloned())).unwrap_or_default();
        if let Some(x) = dict_mut(d, id) {
            x.remove(b"Dest");
            x.remove(b"A");
            if let Some(o) = dest { x.set("Dest", o); } else if let Some(o) = act { x.set("A", o); }
        }
        keep.push(id);
    }
    chain(d, parent, &keep);
    keep.len()
}

/// Sets First / Last / Count of a parent and Parent / Prev / Next of its bookmarks.
fn chain(d: &mut Document, parent: ObjectId, kids: &[ObjectId]) {
    for (i, id) in kids.iter().enumerate() {
        if let Some(x) = dict_mut(d, *id) {
            x.set("Parent", parent);
            if i > 0 { x.set("Prev", kids[i - 1]); } else { x.remove(b"Prev"); }
            if i + 1 < kids.len() { x.set("Next", kids[i + 1]); } else { x.remove(b"Next"); }
        }
    }
    // shown under it: its own and, of the open ones, theirs
    let shown: i64 = kids.len() as i64 + kids.iter()
        .filter_map(|k| dict(d, *k)?.get(b"Count").ok()?.as_i64().ok()).filter(|n| *n > 0).sum::<i64>();
    let Some(x) = dict_mut(d, parent) else { return };
    if kids.is_empty() {
        for k in [&b"First"[..], b"Last", b"Count"] { x.remove(k); }
        return;
    }
    let closed = x.get(b"Count").and_then(Object::as_i64).is_ok_and(|n| n < 0);
    x.set("First", kids[0]);
    x.set("Last", kids[kids.len() - 1]);
    x.set("Count", if closed { -shown } else { shown });
}

fn add_marks(d: &mut Document, root: ObjectId, marks: &[Mark], pages: &[ObjectId]) {
    let known = dict(d, root).and_then(|c| c.get(b"Outlines").ok()).and_then(|o| o.as_reference().ok()).filter(|o| dict(d, *o).is_some());
    let top = known.unwrap_or_else(|| {
        let mut x = Dictionary::new();
        x.set("Type", Object::Name(b"Outlines".to_vec()));
        let id = d.add_object(x);
        if let Some(c) = dict_mut(d, root) { c.set("Outlines", id); }
        id
    });
    fn make(d: &mut Document, marks: &[Mark], pages: &[ObjectId], deep: usize) -> Vec<ObjectId> {
        marks.iter().map(|m| {
            let mut x = Dictionary::new();
            x.set("Title", text(&m.title));
            if let Some(p) = m.page.and_then(|p| pages.get(p)) {
                let top = m.y.and_then(|y| height(d, *p).map(|(lo, hi)| Object::Real(hi - y * (hi - lo)))).unwrap_or(Object::Null);
                x.set("Dest", Object::Array(vec![Object::Reference(*p), Object::Name(b"XYZ".to_vec()), Object::Null, top, Object::Null]));
            }
            if !m.items.is_empty() { x.set("Count", -1); }               // closed; chain() puts the number in
            let id = d.add_object(x);
            if deep < DEEP { let kids = make(d, &m.items, pages, deep + 1); if !kids.is_empty() { chain(d, id, &kids); } }
            id
        }).collect()
    }
    let mut kids = row(d, top, &mut HashSet::new());
    kids.extend(make(d, marks, pages, 0));
    chain(d, top, &kids);
}

/// The bottom and top of an unturned page (its CropBox, else MediaBox, its own or inherited); None when it is turned.
fn height(d: &Document, page: ObjectId) -> Option<(f64, f64)> {
    let find = |key: &[u8]| {
        let mut at = Some(page);
        for _ in 0..DEEP {
            let x = dict(d, at?)?;
            if let Ok(o) = x.get(key) { return Some(real(d, o).clone()); }
            at = x.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
        }
        None
    };
    if find(b"Rotate").and_then(|r| r.as_i64().ok()).is_some_and(|r| r % 360 != 0) { return None; }
    let b = find(b"CropBox").or_else(|| find(b"MediaBox"))?;
    let n: Vec<f64> = b.as_array().ok()?.iter().filter_map(|o| real(d, o).as_float().ok().map(f64::from)).collect();
    if n.len() == 4 { Some((n[1].min(n[3]), n[1].max(n[3]))) } else { None }
}

// ---- page labels: each page's label as it was, written as a prefix of its own (a number tree with one entry a page)
fn set_labels(d: &mut Document, root: ObjectId, labels: &[String]) {
    let nums = labels.iter().enumerate().flat_map(|(i, l)| {
        let mut x = Dictionary::new();
        x.set("P", text(l));
        [Object::Integer(i as i64), Object::Dictionary(x)]
    }).collect();
    let mut x = Dictionary::new();
    x.set("Nums", Object::Array(nums));
    if let Some(c) = dict_mut(d, root) { c.set("PageLabels", x); }
}

// ---- links and form fields
pub fn annots(d: &Document, page: ObjectId) -> Vec<Object> {
    dict(d, page).and_then(|x| x.get(b"Annots").ok()).and_then(|o| real(d, o).as_array().ok()).cloned().unwrap_or_default()
}

/// Links to a page that is not in the document go (a page brought from another PDF keeps such links).
fn drop_dead_links(d: &mut Document, pages: &[ObjectId], live: &HashSet<ObjectId>, names: &BTreeMap<Vec<u8>, ObjectId>) {
    for p in pages {
        let all = annots(d, *p);
        let keep: Vec<Object> = all.iter().filter(|o| {
            let Ok(x) = real(d, o).as_dict() else { return false };
            if !is_name(x, b"Subtype", b"Link") { return true; }
            match goes(d, x, names) { Goes::Page(Some(t)) => live.contains(&t), Goes::Page(None) => false, _ => true }
        }).cloned().collect();
        if keep.len() != all.len() { if let Some(x) = dict_mut(d, *p) { x.set("Annots", Object::Array(keep)); } }
    }
}

fn live_widgets(d: &Document, pages: &[ObjectId]) -> HashSet<ObjectId> {
    pages.iter().flat_map(|p| annots(d, *p)).filter_map(|o| o.as_reference().ok()).collect()
}

/// Form fields none of whose boxes is on a page any more go, with the values typed into them.
pub fn prune_fields(d: &mut Document, root: ObjectId, widgets: &HashSet<ObjectId>) {
    fn kept(d: &mut Document, id: ObjectId, widgets: &HashSet<ObjectId>, deep: usize) -> bool {
        let Some(x) = dict(d, id) else { return false };
        let kids: Option<Vec<ObjectId>> = x.get(b"Kids").ok().and_then(|o| real(d, o).as_array().ok())
            .map(|a| a.iter().filter_map(|o| o.as_reference().ok()).collect());
        let Some(kids) = kids else { return widgets.contains(&id) };
        if deep > DEEP { return true; }
        let left: Vec<ObjectId> = kids.into_iter().filter(|k| kept(d, *k, widgets, deep + 1)).collect();
        if left.is_empty() { return false; }
        if let Some(x) = dict_mut(d, id) { x.set("Kids", Object::Array(left.into_iter().map(Object::Reference).collect())); }
        true
    }
    let Some(form) = dict(d, root).and_then(|c| c.get(b"AcroForm").ok()).and_then(|o| real(d, o).as_dict().ok()).cloned() else { return };
    let all: Vec<ObjectId> = form.get(b"Fields").ok().and_then(|o| real(d, o).as_array().ok())
        .map(|a| a.iter().filter_map(|o| o.as_reference().ok()).collect()).unwrap_or_default();
    let left: Vec<Object> = all.into_iter().filter(|f| kept(d, *f, widgets, 0)).map(Object::Reference).collect();
    let mut form = form;
    form.remove(b"XFA");
    form.remove(b"CO");
    let empty = left.is_empty();
    form.set("Fields", Object::Array(left));
    if let Some(c) = dict_mut(d, root) { if empty { c.remove(b"AcroForm"); } else { c.set("AcroForm", form); } }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    /// Three pages with the text "page N"; page 2 is not in the tree when `gone` (as after a removal).
    fn sample(gone: bool) -> Vec<u8> {
        let mut d = Document::with_version("1.7");
        let tree = d.new_object_id();
        let pages: Vec<ObjectId> = (1..=3).map(|n| {
            let c = d.add_object(lopdf::Stream::new(dictionary! {}, format!("(page {n} secret{n})").into_bytes()));
            d.add_object(dictionary! { "Type" => "Page", "Parent" => tree, "Contents" => c, "MediaBox" => vec![0.into(), 0.into(), 200.into(), 100.into()] })
        }).collect();
        // a link on page 1 to page 2, and one to page 3 by name; a form field on page 2
        let l1 = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Link", "Dest" => vec![pages[1].into(), "Fit".into()] });
        let l2 = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Link", "A" => dictionary! { "S" => "GoTo", "D" => Object::string_literal("three") } });
        dict_mut(&mut d, pages[0]).unwrap().set("Annots", vec![l1.into(), l2.into()]);
        let w = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal("f"), "V" => Object::string_literal("typed-secret") });
        dict_mut(&mut d, pages[1]).unwrap().set("Annots", vec![w.into()]);
        let kids: Vec<Object> = pages.iter().enumerate().filter(|(i, _)| !(gone && *i == 1)).map(|(_, p)| (*p).into()).collect();
        let n = kids.len() as i64;
        d.objects.insert(tree, Object::Dictionary(dictionary! { "Type" => "Pages", "Count" => n, "Kids" => kids }));
        // 1; 2 > (2.1 on page 2, 2.2 on page 3); 3
        let o = d.add_object(dictionary! { "Type" => "Outlines" });
        let mut mark = |t: &str, p: usize| d.add_object(dictionary! { "Title" => Object::string_literal(t), "Dest" => vec![pages[p].into(), "Fit".into()] });
        let (a, b, b1, b2, c) = (mark("one", 0), mark("two", 1), mark("two-one", 1), mark("two-two", 2), mark("three", 2));
        chain(&mut d, b, &[b1, b2]);
        chain(&mut d, o, &[a, b, c]);
        let names = dictionary! { "Dests" => dictionary! { "Names" => vec![
            Object::string_literal("three"), vec![pages[2].into(), "Fit".into()].into(),
            Object::string_literal("two-name"), vec![pages[1].into(), "Fit".into()].into()] } };
        let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree, "Outlines" => o, "Names" => names,
            "AcroForm" => dictionary! { "Fields" => vec![w.into()] } });
        d.trailer.set("Root", root);
        let mut out = vec![];
        d.save_to(&mut out).unwrap();
        out
    }
    fn marks(d: &Document) -> Vec<(usize, String)> {
        fn walk(d: &Document, parent: ObjectId, deep: usize, out: &mut Vec<(usize, String)>) {
            let mut at = dict(d, parent).and_then(|x| x.get(b"First").ok()).and_then(|o| o.as_reference().ok());
            while let Some(id) = at {
                let x = dict(d, id).unwrap();
                out.push((deep, lopdf::decode_text_string(x.get(b"Title").unwrap()).unwrap()));
                walk(d, id, deep + 1, out);
                at = x.get(b"Next").ok().and_then(|o| o.as_reference().ok());
            }
        }
        let root = d.trailer.get(b"Root").unwrap().as_reference().unwrap();
        let mut out = vec![];
        if let Some(o) = dict(d, root).unwrap().get(b"Outlines").ok().and_then(|o| o.as_reference().ok()) { walk(d, o, 0, &mut out); }
        out
    }
    fn has(b: &[u8], s: &str) -> bool { b.windows(s.len()).any(|w| w == s.as_bytes()) }

    #[test]
    fn a_removed_page_leaves_nothing() {
        let src = sample(true);
        assert!(has(&src, "secret2") && has(&src, "typed-secret") && has(&src, "two-name"));
        let out = tidy(&src, &Plan { removed: true, ..Default::default() }).unwrap();
        for s in ["secret2", "typed-secret", "two-name", "two-one", "AcroForm"] { assert!(!has(&out, s), "{s} is still there"); }
        let d = Document::load_mem(&out).unwrap();
        assert_eq!(d.get_pages().len(), 2);
        let got: Vec<_> = marks(&d);
        assert_eq!(got, [(0, "one".into()), (0, "two".into()), (1, "two-two".into()), (0, "three".into())]);
        // the link to page 2 went, the named one to page 3 stayed
        assert_eq!(annots(&d, d.get_pages()[&1]).len(), 1);
    }
    #[test]
    fn nothing_removed_keeps_everything() {
        let out = tidy(&sample(false), &Plan::default()).unwrap();
        for s in ["secret2", "typed-secret", "two-name", "two-one"] { assert!(has(&out, s), "{s} was lost"); }
        let d = Document::load_mem(&out).unwrap();
        assert_eq!((marks(&d).len(), annots(&d, d.get_pages()[&1]).len()), (5, 2));
    }
    #[test]
    fn bookmarks_and_labels_are_added() {
        let m = Mark { title: "資料".into(), page: Some(1), y: Some(0.25), items: vec![Mark { title: "b".into(), page: Some(2), ..Default::default() }] };
        let out = tidy(&sample(false), &Plan { labels: Some(vec!["i".into(), "ii".into(), "1".into()]), added: vec![m], ..Default::default() }).unwrap();
        let d = Document::load_mem(&out).unwrap();
        assert_eq!(marks(&d)[5..], [(0, "資料".to_string()), (1, "b".to_string())]);
        assert!(has(&out, "PageLabels") && has(&out, "75"));           // a quarter down a page 100 high
    }
}
