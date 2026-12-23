//! Reading, cutting and writing screenshots.

mod area;
mod gray;
mod jpeg;
mod picture;
mod scale;
#[cfg(test)]
mod testing;

use std::fmt;

pub use area::Area;
pub use gray::{Gray, VISIBLY};
pub use jpeg::jpeg_size;
pub use picture::Picture;

/// Bytes for each pixel.
const RGB: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadPicture(String);

impl fmt::Display for BadPicture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the image cannot be read: {}", self.0)
    }
}

impl std::error::Error for BadPicture {}
