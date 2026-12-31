//! For the crate opener, on Android.
#[derive(Debug)]
pub struct Error;
impl std::fmt::Display for Error { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("Android") } }
pub fn open(p: impl AsRef<std::ffi::OsStr>) -> Result<(), Error> { droid::view(&p.as_ref().to_string_lossy()).then_some(()).ok_or(Error) }
pub fn open_browser(p: impl AsRef<std::ffi::OsStr>) -> Result<(), Error> { open(p) }
