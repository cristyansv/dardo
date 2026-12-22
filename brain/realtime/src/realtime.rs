//! A live conversation as its owner holds it.

use std::future::Future;

use freefall_kernel::speech::Samples;
use freefall_kernel::{Platform, SessionClock};
use freefall_live::Finder;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::sync::watch;
use tokio::task::spawn_local;

use crate::service::Service;
use crate::talk::{Order, talk};

/// What a conversation needs besides the service.
pub struct Parts {
    pub finder: Finder,
    pub clock: SessionClock,
    pub platform: Platform,
    /// The client plays the model's voice.
    pub speak: bool,
    /// The app that started this brain asks. Anybody else gets only the
    /// services that the settings allow.
    pub owner: bool,
}

/// A conversation with a service that hears, sees and speaks. It ends when
/// this is dropped.
pub struct Realtime {
    orders: UnboundedSender<Order>,
    provider: String,
    fell_back: Option<String>,
    fps: f64,
    ended: watch::Receiver<Option<String>>,
}

impl Realtime {
    pub(crate) fn start(
        service: Box<dyn Service>,
        provider: String,
        fell_back: Option<String>,
        parts: Parts,
    ) -> Realtime {
        let fps = service.facts().fps;
        let (orders, inbox) = unbounded_channel();
        let (tell, ended) = watch::channel(None);
        // Not a `Job`: it ends when `orders` is dropped, and says goodbye.
        spawn_local(async move {
            let why = talk(service, parts, inbox).await;
            let _ = tell.send(why);
        });
        Realtime {
            orders,
            provider,
            fell_back,
            fps,
            ended,
        }
    }

    /// What the microphone hears next, at [`freefall_live::RATE`].
    pub fn hear(&self, samples: Samples) {
        self.order(Order::Hear(samples));
    }

    /// The user stopped everything: what the model is doing ends here.
    pub fn stop(&self) {
        self.order(Order::Stop);
    }

    fn order(&self, order: Order) {
        // Nobody takes it once the service has ended the conversation.
        let _ = self.orders.send(order);
    }

    /// The service and the model that it is with.
    pub fn provider(&self) -> &str {
        &self.provider
    }

    /// Why it is not the one that was asked for, in words that are safe to
    /// show. `None`: it is.
    pub fn fell_back(&self) -> Option<&str> {
        self.fell_back.as_deref()
    }

    /// Screenshots a second that the service takes at most.
    pub fn fps(&self) -> f64 {
        self.fps
    }

    /// Wait until the service ends the conversation. The answer is why, in
    /// words that are safe to show.
    pub fn ended(&self) -> impl Future<Output = String> + use<> {
        let mut ended = self.ended.clone();
        async move {
            let why = ended.wait_for(Option::is_some).await.ok().and_then(|why| why.clone());
            why.unwrap_or("the conversation broke off".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use freefall_live::testing::World;
    use futures_util::future::LocalBoxFuture;
    use tokio::sync::mpsc::UnboundedReceiver;
    use tokio::task::LocalSet;
    use tokio::time::timeout;

    use super::*;
    use crate::service::{Event, Facts, Input};
    use crate::testing::{facts, parts};

    struct Broken;

    impl Service for Broken {
        fn facts(&self) -> Facts {
            facts()
        }

        fn carry(
            self: Box<Self>,
            _: UnboundedReceiver<Input>,
            _: UnboundedSender<Event>,
        ) -> LocalBoxFuture<'static, String> {
            Box::pin(async { panic!("a mistake in here") })
        }
    }

    #[tokio::test(start_paused = true)]
    async fn its_owner_hears_of_the_end_even_when_it_breaks_off() {
        LocalSet::new()
            .run_until(async {
                let parts = parts(World::new().finder(), false);
                let live = Realtime::start(Box::new(Broken), "x:y".into(), None, parts);
                let ended = timeout(Duration::from_secs(1), live.ended()).await;
                assert_eq!(ended.as_deref(), Ok("the conversation broke off"));
            })
            .await;
    }
}
