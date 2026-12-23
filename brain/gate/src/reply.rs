//! What the user says to a line that waits for them.

use crate::asked_for::{is_no, is_thanks, lets_go, only_refuses};

/// A line that waits for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub name: String,
    /// It runs in a moment, unless they say something else than yes.
    pub by_itself: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Yes,
    No,
    /// Neither of them, but this.
    Else(String),
    /// Nothing, for as long as anybody waits.
    Nothing,
}

impl From<bool> for Reply {
    fn from(yes: bool) -> Reply {
        if yes { Reply::Yes } else { Reply::No }
    }
}

/// All that they said leaves what waits for them as it is, or lets it go.
pub fn stops_nothing(words: &str) -> bool {
    lets_go(words) || is_thanks(words)
}

/// All that they said is a yes, a no or thanks: it is for whoever is at work, and
/// no request of its own.
pub fn is_an_answer(words: &str) -> bool {
    stops_nothing(words) || is_no(words) || only_refuses(words)
}

impl Question {
    /// What their words are to it. `None`: nothing, and it still waits. There
    /// are none when they only made a noise. `seen`: the line that waited when
    /// they began to talk. A yes to another one is none to this, and all the
    /// rest is still no yes.
    pub fn reply(&self, words: &str, seen: Option<&Question>) -> Option<Reply> {
        if words.is_empty() || is_thanks(words) {
            None
        } else if lets_go(words) {
            (seen == Some(self)).then_some(Reply::Yes)
        } else if is_no(words) {
            Some(Reply::No)
        } else {
            self.by_itself.then(|| Reply::Else(words.to_owned()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_asks_for_nothing_else() {
        for words in [
            "sí",
            "vale, gracias",
            "sigue",
            "no",
            "espera un momento",
            "no lo envíes todavía",
            "pero no cierres nada",
            "no borres nada y no cierres nada",
            "no hagas nada",
            "don't send it yet",
        ] {
            assert!(is_an_answer(words), "{words}");
        }
        for words in [
            "",
            "abre el correo",
            "no cierres nada y abre el correo",
            "envíalo sin cerrar nada",
            "no, a Ana",
            "espera, guarda antes",
            "no encuentro el correo",
            "borra el último correo",
            "quita el wifi",
            "turn the wifi off",
            "stop the music",
        ] {
            assert!(!is_an_answer(words), "{words}");
        }
    }

    #[test]
    fn what_goes_by_itself_stops_at_anything_but_a_yes() {
        let named = |name: &str, by_itself| Question {
            name: name.into(),
            by_itself,
        };
        let reply = |by_itself, words: &str| {
            let question = named("ask_2", by_itself);
            question.reply(words, Some(&question))
        };
        let other = |words: &str| Some(Reply::Else(words.into()));
        for (words, waits, goes) in [
            ("sí", Some(Reply::Yes), Some(Reply::Yes)),
            ("vale, envíalo", Some(Reply::Yes), Some(Reply::Yes)),
            ("Sigue.", Some(Reply::Yes), Some(Reply::Yes)),
            ("genial, continúa", Some(Reply::Yes), Some(Reply::Yes)),
            ("go on", Some(Reply::Yes), Some(Reply::Yes)),
            ("OK, thanks!", Some(Reply::Yes), Some(Reply::Yes)),
            ("muchas gracias", None, None),
            ("Genial.", None, None),
            ("no, gracias", Some(Reply::No), Some(Reply::No)),
            ("sigue bajando", None, other("sigue bajando")),
            ("genial, pero a Marta", None, other("genial, pero a Marta")),
            ("no", Some(Reply::No), Some(Reply::No)),
            ("espera", Some(Reply::No), Some(Reply::No)),
            ("espera, guarda antes", None, other("espera, guarda antes")),
            ("no, a Ana", None, other("no, a Ana")),
            ("how much is it?", None, other("how much is it?")),
            ("", None, None),
        ] {
            assert_eq!(reply(false, words), waits, "{words}");
            assert_eq!(reply(true, words), goes, "{words}");
        }
        // They began before it was there.
        for by_itself in [true, false] {
            let question = named("ask_2", by_itself);
            for seen in [None, Some(&named("ask_1", by_itself))] {
                assert_eq!(question.reply("sí", seen), None);
                assert_eq!(question.reply("no", seen), Some(Reply::No));
            }
        }
    }
}
