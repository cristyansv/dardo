//! Push to talk always has a way that works: the recognizer in the settings
//! and, when it cannot transcribe, a model that is ready on this computer.

use std::rc::Rc;

use freefall_kernel::speech::Samples;
use freefall_kernel::{Recognizer, SpeechError};
use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;

pub struct Fallback {
    /// An error: what the settings name cannot be made.
    first: Result<Rc<dyn Recognizer>, SpeechError>,
    /// Looked for when it is needed: a model may have been downloaded since.
    second: Box<dyn Fn() -> Option<Rc<dyn Recognizer>>>,
}

impl Fallback {
    pub fn new(
        first: Result<Rc<dyn Recognizer>, SpeechError>,
        second: impl Fn() -> Option<Rc<dyn Recognizer>> + 'static,
    ) -> Fallback {
        Fallback {
            first,
            second: Box::new(second),
        }
    }

    /// When neither can, the first one's error is the answer: it is about what
    /// the user chose.
    async fn first_that_can<T>(
        &self,
        ask: impl AsyncFn(&dyn Recognizer) -> Result<T, SpeechError>,
    ) -> Result<T, SpeechError> {
        let problem = match &self.first {
            Ok(first) => match ask(&**first).await {
                Err(problem) if !matches!(problem, SpeechError::TooLong { .. }) => problem,
                answer => return answer,
            },
            Err(problem) => problem.clone(),
        };
        match (self.second)() {
            Some(second) => ask(&*second).await.map_err(|_| problem),
            None => Err(problem),
        }
    }
}

impl Recognizer for Fallback {
    fn name(&self) -> &str {
        self.first.as_ref().map_or("none", |first| first.name())
    }

    fn warm(&self) -> LocalBoxFuture<'_, Result<(), SpeechError>> {
        self.first_that_can(async |recognizer| recognizer.warm().await)
            .boxed_local()
    }

    fn transcribe(&self, samples: Samples, rate: u32) -> LocalBoxFuture<'_, Result<String, SpeechError>> {
        self.first_that_can(async move |recognizer| recognizer.transcribe(samples.clone(), rate).await)
            .boxed_local()
    }
}

#[cfg(test)]
mod tests {
    use freefall_kernel::testing::ScriptedRecognizer;

    use super::*;

    /// What a request gets when the first says `first` and there may be a
    /// second one, and how often each was asked.
    async fn ask(
        first: Result<&str, SpeechError>,
        second: Option<Result<&str, SpeechError>>,
    ) -> (Result<String, SpeechError>, usize, usize) {
        let first = ScriptedRecognizer::new([first.map(str::to_owned)]);
        let second = second.map(|text| ScriptedRecognizer::new([text.map(str::to_owned)]));
        let ready = second.clone().map(|model| model as Rc<dyn Recognizer>);
        let both = Fallback::new(Ok(first.clone()), move || ready.clone());
        let answer = both.transcribe([0; 8].into(), 24_000).await;
        let asked = second.map_or(0, |model| model.heard.borrow().len());
        (answer, first.heard.borrow().len(), asked)
    }

    fn no_key() -> SpeechError {
        SpeechError::MissingKey {
            service: "OpenAI".into(),
            env: "OPENAI_API_KEY".into(),
        }
    }

    #[tokio::test]
    async fn a_model_here_answers_when_the_one_in_the_settings_cannot() {
        for problem in [
            no_key(),
            SpeechError::Off,
            SpeechError::Local("not ready".into()),
            SpeechError::Unreachable,
        ] {
            let answer = ask(Err(problem), Some(Ok("open safari"))).await;
            assert_eq!(answer, (Ok("open safari".into()), 1, 1));
        }
        // Also when the settings name nothing that can be made.
        let bad = Err(SpeechError::Other("unknown STT 'x'".into()));
        let both = Fallback::new(bad.clone(), || Some(ScriptedRecognizer::saying(["open safari"])));
        assert_eq!(both.transcribe([0; 8].into(), 24_000).await.unwrap(), "open safari");
        assert_eq!(
            Fallback::new(bad.clone(), || None)
                .transcribe([0; 8].into(), 24_000)
                .await,
            bad.map(|_| String::new())
        );
    }

    #[tokio::test]
    async fn the_one_in_the_settings_comes_first() {
        assert_eq!(
            ask(Ok("open mail"), Some(Ok("never"))).await,
            (Ok("open mail".into()), 1, 0)
        );
        // Hearing no words is an answer too.
        assert_eq!(ask(Ok(""), Some(Ok("never"))).await, (Ok(String::new()), 1, 0));
    }

    #[tokio::test]
    async fn its_error_is_the_one_the_user_reads() {
        assert_eq!(ask(Err(no_key()), None).await, (Err(no_key()), 1, 0));
        let broken = SpeechError::Local("onnx".into());
        assert_eq!(ask(Err(no_key()), Some(Err(broken))).await, (Err(no_key()), 1, 1));
    }

    #[tokio::test]
    async fn too_long_is_too_long_for_all() {
        let too_long = SpeechError::TooLong {
            service: "DeepSeek".into(),
            seconds: 130.0,
            limit: 120.0,
        };
        assert_eq!(
            ask(Err(too_long.clone()), Some(Ok("never"))).await,
            (Err(too_long), 1, 0)
        );
    }
}
