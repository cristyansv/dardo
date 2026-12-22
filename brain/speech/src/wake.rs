//! Somebody begins to talk, and the model is there when they pause.
//!
//! A Mac that is short of memory takes back what a model holds within seconds
//! when nobody talks. The next words waited 400 ms for it.

use std::rc::Rc;

use freefall_kernel::{Job, Recognizer};

/// Drop it when there are words to transcribe: they go first then, and bring
/// back the rest.
pub fn wake(speech: Rc<dyn Recognizer>) -> Job<()> {
    Job::spawn(async move {
        // What is wrong is told to whoever asks for the words.
        let _ = speech.warm().await;
    })
}
