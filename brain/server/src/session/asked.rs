//! What the user asked for. The safety gate has to know it: what they said to
//! send is sent, and a click on something without a name is harmless or not by
//! what it is for.

use std::cell::RefCell;
use std::rc::Rc;

use freefall_gate::{AskedFor, Reply, reader, refers_back};
use freefall_lines::Element;
use freefall_live::names_it;
use freefall_text::text::{len, suffix};

/// Of what the user said, in characters. They see the end of it.
pub const MAX_WORDS: usize = 400;

/// What some lines are for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cause {
    /// In anybody's words.
    pub task: String,
    /// By the user, in theirs.
    pub asked: AskedFor,
    /// They are about nothing that is on the screen: they run also while the
    /// app keeps it back, or is late with it.
    pub blind: bool,
}

impl Cause {
    /// The user's request, word for word.
    pub fn request(words: String) -> Cause {
        Cause {
            asked: AskedFor::in_words(&words),
            task: words,
            ..Cause::default()
        }
    }

    /// Their words are the line.
    pub fn this_line() -> Cause {
        Cause {
            asked: AskedFor::this_line(),
            ..Cause::default()
        }
    }

    /// Their words are a text, and that it is to be sent.
    pub fn this_message() -> Cause {
        Cause {
            asked: AskedFor::this_message(),
            ..Cause::default()
        }
    }

    /// Their words are a text, and they did not say to send it.
    pub fn this_text() -> Cause {
        Cause {
            asked: AskedFor::this_text(),
            ..Cause::default()
        }
    }
}

struct Said {
    words: String,
    complete: bool,
    /// It is about what was said before it.
    goes_on: bool,
    /// What the model had told them by then.
    to: String,
}

#[derive(Default)]
pub struct Asked {
    /// Of one request, with what they said about it since.
    once: Option<RefCell<Cause>>,
    /// In a conversation: each time the user spoke, the last time last.
    said: RefCell<Vec<Said>>,
    /// What the model said last.
    told: RefCell<String>,
    /// The line that was announced last, and they let it go. Until something runs,
    /// or they say something.
    let_go: RefCell<Option<String>>,
    /// What the model wrote for their last request, line by line.
    wrote: RefCell<String>,
    /// Who gets the messages that are written where the model is, as far as
    /// anybody knows.
    reader: RefCell<Option<String>>,
}

impl Asked {
    pub fn once(cause: Cause) -> Rc<Asked> {
        Rc::new(Asked {
            once: Some(cause.into()),
            ..Asked::default()
        })
    }

    /// What they said to a line of it that waited for them. Unless it was a
    /// yes, nothing goes by itself until they ask for it again.
    pub fn answered(&self, reply: &Reply) {
        let words = match reply {
            Reply::Yes | Reply::Nothing => return,
            Reply::No => "not yet",
            Reply::Else(words) => &format!("not yet\n{words}"),
        };
        match &self.once {
            Some(cause) => cause.borrow_mut().asked.hears(words),
            None => self.hear(words, true, true),
        }
    }

    /// The model says this. What they say next may be the answer.
    pub fn told(&self, words: &str) {
        self.told.replace(words.into());
    }

    /// The model writes this line.
    pub fn writes(&self, line: &str) {
        let mut wrote = self.wrote.borrow_mut();
        wrote.push_str(line);
        wrote.push('\n');
    }

    /// The model sees the screen now, and this has the keys there.
    pub fn sees(&self, keys: Option<&Element>) {
        if let Some(who) = keys.and_then(reader) {
            self.reader.replace(Some(who.into()));
        }
    }

    /// Whether the model may write to them. It was at their chat already, or the
    /// user or one of its lines named them. If not, it hears who that is, and may
    /// once it has looked.
    pub fn knows(&self, who: &str) -> bool {
        let before = self.reader.replace(Some(who.into()));
        // One request begins where the user is.
        let was_there = before.map_or(self.once.is_some(), |before| before == who);
        was_there || names_it(&self.cause().task, who) || names_it(&self.wrote.borrow(), who)
    }

    /// They were told that this line runs now, and did not stop it.
    pub fn lets_go(&self, line: String) {
        self.let_go.replace(Some(line));
    }

    /// They have just let that go, and it did not run: its place had changed. Only
    /// the next one that has to be announced can be that.
    pub fn has_let_go(&self, line: &str) -> bool {
        self.let_go.take().is_some_and(|let_go| let_go == line)
    }

    /// A line did what it says.
    pub fn ran(&self) {
        self.let_go.take();
    }

    /// They said this while one request is carried out, and to somebody else.
    pub fn overhear(&self, words: &str) {
        self.let_go.take();
        if let Some(cause) = &self.once {
            cause.borrow_mut().asked.overhears(words);
        }
    }

