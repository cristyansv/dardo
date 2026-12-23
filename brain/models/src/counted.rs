//! A model, or a conversation with one, whose tokens somebody adds up.

use std::rc::Rc;

use async_stream::stream;
use freefall_kernel::model::Space;
use freefall_kernel::{Conversation, Frame, Model, ModelError, StreamTiming, Tokens, Turn};
use futures_util::future::LocalBoxFuture;
use futures_util::stream::LocalBoxStream;

/// Hears of each request once, when its reply is over or nobody wants the rest
/// of it: the model has read all of the question either way.
pub type Count = Rc<dyn Fn(Tokens)>;

pub struct Counted<M> {
    model: M,
    count: Count,
}

impl<M> Counted<M> {
    pub fn new(model: M, count: Count) -> Counted<M> {
        Counted { model, count }
    }
}

impl Model for Counted<Rc<dyn Model>> {
    fn name(&self) -> &str {
        self.model.name()
    }

    fn takes_images(&self) -> bool {
        self.model.takes_images()
    }

    fn space(&self) -> Space {
        self.model.space()
    }

    fn warm(&self) -> LocalBoxFuture<'_, Result<(), ModelError>> {
        self.model.warm()
    }

    fn stream<'a>(&'a self, turn: Turn<'a>) -> LocalBoxStream<'a, Result<String, ModelError>> {
        counted(self.model.stream(turn), turn.timing, &self.count)
    }
}

impl<C: Conversation> Conversation for Counted<C> {
    fn name(&self) -> &str {
        self.model.name()
    }

    fn ready(&mut self) -> LocalBoxFuture<'_, Result<bool, ModelError>> {
        self.model.ready()
    }

    fn ask<'a>(
        &'a mut self,
        text: &'a str,
        images: &'a [Rc<Frame>],
        timing: &'a StreamTiming,
    ) -> LocalBoxStream<'a, Result<String, ModelError>> {
        counted(self.model.ask(text, images, timing), timing, &self.count)
    }
}

fn counted<'a, T: 'a>(
    reply: LocalBoxStream<'a, T>,
    timing: &'a StreamTiming,
    count: &'a Count,
) -> LocalBoxStream<'a, T> {
    let request = Request { timing, count };
    Box::pin(stream! {
        let _request = request;
        for await piece in reply {
            yield piece;
        }
    })
}

struct Request<'a> {
    timing: &'a StreamTiming,
    count: &'a Count,
}

impl Drop for Request<'_> {
    fn drop(&mut self) {
        (self.count)(self.timing.tokens());
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use freefall_kernel::testing::{Reply, ScriptedModel};
    use futures_util::StreamExt;
    use futures_util::future::ready;

    use super::*;
    use crate::testing::reply_to;

    const USED: Tokens = Tokens {
        input: 3004,
        cached: 3000,
        output: 9,
        microdollars: 0,
        unpriced: 3013,
    };

    /// Two pieces of text, and it tells what it used with the first.
    fn reply() -> Reply {
        Reply {
            deltas: vec!["click 1 ".into(), "2\n".into()],
            tokens: USED,
            ..Reply::default()
        }
    }

    fn list() -> (Rc<RefCell<Vec<Tokens>>>, Count) {
        let list = Rc::new(RefCell::new(vec![]));
        let told = list.clone();
        (list, Rc::new(move |used| told.borrow_mut().push(used)))
    }

    #[tokio::test]
    async fn a_request_is_counted_once_when_its_reply_is_over() {
        let (list, count) = list();
        let model = Counted::new(ScriptedModel::new([reply(), reply()]) as Rc<dyn Model>, count);
        for n in 1..=2 {
            let pieces = reply_to(&model, "go", &[], &StreamTiming::start()).await.unwrap();
            assert_eq!(pieces, ["click 1 ", "2\n"]);
            assert_eq!(*list.borrow(), vec![USED; n]);
        }
    }

    #[tokio::test]
    async fn a_request_that_is_stopped_is_counted_too() {
        let (list, count) = list();
        let mut model = Counted::new(ScriptedModel::new([reply()]), count);
        let timing = StreamTiming::start();
        assert_eq!(model.name(), "fake:scripted");
        assert_eq!(model.ready().await, Ok(true));
        let mut pieces = model.ask("go", &[], &timing);
        assert_eq!(pieces.next().await, Some(Ok("click 1 ".into())));
        assert!(list.borrow().is_empty(), "there may be more to come");
        drop(pieces);
        assert_eq!(*list.borrow(), [USED]);
    }

    /// In everything else it is the model inside.
    #[tokio::test]
    async fn nobody_can_tell_that_it_is_counted() {
        struct Odd;
        impl Model for Odd {
            fn name(&self) -> &str {
                "odd:one"
            }
            fn takes_images(&self) -> bool {
                false
            }
            fn space(&self) -> Space {
                Space::Norm1000
            }
            fn warm(&self) -> LocalBoxFuture<'_, Result<(), ModelError>> {
                Box::pin(ready(Err(ModelError::other("cold"))))
            }
            fn stream<'a>(&'a self, _: Turn<'a>) -> LocalBoxStream<'a, Result<String, ModelError>> {
                unreachable!("nobody asks it")
            }
        }
        let model = Counted::new(Rc::new(Odd) as Rc<dyn Model>, list().1);
        assert_eq!(
            (model.name(), model.takes_images(), model.space()),
            ("odd:one", false, Space::Norm1000)
        );
        assert_eq!(model.warm().await, Err(ModelError::other("cold")));
    }
}
