//! For the crate softbuffer, on Android. That one makes and sends the whole window for each frame; here the pixels stay, and only
//! the place that changed is copied: a pen's line would be late otherwise.
use ndk::hardware_buffer_format::HardwareBufferFormat;
use ndk::native_window::NativeWindow;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::marker::PhantomData;
use std::num::NonZeroU32;

#[derive(Debug)]
pub struct SoftBufferError;
pub struct Context<D>(PhantomData<D>);
impl<D> Context<D> { pub fn new(_: D) -> Result<Self, SoftBufferError> { Ok(Context(PhantomData)) } }
#[derive(Clone, Copy, Debug)]
pub struct Rect { pub x: u32, pub y: u32, pub width: NonZeroU32, pub height: NonZeroU32 }
pub struct Surface<D, W> { window: NativeWindow, _keep: W, px: Vec<u32>, w: usize, h: usize, shown: bool, _d: PhantomData<D> }
impl<D, W: HasWindowHandle> Surface<D, W> {
    pub fn new(_: &Context<D>, w: W) -> Result<Self, SoftBufferError> {
        let RawWindowHandle::AndroidNdk(a) = w.window_handle().map_err(|_| SoftBufferError)?.as_raw() else { return Err(SoftBufferError) };
        // SAFETY: the handle is of a window that is there now; a reference of our own is taken
        let window = unsafe { NativeWindow::clone_from_ptr(a.a_native_window.cast()) };
        Ok(Surface { window, _keep: w, px: vec![], w: 0, h: 0, shown: false, _d: PhantomData })
    }
    pub fn resize(&mut self, w: NonZeroU32, h: NonZeroU32) -> Result<(), SoftBufferError> {
        let (nw, nh) = (w.get() as usize, h.get() as usize);
        if (nw, nh) == (self.w, self.h) { return Ok(()); }
        self.window.set_buffers_geometry(nw as i32, nh as i32, Some(HardwareBufferFormat::R8G8B8X8_UNORM)).map_err(|_| SoftBufferError)?;
        (self.px, self.w, self.h, self.shown) = (vec![0; nw * nh], nw, nh, false);
        Ok(())
    }
    pub fn buffer_mut(&mut self) -> Result<Buffer<'_, D, W>, SoftBufferError> { Ok(Buffer(self)) }
}
pub struct Buffer<'a, D, W>(&'a mut Surface<D, W>);
impl<D, W> std::ops::Deref for Buffer<'_, D, W> { type Target = [u32]; fn deref(&self) -> &[u32] { &self.0.px } }
impl<D, W> std::ops::DerefMut for Buffer<'_, D, W> { fn deref_mut(&mut self) -> &mut [u32] { &mut self.0.px } }
impl<D, W> Buffer<'_, D, W> {
    pub fn age(&self) -> u8 { self.0.shown.into() }
    pub fn present(self) -> Result<(), SoftBufferError> { self.send(None) }
    pub fn present_with_damage(self, l: &[Rect]) -> Result<(), SoftBufferError> {
        let r = l.iter().fold(None, |a: Option<[i32; 4]>, r| { let b = [r.x as i32, r.y as i32, (r.x + r.width.get()) as i32, (r.y + r.height.get()) as i32]; Some(a.map_or(b, |a| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])) });
        if r.is_none() { return Ok(()); }
        self.send(r)
    }
    fn send(self, place: Option<[i32; 4]>) -> Result<(), SoftBufferError> {
        let s = self.0;
        let all = [0, 0, s.w as i32, s.h as i32];
        let p = place.unwrap_or(all);
        // the system tells how much of this buffer has to be written: it may hold an older frame
        let mut d = ndk::native_window::Rect { left: p[0], top: p[1], right: p[2], bottom: p[3] };
        let mut b = s.window.lock(Some(&mut d)).map_err(|_| SoftBufferError)?;
        let (stride, w, h) = (b.stride(), b.width().min(s.w), b.height().min(s.h));
        let (x0, x1) = ((d.left.max(0) as usize).min(w), (d.right.max(0) as usize).min(w));
        let (y0, y1) = ((d.top.max(0) as usize).min(h), (d.bottom.max(0) as usize).min(h));
        let to: *mut u32 = b.bits().cast();
        for y in y0..y1 {
            // SAFETY: within the rows and the width the system told
            let row = unsafe { std::slice::from_raw_parts_mut(to.add(y * stride + x0), x1.saturating_sub(x0)) };
            for (t, f) in row.iter_mut().zip(&s.px[y * s.w + x0..]) { *t = 0xff00_0000 | (f & 0xff00) | (f >> 16 & 0xff) | (f & 0xff) << 16; }
        }
        drop(b);
        s.shown = true;
        Ok(())
    }
}
