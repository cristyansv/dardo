//! Insert: the user puts an answer of the agent into the field they are in.

use std::rc::Rc;

use freefall_lines::{MAX_TYPED, quote};
use freefall_planner::Ended;
use freefall_protocol::Mode;
use freefall_text::text::{is_format_char, len};
use tokio::task::spawn_local;

use super::asked::{Asked, Cause};
use super::refusal::{BUSY, Refusal};
use super::workplace::Workplace;

/// The app waits for this code: it takes its "Inserting" note back.
const CODE: &str = "insert";

/// Type an answer as one line, like any other line: past the safety gate, in
/// the mode of the session.
pub fn insert(place: &Rc<Workplace>, answer: &str) -> Result<(), Refusal> {
    let text = one_line(answer);
    if text.is_empty() || len(&text) > MAX_TYPED {
        return Err("invalid answer".into());
    }
    let turn = place.floor.take().ok_or(BUSY)?;
    // In Background the keys go to the shared app alone. In Drive they go to
    // the app in front, and the app checks that again right before it types.
    let target = place.terms.target_app.as_ref();
    if target.is_some() && place.terms.mode() == Mode::Drive && place.client.reported.front_app().as_ref() != target {
        place.error(
            CODE,
            "Private mode inserts only into the shared app; switch to it first",
        );
        return Ok(());
    }
    // It goes where the user is writing.
    place.forgot();
    let place = place.clone();
    spawn_local(async move {
        // They see themselves where that is.
        let cause = Cause {
            blind: true,
            ..Cause::default()
        };
        let line = format!("type {}", quote(&text));
        let ended = place.act(Rc::new(turn), Asked::once(cause), vec![line]).await;
        if let Err(refusal @ Refusal::Acting(_)) = &ended {
            place.error(refusal.code(), refusal.to_string());
        }
        if !ended.is_ok_and(|lines| lines.last().is_some_and(Ended::ran)) {
            place.error(CODE, "Insert did not run");
        }
    });
    Ok(())
}

/// Without line breaks, which would send it, and without the marks nobody
/// sees: escapes, zero-width characters, a change of direction.
fn one_line(text: &str) -> String {
    let seen = |c: &char| !c.is_control() && !is_format_char(*c);
    let words = text
        .split_whitespace()
        .map(|word| word.chars().filter(seen).collect::<String>());
    words.filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use freefall_gate::acting;
    use freefall_kernel::Config;
    use freefall_kernel::testing::ScriptedModel;
    use serde_json::{Value, json};
    use tokio::time::sleep;

    use super::*;
    use crate::session::testing::World;

    fn world(asked: Value) -> World {
        let config = Config {
            // Nobody is asked about a plain text here.
            risk_threshold: 1.1,
            ..Config::default()
        };
        World::with(asked, ScriptedModel::new([""; 0]), config)
    }

    #[test]
    fn an_answer_becomes_one_clean_line() {
        for (answer, line) in [
            ("  two\n lines\t", "two lines"),
            ("ri\u{202e}ght\u{1b}[0m", "right[0m"),
            ("\u{200b} \u{200b}", ""),
        ] {
            assert_eq!(one_line(answer), line);
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn types_the_answer_and_nothing_else() {
        let world = world(json!({}));
        insert(&world.place, "it is \"here\"\nor there").unwrap();
        assert!(insert(&world.place, "again").is_err());
        sleep(Duration::from_secs(1)).await;
        assert_eq!(world.app.lines(), [r#"type "it is \"here\" or there""#]);
        assert_eq!(world.app.labels(), ["Working", "Listening"]);
        assert!(world.app.heard("error").is_empty() && !world.place.floor.is_busy());
        for bad in [String::new(), "x".repeat(MAX_TYPED + 1)] {
            assert_eq!(insert(&world.place, &bad), Err("invalid answer".into()));
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn types_also_while_the_app_keeps_the_screen_back() {
        let world = world(json!({}));
        world.place.screen.held(Some("a password field".into())).unwrap();
        insert(&world.place, "hello").unwrap();
        sleep(Duration::from_secs(1)).await;
        assert_eq!(world.app.lines(), ["type \"hello\""]);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn says_when_nothing_was_typed() {
        for (mode, fails, codes) in [
            ("dry-run", Some("stale_target"), vec!["insert"]),
            ("guide", None, vec!["insert"]),
            ("background", None, vec!["agent_acting", "insert"]),
        ] {
            let world = world(json!({"mode": mode}));
            let _other = acting::lock(world.home.path()).unwrap();
            world.app.fails.borrow_mut().extend(fails);
            insert(&world.place, "hello").unwrap();
            sleep(Duration::from_secs(1)).await;
            assert_eq!(world.app.values("error", "code"), codes, "{mode}");
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_private_session_inserts_into_its_own_app() {
        let world = world(json!({"mode": "drive", "target_app": "Notes"}));
        for (front, lines) in [("Mail", 0), ("Notes", 1)] {
            let state = json!({"held": [], "pointer": {"x": 0, "y": 0}, "frontmost_app": front});
            world
                .place
                .client
                .reported
                .update(0.0, serde_json::from_value(state).unwrap());
            insert(&world.place, "hello").unwrap();
            sleep(Duration::from_secs(1)).await;
            assert_eq!(world.app.lines().len(), lines);
        }
        assert_eq!(world.app.values("error", "code"), ["insert"]);
    }
}
