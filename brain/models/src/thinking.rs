//! Models answer without thinking first, for speed. One that refuses that is
//! asked once more with it, and from then on.

use std::cell::Cell;

use async_stream::try_stream;
use freefall_kernel::ModelError;
use freefall_kernel::model::Cause;
use futures_util::Stream;

/// What a model may spend on thinking on top of the turn's own tokens. It
/// counts against `max_tokens`: without it a short turn can spend everything
/// thinking and return no command. Billed only when used.
const ROOM: u32 = 2048;

pub struct Unthinking {
    /// Part of what this service answers for a model that always thinks, in
    /// small letters.
    refusal: &'static str,
    /// This model said so.
    refused: Cell<bool>,
}

impl Unthinking {
    pub fn unless(refusal: &'static str) -> Unthinking {
        Unthinking {
            refusal,
            refused: Cell::new(false),
        }
    }

    /// `request` asks the model, with its thinking or without, for as many
    /// tokens as it is given.
    pub fn ask<'a, S>(
        &'a self,
        max_tokens: u32,
        request: impl Fn(bool, u32) -> S + 'a,
    ) -> impl Stream<Item = Result<String, ModelError>> + 'a
    where
        S: Stream<Item = Result<String, ModelError>> + 'a,
    {
        try_stream! {
            let mut thinks = self.refused.get();
            if !thinks {
                for await piece in request(false, max_tokens) {
                    match piece {
                        // It comes before any text, so nothing is said twice.
                        Err(e) if self.is_refusal(&e) => thinks = true,
                        piece => yield piece?,
                    }
                }
                self.refused.set(thinks);
            }
            if thinks {
                for await piece in request(true, max_tokens + ROOM) {
                    yield piece?;
                }
            }
        }
    }

    fn is_refusal(&self, e: &ModelError) -> bool {
        matches!(e.cause, Cause::Status { code: 400, .. }) && e.to_string().to_lowercase().contains(self.refusal)
    }
}
