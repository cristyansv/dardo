//! A conversation in the shapes the services want it.

use std::rc::Rc;

use freefall_kernel::{Frame, Message, Role};

/// The instructions: every system message.
pub fn system(messages: &[Message]) -> String {
    joined(
        messages
            .iter()
            .filter(|m| m.role == Role::System)
            .map(|m| m.content.as_str()),
    )
}

/// What was said, for a service that takes the instructions apart.
pub fn said(messages: &[Message]) -> impl Iterator<Item = &Message> {
    messages.iter().filter(|m| m.role != Role::System)
}

/// Each message as `write` makes it from its role, its text and its images.
/// The images belong to the last message when it is the user's, otherwise to
/// one of their own.
pub fn with_images<'a, M>(
    messages: impl IntoIterator<Item = &'a Message>,
    images: &'a [Rc<Frame>],
    write: impl Fn(Role, &'a str, &'a [Rc<Frame>]) -> M,
) -> Vec<M> {
    let mut messages: Vec<&Message> = messages.into_iter().collect();
    let last = messages.pop_if(|m| m.role == Role::User);
    let mut out: Vec<M> = messages.iter().map(|m| write(m.role, &m.content, &[])).collect();
    if last.is_some() || !images.is_empty() {
        out.push(write(Role::User, last.map_or("", |m| &m.content), images));
    }
    out
}

/// Messages as text, each under its role, for a program that takes one user
/// message at a time and keeps nothing between requests.
pub fn transcript<'a>(messages: impl IntoIterator<Item = &'a Message>) -> String {
    joined(
        messages
            .into_iter()
            .map(|m| format!("[{}]\n{}", m.role.as_str(), m.content)),
    )
}

fn joined(parts: impl Iterator<Item = impl AsRef<str>>) -> String {
    let mut out = String::new();
    for part in parts.filter(|p| !p.as_ref().is_empty()) {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(part.as_ref());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::frame;
    use Role::*;

    #[test]
    fn images_go_into_the_last_message_of_the_user() {
        let images = [frame(1, 1), frame(1, 1)];
        let written = |roles: &[(Role, &str)], images: &[Rc<Frame>]| {
            let messages: Vec<Message> = roles.iter().map(|(r, t)| Message::new(*r, *t)).collect();
            with_images(&messages, images, |role, text, images| {
                format!("{} {text} {}", role.as_str(), images.len())
            })
        };
        assert_eq!(written(&[(User, "a"), (User, "b")], &images), ["user a 0", "user b 2"]);
        assert_eq!(
            written(&[(User, "a"), (Assistant, "b")], &images),
            ["user a 0", "assistant b 0", "user  2"]
        );
        assert_eq!(written(&[], &images), ["user  2"]);
        assert_eq!(
            written(&[(User, "a"), (Assistant, "b")], &[]),
            ["user a 0", "assistant b 0"]
        );
    }
}
