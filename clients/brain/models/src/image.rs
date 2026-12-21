//! Screenshots inside a request: the JPEG becomes base64 text while the body
//! is written, so no copy of the picture is made first.

use base64::display::Base64Display;
use base64::engine::general_purpose::STANDARD;
use freefall_kernel::Frame;
use serde::{Serialize, Serializer};

pub const MIME: &str = "image/jpeg";

/// The JPEG as base64 text.
pub struct Base64<'a>(pub &'a Frame);

impl Serialize for Base64<'_> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_str(&Base64Display::new(&self.0.jpeg, &STANDARD))
    }
}

/// The JPEG as a `data:` URL.
pub struct DataUrl<'a>(pub &'a Frame);

impl Serialize for DataUrl<'_> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_str(&format_args!(
            "data:{MIME};base64,{}",
            Base64Display::new(&self.0.jpeg, &STANDARD)
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn writes_a_jpeg_as_text() {
        let frame = Frame::new(b"\xff\xd8jpeg".to_vec(), 10, 10, 0.0);
        assert_eq!(
            json!([Base64(&frame), DataUrl(&frame)]),
            json!(["/9hqcGVn", "data:image/jpeg;base64,/9hqcGVn"])
        );
    }
}