    pub fn hear(&self, words: &str, complete: bool, goes_on: bool) {
        self.let_go.take();
        if complete && !goes_on {
            self.wrote.take();
        }
        let mut said = self.said.borrow_mut();
        said.pop_if(|last| !last.complete);
        said.push(Said {
            words: words.into(),
            complete,
            goes_on: goes_on || refers_back(words),
            to: self.told.borrow().clone(),
        });
        let too_old = said.iter().rev().scan(0, |length, said| {
            *length += len(&said.words);
            (*length <= MAX_WORDS).then_some(())
        });
        // The last one stays, however long it is.
        let kept = too_old.count().max(1);
        let old = said.len() - kept;
        said.drain(..old);
    }

    pub fn cause(&self) -> Cause {
        if let Some(cause) = &self.once {
            return cause.borrow().clone();
        }
        let said = self.said.borrow();
        let lines = |said: &[Said]| {
            said.iter()
                .map(|said| said.words.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        };
        let begins = said.iter().rposition(|said| !said.goes_on).unwrap_or(0);
        let told = said.last().map_or("", |said| &said.to);
        Cause {
            task: end(&lines(&said)).trim().into(),
            asked: AskedFor::in_words(&lines(&said[begins..]))
                .to(told)
                .in_the_tongue_of(&lines(&said)),
            ..Cause::default()
        }
    }
}

/// The last of it, when it is long.
pub fn end(words: &str) -> &str {
    suffix(words, len(words).saturating_sub(MAX_WORDS))
}

#[cfg(test)]
mod tests {
    use freefall_lines::testing::element;

    use super::*;

    #[test]
    fn knows_what_was_said_and_what_is_being_said() {
        let asked = Asked::default();
        assert_eq!(asked.cause(), Cause::request(String::new()));
        asked.hear("write to", false, false);
        assert_eq!(asked.cause().task, "write to");
        asked.hear("write to Ana", true, false);
        asked.hear("and", false, false);
        asked.hear("and send it", false, false);
        assert_eq!(asked.cause().task, "write to Ana\nand send it");
        asked.hear("and send it", true, false);
        assert_eq!(asked.cause().task, "write to Ana\nand send it", "once");
    }

    #[test]
    fn a_new_request_asks_for_nothing_of_the_one_before() {
        let asks_for = |said: &[(&str, bool)], request: &str| {
            let asked = Asked::default();
            for (words, goes_on) in said {
                asked.hear(words, true, *goes_on);
            }
            assert_eq!(asked.cause().asked, AskedFor::in_words(request), "{said:?}");
        };
        asks_for(
            &[("send it to Ana", false), ("open the calendar", false)],
            "open the calendar",
        );
        // It was still under way, or the model asked something.
        asks_for(
            &[("send it to Ana", false), ("the one from work", true)],
            "send it to Ana",
        );
        asks_for(&[("send it to Ana", false), ("no, wait", true)], "no, wait");
        // The words say so themselves.
        asks_for(
            &[("mándaselo a Ana", false), ("y a Juan también", false)],
            "mándaselo a Ana",
        );
        asks_for(
            &[("borra la nota", false), ("abre el correo", false), ("otra vez", false)],
            "abre el correo",
        );
    }

    #[test]
    fn a_model_writes_to_whom_it_sees_or_somebody_names() {
        let field = |name: &str| element("AXTextArea", name);
        for (seen, said, wrote, who, knows) in [
            ("Type a message to Ana", "", "", "Ana", true),
            ("Type a message to Ana", "tell her at six", "press cmd+a", "Bob", false),
            ("Type a message to Ana", "tell Bob", "", "Bob Ruiz", true),
            ("Type a message to Ana", "tell my mum", "type \"Mum\"", "Mum", true),
            // Nobody knows where it was.
            ("Search", "answer the first one", "click 200 90", "Bob", false),
            ("Search", "answer Bob", "click 200 90", "Bob", true),
        ] {
            let asked = Asked::default();
            asked.sees(Some(&field(seen)));
            asked.hear(said, true, false);
            asked.writes(wrote);
            // What has the keys now takes no message, or nobody can say.
            asked.sees(Some(&field("Search")));
            asked.sees(None);
            assert_eq!(asked.knows(who), knows, "{who} after {seen}, {said:?}, {wrote:?}");
            assert!(asked.knows(who), "it looks before it writes again");
        }
        // They are at that chat, and send what is written there.
        assert!(Asked::once(Cause::request("send it".into())).knows("Bob"));
    }

    #[test]
    fn forgets_what_was_said_long_ago_and_nothing_of_a_request_in_writing() {
        let asked = Asked::default();
        asked.hear("send it", true, false);
        asked.hear(&"é".repeat(MAX_WORDS), true, true);
        assert_eq!(asked.cause(), Cause::request("é".repeat(MAX_WORDS)));
        asked.hear(&"a".repeat(2 * MAX_WORDS), true, true);
        assert_eq!(asked.cause().task, "a".repeat(MAX_WORDS));
        let task = Cause::request("send it ".repeat(100));
        assert_eq!(Asked::once(task.clone()).cause(), task);
    }
}
