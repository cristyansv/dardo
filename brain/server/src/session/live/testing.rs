//! What the tests of Live share with those of its desk.

use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::Config;
use freefall_kernel::testing::ScriptedModel;
use freefall_live::Desk;
use serde_json::Value;
use tokio::time::sleep;

use super::LiveMode;
use crate::session::testing::World;

pub const CLAUDE: &str = "claude-code:opus";

/// The user chose both.
pub fn config() -> Config {
    Config {
        live_provider: CLAUDE.into(),
        stt: "parakeet:v3".into(),
        named: ["live_provider", "stt"].map(String::from).into(),
        risk_threshold: 1.1,
        ..Config::default()
    }
}

pub fn world(asked: Value, config: Config) -> (World, Rc<LiveMode>) {
    let world = World::with(asked, ScriptedModel::new(["press tab\ndone \"did it\"\n"]), config);
    let live = world.session.live.clone();
    (world, live)
}

/// Turned on, and what the model may use.
pub async fn desk(world: &World, live: &Rc<LiveMode>) -> Rc<dyn Desk> {
    live.start(None, false);
    sleep(Duration::from_secs(1)).await;
    let finder = world.services.finder.borrow();
    finder.as_ref().unwrap().desk.clone()
}
