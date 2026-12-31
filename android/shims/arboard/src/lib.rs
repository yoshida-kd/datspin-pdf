//! For the crate arboard, on Android: words only.
use std::borrow::Cow;
#[derive(Debug)]
pub struct Error;
impl std::fmt::Display for Error { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("Android") } }
impl std::error::Error for Error {}
pub struct ImageData<'a> { pub width: usize, pub height: usize, pub bytes: Cow<'a, [u8]> }
pub struct Clipboard;
impl Clipboard {
    pub fn new() -> Result<Self, Error> { Ok(Clipboard) }
    pub fn set_text<'a>(&mut self, s: impl Into<Cow<'a, str>>) -> Result<(), Error> { droid::copy(&s.into()).then_some(()).ok_or(Error) }
    pub fn get_text(&mut self) -> Result<String, Error> { droid::paste().ok_or(Error) }
    pub fn set_image(&mut self, _: ImageData) -> Result<(), Error> { Err(Error) }
    pub fn get_image(&mut self) -> Result<ImageData<'static>, Error> { Err(Error) }
}
