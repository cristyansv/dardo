//! Tells the app how much the models have read and written today.

use freefall_protocol::brain::Tokens;
use freefall_protocol::ev;
use tokio::sync::watch;

use super::wire::Wire;

/// At once, and then each time it changes.
pub async fn tell(mut today: watch::Receiver<Tokens>, wire: &Wire) {
    loop {
        let tokens = *today.borrow_and_update();
        wire.tell(ev::TOKENS_TODAY, &tokens);
        if today.changed().await.is_err() {
            // Nobody counts them any more.
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use freefall_protocol::brain::Tokens;
    use serde_json::json;
    use tokio::time::sleep;

    use crate::session::testing::World;

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn only_an_app_that_asked_for_it_is_told() {
        let (none, some) = (
            json!({"input": 0, "cached": 0, "output": 0, "microdollars": 0, "unpriced": 0}),
            json!({"input": 5000, "cached": 4000, "output": 60, "microdollars": 3000, "unpriced": 7}),
        );
        for (can, told) in [(json!(["tokens"]), vec![none, some]), (json!(["draw"]), vec![])] {
            let world = World::unseen(json!({"capabilities": can}));
            sleep(Duration::from_millis(1)).await;
            world.services.tokens.send_replace(Tokens {
                input: 5000,
                cached: 4000,
                output: 60,
                microdollars: 3000,
                unpriced: 7,
            });
            sleep(Duration::from_millis(1)).await;
            assert_eq!(world.app.heard("tokens.today"), told);
        }
    }
}
