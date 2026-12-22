//! The patterns of the rules are built when they are first asked for. That
//! takes a twentieth of a second, which the first line of the user would wait.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use freefall_kernel::Platform;
use freefall_kernel::config::RiskCheck;
use freefall_lines::{Command, Element, Verb};
use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, ready};

use crate::{Ask, AskedFor, Asks, Confirm, Gate, Landing, Settings, Verdict};

/// Judges a text and a Return that nobody wrote, so that the next ones find
/// the patterns there. For a thread of its own, when the program starts.
pub fn warm() {
    judge(
        "ask me first\ndon't send it without asking me\nsend it",
        "hello",
        "Message",
    );
}

/// What the user `asked` for, in a field of this name.
fn judge(asked: &str, text: &str, field: &str) {
    let settings = Settings {
        platform: Platform::host(),
        live: true,
        asks: Asks::First,
        risk_check: RiskCheck::Mutating,
        fast_path: true,
        threshold: 1.0,
        timeout: Duration::ZERO,
    };
    let gate = Gate::new(None, Rc::new(Nobody), settings, Rc::default()).for_the_user(AskedFor::in_words(asked));
    let field = Element {
        role: "AXTextArea".into(),
        title: field.into(),
        ..Element::default()
    };
    let landing = Landing {
        targets: vec![Arc::new(field)],
        ..Landing::default()
    };
    for verb in [Verb::Type(text.into()), Verb::Press(vec!["return"])] {
        let cmd = Command::new(verb);
        let judged = async {
            gate.finalize(&cmd, gate.assess(&cmd, None, "", &landing, true).await)
                .await
        };
        judged
            .now_or_never()
            .expect("without a decider there is nothing to wait for");
    }
}

struct Nobody;

impl Confirm for Nobody {
    fn reported_held(&self) -> Option<Vec<String>> {
        Some(vec![])
    }

    fn decided(&self, _: &Command, _: &Verdict) {}

    fn ask(&self, _: Ask) -> LocalBoxFuture<'_, bool> {
        Box::pin(ready(false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::linear::BUILT;

    /// It notices what is missing when it runs alone: the other tests build the
    /// patterns, too.
    #[test]
    fn the_first_line_of_the_user_finds_the_patterns_there() {
        warm();
        let built = BUILT.get();
        for asked in [
            "escribe llego tarde y envíalo",
            "abre el correo",
            "pregúntame antes, no lo envíes",
        ] {
            judge(asked, "llego tarde", "Mensaje");
        }
        assert_eq!(BUILT.get(), built);
    }
}
