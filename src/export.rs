//! The PDF with its comments printed beside the pages, for programs that know nothing of handwriting in comments: every page
//! gets wider at the right, and the cards of the lane are drawn there as lines and letters of the page itself.
use crate::area::lines as broken;
use crate::marks::{self, err, Change, Line, Sight, PAPER};
use lopdf::{Document, IncrementalDocument, ObjectId};
use std::fmt::Write;

type Res<T> = Result<T, String>;
/// A comment: where its mark is on the page as shown, its words, its handwriting, the mark's colour.
#[derive(Clone)]
pub struct Card { pub at: [f32; 4], pub words: String, pub hand: Vec<Line>, pub colour: u32 }

/// In points: how much wider the pages get, a card's edges, its letters.
pub const WIDER: f32 = 210.;
const EDGE: f32 = 8.;
const SIZE: f32 = 8.5;

/// Where the cards come on a page so high: from the top each on its mark's height, none over another; all of them on the page,
/// smaller if they have to be. The scale, and where each begins.
fn places(l: &[(f32, f32)], high: f32) -> (f32, Vec<f32>) {
    let gap = 5.;
    let all: f32 = l.iter().map(|c| c.1 + gap).sum::<f32>() + gap;
    let k = (high / all.max(1.)).min(1.);
    let (mut out, mut y) = (vec![], gap * k);
    for (at, h) in l { let a = y.max(*at); out.push(a); y = a + (h + gap) * k; }
    // what goes beyond the foot pushes the ones before it up
    let mut foot = high;
    for (a, (_, h)) in out.iter_mut().zip(l).rev() { *a = a.min(foot - (h + gap) * k); foot = *a; }
    (k, out)
}
/// sizes: of the pages as shown; cards: page by page.
pub fn beside(bytes: &[u8], sizes: &[(f32, f32)], cards: &[Vec<Card>], font: &[u8]) -> Res<Vec<u8>> {
    let face = ttf_parser::Face::parse(font, 0).map_err(|e| format!("font: {e}"))?;
    let doc = Document::load_mem(bytes).map_err(err)?;
    if !marks::sound(bytes, &doc) { return Err("damaged".into()); }
    let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
    if pages.len() != sizes.len() { return Err("changed".into()); }
    let mut d = IncrementalDocument::create_from(vec![], doc);
    let step = |c: char| face.glyph_index(c).and_then(|g| face.glyph_hor_advance(g)).map_or(1., |a| f32::from(a) / f32::from(face.units_per_em()));
    for (i, id) in pages.into_iter().enumerate() {
        let (w, h) = sizes[i];
        let see = Sight::of(&d, id, &Change { page: i, w, h, remove: vec![], say: vec![], add: vec![], pics: Default::default() })?;
        // the corners of the page and of what is added, in the PDF's own points
        let (a, b) = (see.at(0., h), see.at(w + WIDER, 0.));
        let wide = marks::nums(&[a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)]);
        let inner = WIDER - 2. * EDGE;
        let text = inner - 16.;
        let f = text / PAPER;
        // each: its lines, how much of its height they take, all of it
        let l: Vec<(Vec<String>, f32, f32, f32)> = cards.get(i).into_iter().flatten().map(|c| {
            let t: Vec<char> = c.words.chars().map(|c| if c == '\n' || face.glyph_index(c).is_some() { c } else { '〓' }).collect();
            let rows: Vec<String> = if t.is_empty() { vec![] } else { broken(&t, text / SIZE, step).into_iter().map(|(a, e)| t[a..e].iter().collect()).collect() };
            let words = rows.len() as f32 * SIZE * 1.5;
            let (hi, lo) = marks::span(&c.hand);
            let hand = if c.hand.is_empty() { 0. } else { (lo - hi + 12.) * f };
            (rows, words, hi, 12. + words + hand + if words > 0. && hand > 0. { 4. } else { 0. })
        }).collect();
        let (k, at) = places(&l.iter().zip(cards.get(i).into_iter().flatten()).map(|(l, c)| (c.at[1], l.3)).collect::<Vec<_>>(), h);
        // up from the foot of the page as shown, as PDF counts
        let mut s = format!("{} cm\n0.96 g {:.2} 0 {WIDER} {h:.2} re f\n0.8 G 0.5 w {:.2} 0 m {:.2} {h:.2} l S\n", see.m.map(|v| format!("{v:.5}")).join(" "), w, w, w);
        for ((c, (rows, words, hi, tall)), y) in cards.get(i).into_iter().flatten().zip(&l).zip(at) {
            let x = w + EDGE;
            let (r, g, b) = ((c.colour >> 16) as f32 / 255., (c.colour >> 8 & 255) as f32 / 255., (c.colour & 255) as f32 / 255.);
            let from = (c.at[0] + c.at[2], c.at[1] + c.at[3].min(12.) / 2.);
            let _ = writeln!(s, "0.6 G 0.5 w {:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} l S", from.0, h - from.1, w - 2., h - from.1, x, h - y - 8. * k);
            // from here on in the card's own points: to the right, and up to its head
            let _ = writeln!(s, "q {k:.4} 0 0 {k:.4} {x:.2} {:.2} cm\n1 g 0.7 G 0.6 w 0 {:.2} {inner:.2} {tall:.2} re B\n{r:.3} {g:.3} {b:.3} rg 3 {:.2} 2 {:.2} re f\n0.12 g", h - y, -tall, 5. - tall, tall - 10.);
            for (n, t) in rows.iter().enumerate() { marks::outline(&mut s, t, 10., -6. - SIZE * (1.5 * n as f32 + 1.05), SIZE, &face)?; }
            let top = 6. + words + if *words > 0. { 4. } else { 0. };
            for q in &c.hand {
                let p: Vec<(f32, f32)> = q.p.chunks_exact(2).map(|q| (10. + q[0] * f, top + (q[1] - hi + 6.) * f)).collect();
                if p.is_empty() { continue; }
                let v: Vec<f32> = if q.v.len() == p.len() { q.v.iter().map(|v| (v * f).max(0.35)).collect() } else { vec![(q.w * f).max(0.35); p.len()] };
                let c = u32::from_str_radix(q.c.trim_start_matches('#'), 16).unwrap_or(0);
                let _ = writeln!(s, "{:.3} {:.3} {:.3} rg", (c >> 16 & 255) as f32 / 255., (c >> 8 & 255) as f32 / 255., (c & 255) as f32 / 255.);
                for o in marks::shape(&p, &v) { for (i, z) in o.iter().enumerate() { let _ = write!(s, "{:.2} {:.2} {} ", z.0, -z.1, if i == 0 { "m" } else { "l" }); } s.push_str("h\n"); }
                s.push_str("f\n");
            }
            s.push_str("Q\n");
        }
        marks::over(&mut d, id, s)?;
        let p = marks::anew(&mut d, id)?;
        // the other boxes would cut it off again
        for b in [&b"TrimBox"[..], b"BleedBox", b"ArtBox"] { p.remove(b); }
        p.set("MediaBox", wide.clone());
        p.set("CropBox", wide);
    }
    marks::whole(d)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::{Api, Doc};
    use lopdf::{Object, Stream};
    #[test]
    fn cards_have_room() {
        // on their marks' height; pushed down; all on the page
        assert_eq!(places(&[(100., 50.), (300., 50.)], 800.), (1., vec![100., 300.]));
        assert_eq!(places(&[(100., 50.), (110., 50.)], 800.).1, vec![100., 155.]);
        let (k, at) = places(&[(700., 60.), (780., 60.)], 800.);
        assert!(k == 1. && at[1] + 60. <= 800. && at[0] + 65. <= at[1] + 0.01, "{at:?}");
        let (k, at) = places(&[(0., 500.), (0., 500.), (0., 500.)], 800.);
        assert!(k < 0.6 && at[0] >= 0. && at[2] + 500. * k <= 800.01, "{k} {at:?}");
        assert_eq!(places(&[], 800.), (1., vec![]));
    }
    #[test]
    fn comments_are_seen_beside_the_page() {
        let _alone = crate::pdf::alone();
        let api = Api::here();
        for turn in [0i64, 90, 180, 270] {
            let mut d = Document::with_version("1.7");
            let up = d.new_object_id();
            use lopdf::{dictionary, Dictionary};
            let c = d.add_object(Stream::new(Dictionary::new(), b"q 0 0 1 rg 20 20 40 40 re f".to_vec()));
            // a crop box that does not begin at zero
            let kids: Vec<Object> = (0..2).map(|_| d.add_object(dictionary! { "Type" => "Page", "Parent" => up, "MediaBox" => vec![0.into(), 0.into(), 400.into(), 300.into()], "CropBox" => vec![10.into(), 10.into(), 390.into(), 290.into()], "Rotate" => turn, "Contents" => c }).into()).collect();
            d.set_object(up, dictionary! { "Type" => "Pages", "Count" => 2, "Kids" => kids });
            let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => up });
            d.trailer.set("Root", root);
            let mut b = vec![]; d.save_to(&mut b).unwrap();
            let was = Doc::of_bytes(&api, b.clone()).unwrap_or_else(|_| panic!());
            let sizes = [was.size(0), was.size(1)];
            let line = Line { p: (0..60).flat_map(|i| [20. + i as f32 * 5., 40. + 10. * (i as f32 * 0.5).sin()]).collect(), w: 3., v: vec![], c: "#ff0000".into() };
            let cards = vec![vec![Card { at: [50., 100., 60., 10.], words: "日本語の words 😀".into(), hand: vec![line], colour: 0xffd400 }], vec![]];
            let new = Doc::of_bytes(&api, beside(&b, &sizes, &cards, crate::marking::NOTO).unwrap()).unwrap_or_else(|_| panic!());
            for p in 0..2 {
                let (z, o) = (new.size(p), sizes[p]);
                assert!((z.0 - o.0 - WIDER).abs() < 0.5 && (z.1 - o.1).abs() < 0.5, "{turn}: {o:?} {z:?}");
                let (q, r) = (new.draw(p, z.0 as usize, z.1 as usize, &[]).unwrap(), was.draw(p, o.0 as usize, o.1 as usize, &[]).unwrap());
                // the page is as it was (but for the line to the card), the comment is in what was added
                let diff = (0..r.h.min(q.h)).flat_map(|y| (0..r.w).map(move |x| (x, y))).filter(|(x, y)| (q.px[y * q.w + x] & 0xff).abs_diff(r.px[y * r.w + x] & 0xff) > 60).count();
                assert!(diff < 500, "{turn} {p}: {diff}");
                let red = (0..q.h).flat_map(|y| (r.w..q.w).map(move |x| (x, y))).filter(|(x, y)| { let v = q.px[y * q.w + x]; v >> 16 & 255 > 200 && v >> 8 & 255 < 120 && v & 255 < 120 }).count();
                assert_eq!(red > 100, p == 0, "{turn} {p}: {red}");
            }
        }
    }
}
