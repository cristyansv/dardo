//! Whoever has no Claude Code gets it from the app, and signs in.

use super::*;
use crate::claude::{Claude, Missing};

fn claude(missing: Option<Missing>) -> Provider {
    Provider {
        missing,
        ..provider("claude-code", missing.map(|_| "Get it in Terminal."))
    }
}

/// Somebody new, and this of it is missing.
async fn without(missing: Missing) -> World {
    let mut world = World::live();
    world.settings.agreed = None;
    world.brains.providers.replace(vec![claude(Some(missing))]);
    world.start();
    world.until(|view| view.claude.is_some()).await;
    world
}

impl World {
    fn has(&self, missing: Option<Missing>) {
        self.brains.providers.replace(vec![claude(missing)]);
    }

    /// The last of what was wanted of it is over.
    async fn ends(&self, how: Result<(), &str>) {
        self.brains.claude.end(how);
        settle().await;
    }

    fn wanted(&self) -> Vec<Missing> {
        self.brains.claude.wanted.borrow().clone()
    }

    /// What is missing, whether it comes, and why it did not.
    fn claude(&self) -> (Option<Missing>, bool, Option<String>) {
        let Claude {
            missing,
            comes,
            trouble,
        } = self.view().claude.unwrap();
        (missing, comes, trouble)
    }
}

#[tokio::test(flavor = "local")]
async fn it_comes_and_then_they_sign_in() {
    let world = without(Missing::Program).await;
    let view = world.view();
    assert_eq!((view.status(), view.doing), (Status::NeedsYou, None));
    assert_eq!(view.problem.unwrap().fix, Fix::Claude(Missing::Program));
    assert_eq!(world.claude(), (Some(Missing::Program), false, None));
    assert!(world.wanted().is_empty(), "they want it first");

    for _ in 0..2 {
        world.wish(Wish::Claude).await;
        assert_eq!(world.claude(), (Some(Missing::Program), true, None));
        assert_eq!(world.wanted(), [Missing::Program], "it comes already");
    }
    world.has(Some(Missing::SignIn));
    world.ends(Ok(())).await;
    assert_eq!(world.claude(), (Some(Missing::SignIn), true, None));
    assert_eq!(world.wanted(), [Missing::Program, Missing::SignIn]);
    world.wish(Wish::Claude).await;
    assert_eq!(world.wanted().len(), 3, "their browser opens once more");

    world.has(None);
    world.ends(Ok(())).await;
    assert_eq!((world.claude(), world.view().problem), ((None, false, None), None));
    world.wish(Wish::Claude).await;
    assert_eq!(world.wanted().len(), 3, "it is here");
}

#[tokio::test(flavor = "local")]
async fn whoever_is_signed_in_already_only_waits_for_it() {
    let world = without(Missing::Program).await;
    world.wish(Wish::Claude).await;
    world.has(None);
    world.ends(Ok(())).await;
    assert_eq!((world.claude(), world.wanted().len()), ((None, false, None), 1));
}

#[tokio::test(flavor = "local")]
async fn why_it_did_not_come_is_there_until_they_try_again() {
    let world = without(Missing::Program).await;
    world.wish(Wish::Claude).await;
    world.ends(Err("There is no room.")).await;
    let why = Some("There is no room.".to_owned());
    assert_eq!(world.claude(), (Some(Missing::Program), false, why));
    assert_eq!(world.wanted().len(), 1, "it is for them to try again");
    let said = world.view().problem.unwrap().notice.full;
    assert_eq!(said, "Claude Code is not here yet. There is no room.");
    world.wish(Wish::Claude).await;
    assert_eq!(world.claude(), (Some(Missing::Program), true, None));
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn they_can_bring_it_by_themselves() {
    let world = without(Missing::Program).await;
    sleep(Duration::from_secs(60)).await;
    assert_eq!(world.claude(), (Some(Missing::Program), false, None));
    world.has(None);
    sleep(Duration::from_secs(11)).await;
    assert_eq!((world.claude(), world.wanted().len()), ((None, false, None), 0));
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn nobody_works_for_whoever_is_signed_out() {
    let world = World::hearing().await;
    world.has(Some(Missing::SignIn));
    world
        .say("live.state", json!({"on": false, "error": "Claude Code answered 401."}))
        .await;
    let view = world.view();
    assert_eq!(
        (view.problem.unwrap().fix, view.doing),
        (Fix::Claude(Missing::SignIn), None)
    );
    world.wish(Wish::Talk(true)).await;
    assert_eq!(world.scene().pill, "Sign in to Claude Code");
    assert_eq!(world.brain().sessions(), 1);
    world.has(None);
    sleep(Duration::from_secs(11)).await;
    assert_eq!((world.view().problem, world.brain().sessions()), (None, 2));
}

#[tokio::test(flavor = "local")]
async fn nobody_needs_it_when_somebody_else_thinks() {
    let mut world = World::live();
    world.set("live_provider = 'claude-code:claude-opus-5-6'");
    world.secrets.set("GEMINI_API_KEY", "k").unwrap();
    world.settings.model = Some(GEMINI.into());
    let both = [provider("gemini", None), claude(Some(Missing::Program))];
    world.brains.providers.replace(both.into());
    world.start();
    let view = world.until(|view| view.claude.is_some()).await;
    assert_eq!(
        view.problem.unwrap().fix,
        Fix::Claude(Missing::Program),
        "Live needs it"
    );
    world.wish(Wish::Live(false)).await;
    assert_eq!(world.view().problem, None);
}
