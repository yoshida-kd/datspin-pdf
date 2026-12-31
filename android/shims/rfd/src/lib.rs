//! For the crate rfd, on Android: a file that is chosen comes later (droid::come), a new one is written first and then given to
//! the place the person chooses (droid::saved).
use std::path::{Path, PathBuf};
#[derive(Default)]
pub struct FileDialog { name: String, pdf: bool }
impl FileDialog {
    pub fn new() -> Self { Self::default() }
    pub fn add_filter(mut self, _: impl Into<String>, l: &[impl ToString]) -> Self { self.pdf = l.iter().all(|e| e.to_string().eq_ignore_ascii_case("pdf")); self }
    pub fn set_parent<W>(self, _: &W) -> Self { self }
    pub fn set_directory(self, _: impl AsRef<Path>) -> Self { self }
    pub fn set_title(self, _: impl Into<String>) -> Self { self }
    pub fn set_file_name(mut self, n: impl Into<String>) -> Self { self.name = n.into(); self }
    pub fn pick_file(self) -> Option<PathBuf> { if self.pdf { droid::pick(); } else { droid::add(false); } None }
    pub fn pick_files(self) -> Option<Vec<PathBuf>> { droid::add(true); None }
    pub fn save_file(self) -> Option<PathBuf> { droid::new_file(&self.name) }
}
