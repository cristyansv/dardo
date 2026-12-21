//! Finding a thing on a screenshot from its description, for the live part.

use std::rc::Rc;

use freefall_kernel::model::Space;
use freefall_kernel::{Frame, Message, Model, ModelError, Role, StreamTiming, Turn};
use freefall_lines::commands::{GRID, LineParser, POINTER, Parsed};
use futures_util::StreamExt;
use futures_util::future::LocalBoxFuture;

const MAX_TOKENS: u32 = 200;

pub trait Grounder {
    /// `vendor:model`, as the settings name it.
    fn name(&self) -> &str;

    /// The middle of `target` in pixels of the screenshot. `None`: it is not
    /// there.
    fn locate<'a>(
        &'a self,
        target: &'a str,
        frame: &'a Rc<Frame>,
    ) -> LocalBoxFuture<'a, Result<Option<(i64, i64)>, ModelError>>;
}

/// Asks any model that sees for one `click X Y` line.
pub struct ModelGrounder(Rc<dyn Model>);

impl ModelGrounder {
    pub fn new(model: Rc<dyn Model>) -> ModelGrounder {
        ModelGrounder(model)
    }
}

impl Grounder for ModelGrounder {
    fn name(&self) -> &str {
        self.0.name()
    }

    fn locate<'a>(
        &'a self,
        target: &'a str,
        frame: &'a Rc<Frame>,
    ) -> LocalBoxFuture<'a, Result<Option<(i64, i64)>, ModelError>> {
        Box::pin(async move {
            let messages = question(target, frame, self.0.space());
            let timing = StreamTiming::start();
            let turn = Turn {
                messages: &messages,
                images: std::slice::from_ref(frame),
                tools: &[],
                max_tokens: MAX_TOKENS,
                timing: &timing,
            };
            let mut reply = self.0.stream(turn);
            let size = (Some(frame.width.into()), Some(frame.height.into()));
            let mut parser =
                LineParser::new(size.0, size.1, self.0.space().as_str(), None, false).map_err(ModelError::other)?;
            // The first point is the answer. What comes after it is not waited for.
            while let Some(piece) = reply.next().await {
                if let Some(point) = point_in(parser.feed(&piece?.text)) {
                    return Ok(Some(point));
                }
            }
            Ok(point_in(parser.flush()))
        })
    }
}

fn question(target: &str, frame: &Frame, space: Space) -> [Message; 2] {
    let units = match space {
        Space::Norm1000 => format!("on a 0-{GRID} grid (0 0 top-left, {GRID} {GRID} bottom-right)"),
        Space::Pixels => format!("in screenshot pixels (the screenshot is {}x{})", frame.width, frame.height),
    };
    let ask = format!(
        "Click the center of: {target}.\nReply with exactly one line `click X Y` {units}, or `say \"not found\"` if it is \
         not visible."
    );
    [
        Message::new(Role::System, "You are a GUI grounding model. Output one command line only."),
        Message::new(Role::User, ask),
    ]
}

fn point_in(lines: Vec<Parsed>) -> Option<(i64, i64)> {
    lines.into_iter().find_map(|line| match line {
        Parsed::Command(c) if POINTER.contains(&c.verb.as_str()) && c.verb != "drag" => c.point(),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::frame;
    use freefall_kernel::testing::ScriptedModel;

    type Found = Result<Option<(i64, i64)>, String>;

    /// What was found, and the question that was asked.
    async fn found(reply: &str, space: Space) -> (Found, String) {
        let mut model = ScriptedModel::new([reply]);
        Rc::get_mut(&mut model).unwrap().space = space;
        let found = ModelGrounder::new(model.clone()).locate("the Save button", &frame(1920, 1080)).await;
        (found.map_err(|e| e.to_string()), model.prompt(0))
    }

    #[tokio::test]
    async fn the_first_point_is_the_answer() {
        for (reply, space, expected) in [
            ("click 500 300", Space::Pixels, Some((500, 300))),
            ("Sure!\nclick 500 300\nclick 1 1\n", Space::Pixels, Some((500, 300))),
            ("```\nclick 500 500\n```", Space::Norm1000, Some((960, 540))),
            ("say \"not found\"", Space::Pixels, None),
            ("click 5000 300\ndrag 1 1 2 2\n", Space::Pixels, None),
            ("", Space::Pixels, None),
        ] {
            assert_eq!(found(reply, space).await.0, Ok(expected), "{reply}");
        }
    }

    #[tokio::test]
    async fn a_failed_request_is_not_a_missing_target() {
        let model = ScriptedModel::new([ModelError::other("no credit")]);
        let found = ModelGrounder::new(model).locate("the Save button", &frame(1920, 1080)).await;
        assert_eq!(found.unwrap_err().to_string(), "no credit");
    }

    #[tokio::test]
    async fn asks_in_the_space_of_the_model() {
        for (space, units) in [
            (Space::Pixels, "in screenshot pixels (the screenshot is 1920x1080)"),
            (Space::Norm1000, "on a 0-1000 grid (0 0 top-left, 1000 1000 bottom-right)"),
        ] {
            let expected = format!(
                "Click the center of: the Save button.\nReply with exactly one line `click X Y` {units}, or `say \"not \
                 found\"` if it is not visible."
            );
            assert_eq!(found("", space).await.1, expected);
        }
    }
}
