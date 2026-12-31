//! Scans of bound books made into clean pages: every step moves pixels or multiplies them by a smooth gain, none draws a glyph.
//! Taken over from Refolio (Python with OpenCV) piece by piece; each piece gives the same pixels (tools/compare.py).
pub mod book;
pub mod dewarp;
pub mod geometry;
pub mod gutter;
pub mod gpu;
pub mod illum;
pub mod img;
pub mod layout;
pub mod margins;
pub mod metrics;
pub mod nlm;
pub mod rows;
pub mod sr;
pub mod sv600;
pub mod tidy;
