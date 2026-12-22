//! A Freefall that runs no model itself. Its catalog is empty, so nobody has
//! one to ask for.

use freefall_kernel::SpeechError;
use freefall_kernel::speech::Samples;

use super::catalog::SpeechModel;
use super::store::Store;

pub(super) async fn transcribe(
    _: &SpeechModel,
    _: &Store,
    _: Samples,
    _: u32,
    _: &[&'static str],
) -> Result<String, SpeechError> {
    Err(SpeechError::Off)
}

pub(super) async fn warm(_: &SpeechModel, _: &Store, _: &[&'static str]) -> Result<(), SpeechError> {
    Err(SpeechError::Off)
}
