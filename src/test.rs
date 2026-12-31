//! For trying it without hands: DATSPIN_TEST holds steps, one a line, done through the same functions as a person's.
//!   wait MS | key NAME | text WORDS | mods ctrl,shift | move X Y | down | up | wheel N | open PATH | shot FILE.ppm | say | quit
use crate::App;
use std::time::{Duration, Instant};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, ModifiersState, NamedKey};

thread_local! { static MONKEY: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }
pub struct Script { steps: std::collections::VecDeque<String>, next: Instant, shot: Option<String>, shot2: Option<String> }
impl Script {
    pub fn read() -> Option<Script> {
        let s = std::env::var("DATSPIN_TEST").ok()?;
        let s = if let Some(f) = s.trim().strip_prefix('@') { std::fs::read_to_string(f).ok()? } else { s };            // @FILE: many steps
        Some(Script { steps: s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect(), next: Instant::now(), shot: None, shot2: None })
    }
}
/// where "save as" goes in a test
pub fn save_name() -> Option<std::path::PathBuf> { std::env::var_os("DATSPIN_SAVE").map(Into::into) }
/// the picture that is chosen in a test
pub fn pick() -> Option<std::path::PathBuf> { std::env::var_os("DATSPIN_PICK").map(Into::into) }
pub fn on() -> bool { std::env::var_os("DATSPIN_TEST").is_some() }
pub fn note(f: impl FnOnce() -> String) { if on() { println!("{}", f()); } }
pub fn shot(s: &mut Option<Script>, px: &[u32], w: i32, h: i32) {
    if let Some(name) = s.as_mut().and_then(|s| s.shot.take()) { write(&name, px, w, h); }
}
pub fn shot_audience(s: &mut Option<Script>, px: &[u32], w: i32, h: i32) { if let Some(name) = s.as_mut().and_then(|s| s.shot2.take()) { write(&name, px, w, h); } }
fn write(name: &str, px: &[u32], w: i32, h: i32) {
    let mut b = format!("P6 {w} {h} 255\n").into_bytes();
    for p in px { b.extend([(p >> 16) as u8, (p >> 8) as u8, *p as u8]); }
    let _ = std::fs::write(name, b);
}
/// true while there are steps to come
pub fn go(a: &mut App, el: &ActiveEventLoop) -> bool {
    let Some(s) = &mut a.script else { return false };
    if Instant::now() < s.next || s.shot.is_some() || s.shot2.is_some() { return true; }
    let Some(l) = s.steps.pop_front() else { return false };
    let (what, rest) = l.split_once(' ').unwrap_or((&l, ""));
    let n = |i: usize| rest.split(' ').nth(i).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.);
    match what {
        "wait" => s.next = Instant::now() + Duration::from_millis(n(0) as u64),
        "shot" => { s.shot = Some(rest.into()); a.wake(); }
        "shot2" => { s.shot2 = Some(rest.into()); a.wake_show(); }
        "frame" => { a.frame.sort_by(f64::total_cmp); let n = a.frame.len().max(1); println!("frame: {n}, middle {:.1}, 95% {:.1} ms", a.frame.get(n / 2).unwrap_or(&0.), a.frame.get(n * 19 / 20).unwrap_or(&0.)); a.frame.clear(); }
        "amove" => a.stage_move(n(0), n(1)),
        "adown" => a.stage_press(),
        "aup" => a.stage_release(),
        "scroll" => { a.y += n(0) * a.s; a.to = None; a.hold(); a.wake(); }
        // the same for the pages of the edit view
        "tiles" => { let t = Instant::now(); let mut n = usize::MAX; while n > 0 && t.elapsed().as_secs() < 20 { if let Ok(x) = a.news.recv_timeout(Duration::from_millis(5)) { a.hear(x); } n = a.ask_tiles(); } println!("tiles {:.0} ms", t.elapsed().as_secs_f64() * 1000.); }
        // how long until every small page in sight is drawn
        "thumbs" => { let t = Instant::now(); while a.thumbs_missing() && t.elapsed().as_secs() < 20 { if let Ok(n) = a.news.recv_timeout(Duration::from_millis(5)) { a.hear(n); } a.ask(); } println!("thumbs {:.0} ms", t.elapsed().as_secs_f64() * 1000.); }
        "blank" => { println!("blank {:.1} %", 100. * a.blank.0 / a.blank.1.max(1.)); a.blank = (0., 0.); }
        // the window's bar, as the system asks and tells: nc x y [click|double]
        #[cfg(windows)]
        "nc" => {
            use windows_sys::Win32::{Foundation::{POINT, RECT}, Graphics::Gdi::ClientToScreen, UI::WindowsAndMessaging::*};
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let Some(RawWindowHandle::Win32(h)) = a.window.as_ref().and_then(|w| w.window_handle().ok()).map(|h| h.as_raw()) else { return true };
            // SAFETY: our own window, plain numbers
            unsafe {
                let h = h.hwnd.get() as _;
                let mut p = POINT { x: n(0) as i32, y: n(1) as i32 };
                ClientToScreen(h, &mut p);
                let at = (p.y as isize) << 16 | (p.x as isize & 0xffff);
                let hit = SendMessageW(h, WM_NCHITTEST, 0, at);
                SendMessageW(h, WM_NCMOUSEMOVE, hit as usize, at);
                if rest.contains("click") { PostMessageW(h, WM_NCLBUTTONDOWN, hit as usize, at); PostMessageW(h, WM_NCLBUTTONUP, hit as usize, at); }
                let (mut all, mut inside) = (RECT::default(), RECT::default());
                GetWindowRect(h, &mut all); GetClientRect(h, &mut inside);
                println!("nc {rest}: hit {hit}, window {}x{}, inside {}x{}, full {}, small {}", all.right - all.left, all.bottom - all.top, inside.right, inside.bottom, IsZoomed(h), IsIconic(h));
            }
        }
        "press" => a.press = rest.parse().ok(),
        // a button, really clicked: "do" goes past what press() lets through. tapf: with a finger
        "tap" | "tapf" => {
            let Some(r) = a.buttons.iter().rev().find(|b| format!("{:?}", b.1) == rest).map(|b| b.0) else { println!("no {rest}"); return true };
            let (x, y) = (f64::from(r.x) + f64::from(r.w) / 2., f64::from(r.y) + f64::from(r.h) / 2.);
            if what == "tapf" { for w in ["up", "down"] { a.script.as_mut().unwrap().steps.push_front(format!("finger {w} {x} {y}")); } } else { a.moved(x, y); a.press(); a.let_go(); }
        }
        // a pen that has its button held, and one that is seen for the first time
        // a finger: finger down|move|up x y
        "finger" => {
            use winit::event::{DeviceId, Touch, TouchPhase};
            let w: Vec<&str> = rest.split_whitespace().collect();
            let at = |i: usize| w.get(i).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.);
            let phase = match w.first() { Some(&"down") => TouchPhase::Started, Some(&"move") => TouchPhase::Moved, _ => TouchPhase::Ended };
            a.touch(&Touch { device_id: DeviceId::dummy(), phase, location: (at(1), at(2)).into(), force: None, id: 7 });
        }
        // a pen that touches while one reads: penat x y (what touch() does before the press)
        "penat" => { a.pens = true; a.pen_down(n(0), n(1), false); }
        "penup" => { a.let_go(); a.pen = false; }
        // what only a right click or a long press does: shelf menu|star|name n
        "shelf" => { let w: Vec<&str> = rest.split_whitespace().collect(); let i = w.get(1).and_then(|n| n.parse().ok()).unwrap_or(0); a.act(match w.first() { Some(&"menu") => crate::Do::ShelfMenu(i), Some(&"star") => crate::Do::ShelfStar(i), _ => crate::Do::ShelfName(i) }); }
        "qdown" => a.quick_begin(n(0), n(1)),
        "qup" => { a.pen = false; a.quick_done(); }
        "pens" => a.pens = true,
        "pmove" => { let (x, y) = a.pad_spot(n(0), n(1)); a.moved(x, y); }
        "right" => a.press_right(),
        // the pointer over a link of the page in sight
        "link" => {
            let i = a.here().page;
            let r = a.sheet(i);
            let at = a.doc.as_ref().and_then(|d| d.texts.get(&i)).and_then(|t| t.links.get(n(0) as usize)).map(|l| (l.0, format!("{:?}", l.1)));
            if let Some((b, to)) = at { println!("link to {to}"); a.moved(f64::from(r.x) + f64::from(b[0] + b[2]) / 2. * f64::from(r.w), f64::from(r.y) + f64::from(b[1] + b[3]) / 2. * f64::from(r.h)); } else { println!("no such link"); }
        }
        // so many short lines, as in handwriting, in rows over the page: not painted
        "strokes" => { let (w, h) = a.size; for i in 0..n(0) as usize { let (x, y) = (w * 0.3 + (i % 40) as f64 * w * 0.01, h * 0.2 + (i / 40 % 40) as f64 * h * 0.018); a.moved(x, y); a.press(); for j in 0..12 { let j = f64::from(j); a.moved(x + j * 1.1, y + 6. * (j * 0.9).sin()); } a.let_go(); } }
        // all made anew: does it look as it was put together?
        "whole" => { a.anew(); a.m.layers.clear(); a.wake_show(); }
        // one line of so many points, each painted at once: how long does the pen wait when set down, moved and lifted?
        "pen" => {
            let show = rest.contains("show");
            let go = |a: &mut App, f: &dyn Fn(&mut App)| { let t = Instant::now(); f(a); if show { a.paint_show(); } a.paint(); a.protect(false); t.elapsed().as_secs_f64() * 1000. };
            let (w, h) = if show { a.stage_size() } else { a.size };
            let at = |i: f64| (w * 0.5 + w * 0.12 * (i * 0.021).cos() * (i * 0.0013).cos(), h * 0.5 + h * 0.2 * (i * 0.034).sin());
            a.moved(at(0.).0, at(0.).1);
            let down = go(a, &|a| if show { a.stage_move(at(0.).0, at(0.).1); a.stage_press() } else { a.press_quiet() });
            let mut l: Vec<f64> = (1..=n(0) as usize).map(|i| { std::thread::sleep(Duration::from_millis(1)); go(a, &|a| { let q = at(i as f64); if show { a.stage_move(q.0, q.1) } else { a.moved(q.0, q.1) } }) }).collect();
            let last = l[l.len() - 20..].iter().sum::<f64>() / 20.;
            let up = go(a, &|a| if show { a.stage_release() } else { a.let_go() });
            l.sort_by(f64::total_cmp);
            println!("pen: down {down:.1}, move {:.1} (95% {:.1}, most {:.1}, at the end {last:.1}), up {up:.1} ms", l[l.len() / 2], l[l.len() * 19 / 20], l[l.len() - 1]);
        }
        "turns" => println!("turns {:?}", a.p.as_ref().map(|p| p.turns.iter().map(|t| (t * 10.).round() / 10.).collect::<Vec<_>>())),
        "text" => a.write(rest),
        // what an input method is making, and what it settles
        "compose" => a.ime(winit::event::Ime::Preedit(rest.into(), None)),
        "settle" => a.ime(winit::event::Ime::Commit(rest.into())),
        "mods" => a.mods = rest.split(',').fold(ModifiersState::empty(), |m, k| m | match k { "ctrl" => ModifiersState::CONTROL, "alt" => ModifiersState::ALT, "shift" => ModifiersState::SHIFT, _ => ModifiersState::empty() }),
        "key" => {
            let k = match rest { "Enter" | "Return" => Key::Named(NamedKey::Enter), "Escape" => Key::Named(NamedKey::Escape), "PageDown" => Key::Named(NamedKey::PageDown), "PageUp" => Key::Named(NamedKey::PageUp), "F5" => Key::Named(NamedKey::F5), "Right" => Key::Named(NamedKey::ArrowRight), "End" => Key::Named(NamedKey::End), "Delete" => Key::Named(NamedKey::Delete), "Home" => Key::Named(NamedKey::Home), "Left" => Key::Named(NamedKey::ArrowLeft), "Backspace" => Key::Named(NamedKey::Backspace), "Tab" => Key::Named(NamedKey::Tab), c => Key::Character(c.into()) };
            a.key(&k, None);
        }
        "move" => a.moved(n(0), n(1)),
        "down" => a.press(),
        "up" => a.let_go(),
        "wheel" => a.roll(n(0), (0., 0.)),
        "drop" => a.add_pdf(std::path::Path::new(rest)),
        "open" => a.open(rest.into()),
        "say" => {
            let p = a.here();
            println!("page {} of {}, y {:.0}, zoom {:.2}, hits {} at {:?}, chosen {:?}, ms {:?}", p.page + 1, a.doc.as_ref().map_or(0, |d| d.sizes.len()), a.y, a.zoomed(), a.find.hits.len(), a.find.at.map(|k| k + 1), a.chosen().chars().take(60).collect::<String>(), a.times.map(|t| t.map(f64::round)));
        }
        // so many things done at random: buttons, keys, the mouse. The last ones are printed first, for when it falls
        "monkey" => {
            let r = MONKEY.with(|m| { let mut r = m.get(); if r == 0 { r = (n(1) as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1; } r ^= r << 13; r ^= r >> 7; r ^= r << 17; m.set(r); r });
            let dice = |k: u32, n: u64| (r >> (k * 9)) % n;
            let (w, h) = a.size;
            let what = match dice(0, 10) {
                0..=3 => { let l: Vec<crate::Do> = a.buttons.iter().map(|b| b.1).filter(|d| !matches!(d, crate::Do::Open | crate::Do::AddPdf | crate::Do::Licences | crate::Do::Print | crate::Do::Unlock)).collect(); if l.is_empty() { String::new() } else { format!("do {:?}", l[dice(1, l.len() as u64) as usize]) } }
                4 | 5 => format!("key {}", ["v", "l", "h", "u", "k", "p", "s", "e", "t", "n", "i", "b", "Escape", "Enter", "PageDown", "PageUp", "End", "Home", "Left", "Right", "Delete", "F5", "1", "Tab"][dice(1, 24) as usize]),
                6 => format!("move {} {}", dice(1, w as u64), dice(3, h as u64)),
                7 => format!("move {} {}\ndown\nmove {} {}\nmove {} {}\nup", dice(1, w as u64), dice(2, h as u64), dice(3, w as u64), dice(4, h as u64), dice(2, w as u64), dice(3, h as u64)),
                8 => ["text \u{5c71}\u{7530} abc", "mods ctrl\nkey z\nmods", "mods ctrl\nkey y\nmods", "mods ctrl\nkey s\nmods", "mods ctrl\nkey f\nmods\ntext a", "mods ctrl,shift\nkey c\nmods", "mods shift", "mods", "wheel -3", "wheel 4"][dice(1, 10) as usize].into(),
                _ if dice(2, 3) > 0 => format!("qdown {} {}\nmove {} {}\nqup\npmove {} {}\ndown\npmove {} {}\nup", dice(1, w as u64), dice(3, h as u64), dice(4, w as u64), dice(5, h as u64), dice(1, 100), dice(2, 100), dice(3, 100), dice(4, 100)),
                _ => format!("wait {}", dice(1, 60)),
            };
            println!("{what}");
            let left = n(0) as i64 - 1;
            let s = a.script.as_mut().unwrap();
            if left > 0 { s.steps.push_front(format!("monkey {left} {}", n(1))); }
            for l in what.lines().rev() { s.steps.push_front(l.into()); }
        }
        "clip" => crate::snap::look(rest),
        "die" => std::process::abort(),
        "quit" => { a.write_down(); el.exit(); }
        "close" => a.close(),
        // there is no such mode any more
        "do" if rest == "Marking" => {}
        "do" if rest.starts_with("Tool(") => { let t = crate::marking::TOOLS.iter().map(|t| t.0).find(|t| format!("Tool({t:?})") == rest); if let Some(t) = t { a.act(crate::Do::Tool(t)); } }
        "do" => { let l = rest.to_string(); if let Some(b) = a.buttons.iter().find(|b| format!("{:?}", b.1) == l).map(|b| b.1).or_else(|| a.folded.iter().find(|b| format!("{:?}", b.1) == l).map(|b| b.1)) { a.act(b); } else { println!("no {l} in {:?}", a.buttons.iter().map(|b| b.1).collect::<Vec<_>>()); } }
        _ => println!("? {l}"),
    }
    true
}
