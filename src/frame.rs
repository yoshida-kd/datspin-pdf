//! The window's own bar and the row of tabs are one (Windows; the user, 2026-12-31): no bar of the system's above the tabs, its three
//! buttons are drawn at their right. All that Windows does with a window stays its work: it is only told which part of ours is what
//! (moving, the edge at the top, the menu, the places it offers over the button for the full size).
#![cfg_attr(not(windows), allow(dead_code))]
use crate::paint::Rect;

/// How wide each of the three buttons is, in the system's pixels at 100 %.
pub const WIDE: f64 = 46.;
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part { /** ours */ Inside, /** the window is moved by it */ Bar, Top, TopLeft, TopRight, Small, Full, Close }

/// What a place is. w: the window's width; strip: how high the row is; grip: how much of it is the edge to pull at (0: the window is
/// as large as the screen); each: a button's width; taken: what can be pressed there.
pub fn part(x: i32, y: i32, w: i32, strip: i32, grip: i32, each: i32, taken: &[Rect]) -> Part {
    if y < 0 || y >= strip || x < 0 || x >= w { return Part::Inside; }
    // the buttons go up to the corner: with the full size one can throw the pointer there
    let edge = (grip / 2).max(i32::from(grip > 0));
    if y < edge { return if x < grip { Part::TopLeft } else if x >= w - grip { Part::TopRight } else { Part::Top }; }
    if x >= w - 3 * each { return [Part::Small, Part::Full, Part::Close][((x - (w - 3 * each)) / each.max(1)).min(2) as usize]; }
    if taken.iter().any(|r| r.has(x.into(), y.into())) { return Part::Inside; }
    if y < grip { return Part::Top; }
    Part::Bar
}

#[cfg(windows)]
mod sys {
    use super::*;
    use std::sync::Mutex;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT};
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    const WM_NCMOUSELEAVE: u32 = 0x02a2;

    struct State { strip: i32, taken: Vec<Rect>, /** the button the pointer is on, the one that is held */ over: Option<Part>, held: Option<Part>, news: bool, wake: Option<Box<dyn Fn() + Send>> }
    static STATE: Mutex<State> = Mutex::new(State { strip: 0, taken: vec![], over: None, held: None, news: false, wake: None });
    // never held while the system is called: it calls back
    fn with<T>(f: impl FnOnce(&mut State) -> T) -> T { f(&mut STATE.lock().unwrap_or_else(|e| e.into_inner())) }

    /// How high the edge at the top is, the system's bar left out.
    fn grip(dpi: u32) -> i32 { unsafe { GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) } }
    /// What the system's bar and edge take away from a window's height, and is ours now.
    pub fn saved() -> u32 { unsafe { let d = GetDpiForSystem(); (grip(d) + GetSystemMetricsForDpi(SM_CYCAPTION, d)) as u32 } }
    pub fn full(h: HWND) -> bool { unsafe { IsZoomed(h) != 0 } }
    pub fn over() -> Option<Part> { with(|s| s.over) }
    /// Has something changed at the buttons since this was asked?
    pub fn news() -> bool { with(|s| std::mem::take(&mut s.news)) }
    pub fn tell(strip: i32, taken: Vec<Rect>) { with(|s| (s.strip, s.taken) = (strip, taken)); }
    fn point(over: Option<Part>) { with(|s| if s.over != over { s.over = over; s.news = true; if let Some(w) = &s.wake { w(); } }); }

    /// From now on the window has no bar of the system's. want: how large its inside is to be.
    pub fn begin(h: HWND, want: (i32, i32), wake: impl Fn() + Send + 'static) {
        with(|s| s.wake = Some(Box::new(wake)));
        // SAFETY: our own window, on its own thread; the sizes are plain numbers
        unsafe {
            if SetWindowSubclass(h, Some(hear), 1, 0) == 0 { return; }
            SetWindowPos(h, std::ptr::null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            if full(h) { return; }
            let (mut all, mut inside) = (RECT::default(), RECT::default());
            if GetWindowRect(h, &mut all) == 0 || GetClientRect(h, &mut inside) == 0 { return; }
            let (dx, dy) = (want.0 - inside.right, want.1 - inside.bottom);
            if (dx, dy) != (0, 0) { SetWindowPos(h, std::ptr::null_mut(), 0, 0, all.right - all.left + dx, all.bottom - all.top + dy, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE); }
        }
    }
    unsafe extern "system" fn hear(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
        let next = || unsafe { DefSubclassProc(h, m, w, l) };
        // SAFETY: what the system's texts say of each message's numbers
        unsafe {
            // a slide show without any frame
            if GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_CAPTION != WS_CAPTION { return next(); }
            let dpi = GetDpiForWindow(h);
            match m {
                WM_NCCALCSIZE if w != 0 => {
                    let r = &raw mut (*(l as *mut NCCALCSIZE_PARAMS)).rgrc[0];
                    let top = (*r).top;
                    let out = next();
                    if out != 0 { return out; }
                    // the edges at the sides and the foot stay the system's; a window of the full size is larger than the screen by them
                    (*r).top = top + if full(h) { grip(dpi) } else { 0 };
                    0
                }
                WM_NCHITTEST => {
                    let out = next();
                    if out != HTCLIENT as LRESULT { return out; }
                    let mut p = POINT { x: (l & 0xffff) as i16 as i32, y: (l >> 16 & 0xffff) as i16 as i32 };
                    let mut r = RECT::default();
                    if ScreenToClient(h, &mut p) == 0 || GetClientRect(h, &mut r) == 0 { return out; }
                    let each = (WIDE * f64::from(dpi) / 96.).round() as i32;
                    let g = if full(h) { 0 } else { grip(dpi) };
                    (match with(|s| part(p.x, p.y, r.right, s.strip, g, each, &s.taken)) { Part::Inside => HTCLIENT, Part::Bar => HTCAPTION, Part::Top => HTTOP, Part::TopLeft => HTTOPLEFT, Part::TopRight => HTTOPRIGHT, Part::Small => HTMINBUTTON, Part::Full => HTMAXBUTTON, Part::Close => HTCLOSE }) as LRESULT
                }
                WM_NCMOUSEMOVE => {
                    let on = button(w);
                    point(on);
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: h, dwHoverTime: 0 };
                    TrackMouseEvent(&mut t);
                    if on.is_some() { 0 } else { next() }
                }
                WM_NCMOUSELEAVE => { point(None); with(|s| s.held = None); next() }
                WM_MOUSEMOVE => { point(None); next() }
                // the system would draw buttons of its own while one is held
                WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if button(w).is_some() => { with(|s| s.held = button(w)); 0 }
                WM_NCLBUTTONUP if button(w).is_some() => {
                    let on = button(w);
                    if with(|s| s.held.take()) == on {
                        let c = match on { Some(Part::Small) => SC_MINIMIZE, Some(Part::Full) if full(h) => SC_RESTORE, Some(Part::Full) => SC_MAXIMIZE, _ => SC_CLOSE };
                        point(None);
                        PostMessageW(h, WM_SYSCOMMAND, c as WPARAM, 0);
                    }
                    0
                }
                // to a screen of another scale: the size the system proposes; the window library adds a bar that is not there
                WM_DPICHANGED => {
                    let r = *(l as *const RECT);
                    let out = next();
                    SetWindowPos(h, std::ptr::null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                    out
                }
                _ => next(),
            }
        }
    }
    fn button(w: WPARAM) -> Option<Part> { match w as u32 { HTMINBUTTON => Some(Part::Small), HTMAXBUTTON => Some(Part::Full), HTCLOSE => Some(Part::Close), _ => None } }
}
#[cfg(windows)]
pub use sys::{begin, full, news, over, saved, tell};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_a_place_is() {
        let tab = [Rect::new(50, 6, 200, 35)];
        let at = |x, y| part(x, y, 1000, 41, 8, 46, &tab);
        assert_eq!([at(100, 20), at(400, 20), at(400, 41), at(400, 1), at(3, 1), at(997, 1)], [Part::Inside, Part::Bar, Part::Inside, Part::Top, Part::TopLeft, Part::TopRight]);
        assert_eq!([at(870, 20), at(920, 20), at(960, 20), at(999, 20)], [Part::Small, Part::Full, Part::Close, Part::Close]);
        // between a tab and the edge one can still pull; the full size has no edge, the corner is the closing button
        assert_eq!([at(400, 6), at(100, 7)], [Part::Top, Part::Inside]);
        let full = |x, y| part(x, y, 1000, 41, 0, 46, &tab);
        assert_eq!([full(999, 0), full(400, 0), full(0, 0)], [Part::Close, Part::Bar, Part::Bar]);
    }
}
