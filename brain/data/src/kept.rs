//! What the record may keep of a line of the model, and of what came of it.
//! Where it acted and on what stays. What it typed, and all else in it that is
//! text and no name, is only counted: it can be a password.

use std::cmp::Reverse;
use std::sync::LazyLock;

use freefall_kernel::redact::{names_a_secret, redact};
use freefall_lines::keys::{Key, combo, is_modifier, joined, unside};
use freefall_lines::links::is_link;
use freefall_lines::{drawing, is_verb, quote, said, verb_of};
use freefall_planner::without_tabs;
use freefall_text::pattern::{Flags, Pattern, group};
use freefall_text::text::{len, prefix, squash, strip};

/// They say where they do something or to what, by its place or its name.
const NAMING: [&str; 15] = [
    "cancel", "click", "copy", "double", "drag", "focus", "inspect", "move", "open", "scroll", "show", "stop", "tab",
    "tasks", "wait",
];
/// Besides those of [`freefall_lines`], in a conversation.
const SPOKEN: [&str; 3] = ["delegate", "learn", "unlearn"];
/// In characters. A longer name is a text.
const MAX_NAME: usize = 60;
const MAX_LINE: usize = 120;
const MAX_WHY: usize = 400;
/// Of what they said, in characters.
pub const MAX_SAID: usize = 1000;

static LINE: LazyLock<Pattern> = LazyLock::new(|| through_lines(r"[^A-Za-z_]*[A-Za-z_]*(.*)"));
/// An element by its number, before the text for it.
static ELEMENT: LazyLock<Pattern> = LazyLock::new(|| Pattern::plain(r"^#\d+[\s:]*"));
/// Text in quotes. One that was cut off takes the rest with it. The mark in
/// "doesn't" is none.
static QUOTED: LazyLock<Pattern> =
    LazyLock::new(|| through_lines(r#""(?:\\.|[^"\\])*\\?(?:"|$)|“[^”]*(?:”|$)|(?<![\w])'(?:\\.|[^'\\])*'(?![\w])"#));

fn through_lines(pattern: &str) -> Pattern {
    let flags = Flags {
        dotall: true,
        ..Flags::default()
    };
    Pattern::new(pattern, flags)
}

enum Line {
    /// As it was written, but for names that are none.
    Names(String),
    /// Something over the screen, which changes nothing there.
    Draws(String),
    Says {
        verb: String,
        text: String,
    },
}

/// The line, as it may be kept.
pub(crate) fn line(written: &str) -> String {
    let kept = match read(written) {
        Line::Names(line) => redact(&squash(&line)),
        Line::Draws(verb) => verb,
        Line::Says { verb, text } => format!("{verb} {}", letters(&text)),
    };
    prefix(strip(&kept), MAX_LINE).to_owned()
}

/// Why the line did not run. An error often repeats what is wrong in it.
pub(crate) fn how(written: &str, how: &str) -> String {
    let how = &*without_tabs(how);
    let how = match read(written) {
        Line::Says { text, .. } => {
            let count = letters(&text);
            // Two letters are in every other word.
            let is_text = len(&text) > 2;
            let how = if is_text {
                how.replace(&text, &count)
            } else {
                how.to_owned()
            };
            QUOTED.replace(&how, |found| match bare(group(found, 0)) {
                quoted if quoted == count => count.clone(),
                quoted => letters(quoted),
            })
        }
        _ => names(how),
    };
    prefix(&redact(&squash(&how)), MAX_WHY).to_owned()
}

/// What the line acted on, as its app calls it.
pub(crate) fn on(name: &str) -> String {
    prefix(&redact(&squash(&names(name))), MAX_LINE).to_owned()
}

/// Why the whole order ended so. What the user said themselves is no secret.
pub(crate) fn why(why: &str, words: &str) -> String {
    let why = QUOTED.replace(&without_tabs(why), |found| {
        let text = group(found, 0);
        if words.contains(bare(text)) {
            text.to_owned()
        } else {
            letters(bare(text))
        }
    });
    prefix(&redact(&squash(&why)), MAX_WHY).to_owned()
}

/// Who names a password may say it as well.
pub(crate) fn words(said: &str) -> String {
    let said = strip(said);
    if names_a_secret(said) {
        return letters(said);
    }
    prefix(&redact(said), MAX_SAID).to_owned()
}

/// What to write in place of words that hold a password. They may be counted
/// already.
pub fn counted(words: &str) -> String {
    if is_count(words) { words.into() } else { letters(words) }
}

fn letters(text: &str) -> String {
    match len(text) {
        1 => "(1 letter)".into(),
        n => format!("({n} letters)"),
    }
}

/// Without the texts of these lines, which who says why something failed may
/// repeat. Two letters are in every other word.
pub fn without_texts(why: &str, lines: &[String]) -> String {
    let text = |line: &String| match read(line) {
        Line::Says { text, .. } if len(&text) > 2 => Some(text),
        _ => None,
    };
    let mut texts: Vec<String> = lines.iter().filter_map(text).collect();
    texts.sort_by_key(|text| Reverse(len(text)));
    let counted = |why: String, text: &String| why.replace(text, &letters(text));
    texts.iter().fold(why.into(), counted)
}

/// They stand in place of words.
pub(crate) fn is_count(text: &str) -> bool {
    text.starts_with('(') && (text.ends_with(" letters)") || text == letters("a"))
}

fn read(line: &str) -> Line {
    let line = strip(line).replace(['“', '”', '„'], "\"");
    let verb = verb_of(&line).unwrap_or_default();
    let rest = LINE.at_start(&line).map(|found| strip(group(&found, 1)).to_owned());
    let rest = rest.unwrap_or_default();
    match verb.as_str() {
        "point" => Line::Draws(verb),
        _ if drawing::draws(&verb) => Line::Draws(verb),
        "press" | "hold" | "release" => keys(verb, &rest),
        "open" => Line::Names(format!("open {}", opened(&text(&rest)))),
        name if NAMING.contains(&name) => Line::Names(names(&line)),
        name if SPOKEN.contains(&name) || is_verb(name) => Line::Says {
            text: text(&rest),
            verb,
        },
        _ => Line::Says {
            text: line,
            verb: String::new(),
        },
    }
}

/// Signs that are pressed one by one can be a password as well.
fn keys(verb: String, rest: &str) -> Line {
    let first = rest.split_whitespace().next().unwrap_or_default();
    if matches!(first, "mouse" | "all") || first.starts_with(['#', '@']) {
        return Line::Names(names(&format!("{verb} {rest}")));
    }
    let is_sign = |key: &Key| len(key) == 1;
    let is_shortcut = |key: &Key| is_modifier(key) && unside(key) != "shift";
    match combo(if rest.contains('+') { rest } else { first }, false) {
        Some(keys) if keys.iter().any(is_shortcut) || !keys.iter().any(is_sign) => {
            Line::Names(format!("{verb} {}", joined(&keys)))
        }
        _ => Line::Says {
            verb,
            text: rest.into(),
        },
    }
}

/// What is asked for in a link, and where in the page, can have a key in it.
fn opened(name: &str) -> String {
    match name.find(['?', '#']).filter(|_| is_link(name)) {
        Some(at) => quote(&format!("{}…", &name[..at])),
        None => quote(name),
    }
}

/// What stands after the verb, without its quotes.
fn text(rest: &str) -> String {
    let rest = rest
        .strip_prefix('(')
        .map_or(rest, |call| call.trim_end_matches([')', ';']));
    let rest = ELEMENT.replace(rest, |_| String::new());
    // One without an end is all text.
    said(&rest).unwrap_or_else(|_| bare(&rest).to_owned())
}

/// The names in it stay. On a pad for a PIN every key has a name of one letter.
fn names(text: &str) -> String {
    QUOTED.replace(text, |found| {
        let name = group(found, 0);
        match len(bare(name)) {
            2..=MAX_NAME => name.to_owned(),
            _ => letters(bare(name)),
        }
    })
}

fn bare(quoted: &str) -> &str {
    let text = quoted.strip_prefix(['"', '“', '\'']).unwrap_or(quoted);
    text.strip_suffix(['"', '”', '\'']).unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_line_does_stays_and_what_it_types_is_counted() {
        for (written, kept) in [
            ("click 640 212", "click 640 212"),
            ("- `click 640 212 right`", "- `click 640 212 right`"),
            ("click @\"Send message\"", "click @\"Send message\""),
            ("press #12", "press #12"),
            ("press @\"Send\"", "press @\"Send\""),
            ("press cmd+shift+t", "press cmd+shift+t"),
            ("hotkey ctrl + c", "press control+c"),
            ("press enter and then more", "press return"),
            ("hold mouse right", "hold mouse right"),
            ("release all", "release all"),
            ("scroll 640 212 down 3", "scroll 640 212 down 3"),
            ("open Safari", "open \"Safari\""),
            ("open \"the Music folder\"", "open \"the Music folder\""),
            ("tab \"Inbox\"", "tab \"Inbox\""),
            ("cancel any", "cancel any"),
            ("wait 800", "wait 800"),
            ("tasks", "tasks"),
            ("type \"hunter2\"", "type (7 letters)"),
            ("Type “hunter2”", "type (7 letters)"),
            ("write hunter2", "type (7 letters)"),
            ("type(\"hunter2\")", "type (7 letters)"),
            ("type #3 \"hunter2\"", "type (7 letters)"),
            ("type #3: \"say \\\"hé\\\" now\"", "type (12 letters)"),
            ("type \"hunter2", "type (7 letters)"),
            ("type \"one\\ntwo\"", "type (7 letters)"),
            ("say \"It is on the way\"", "say (16 letters)"),
            ("done \"Sent to Ada\"", "done (11 letters)"),
            ("task \"buy milk\"", "task (8 letters)"),
            ("delegate \"tidy up\"", "delegate (7 letters)"),
            ("learn \"Ada Byron\"", "learn (9 letters)"),
            ("answer \"The code is 4711\"", "answer"),
            ("box #3 \"The code is 4711\"", "box"),
            ("point 1 2 \"The code is 4711\"", "point"),
            ("hunter2", "(7 letters)"),
            ("Password hunter2", "(16 letters)"),
        ] {
            assert_eq!(line(written), kept, "{written}");
        }
    }

    /// A password can come letter by letter, too, or in a link.
    #[test]
    fn what_can_be_a_secret_is_no_name() {
        for (written, kept) in [
            ("press 4", "press (1 letter)"),
            ("press \"4\"", "press (3 letters)"),
            ("hold shift+a", "hold (7 letters)"),
            ("press 4711", "press (4 letters)"),
            ("click @\"7\"", "click @(1 letter)"),
            (
                "open \"https://example.com/page?token=hunter2#hunter2\"",
                "open \"https://example.com/page…\"",
            ),
            (
                "open mailto:ada@example.com?body=hunter2",
                "open \"mailto:ada@example.com…\"",
            ),
            (
                "open \"https://ada:hunter2@example.com/\"",
                "open \"https://[redacted]@example.com/\"",
            ),
        ] {
            assert_eq!(line(written), kept, "{written}");
            assert!(!line(written).contains("hunter2"));
        }
        let text = format!("click @\"{}\"", "a".repeat(61));
        assert_eq!(line(&text), "click @(61 letters)");
        assert_eq!(line(&format!("open \"{}\"", "a".repeat(300))).len(), MAX_LINE);
        assert_eq!(on("button \"7\""), "button (1 letter)");
        assert_eq!(on("textarea \"Message\""), "textarea \"Message\"");
    }

    #[test]
    fn an_error_keeps_its_names_and_none_of_what_was_typed() {
        const TYPES: &str = "type \"hunter2 \\\"is\\\" it\"";
        for (written, said, kept) in [
            (TYPES, "error: no_echo", "error: no_echo"),
            (
                TYPES,
                "error: bad line \"type \\\"hunter2 \\\\\\\"is\\\\\\\" it\\\"\": no end",
                "error: bad line (30 letters): no end",
            ),
            (
                TYPES,
                "error: cannot type hunter2 \"is\" it here",
                "error: cannot type (15 letters) here",
            ),
            ("press hunter2", "unknown key 'hunter2'", "unknown key (7 letters)"),
            (
                "click @\"Send\"",
                "could not find \"Send\" on screen",
                "could not find \"Send\" on screen",
            ),
            (
                "press return",
                "denied: the focused element is textarea \"Message\", where Return may send",
                "denied: the focused element is textarea \"Message\", where Return may send",
            ),
            (
                "click 1 2",
                "the app doesn't say, or it isn't there",
                "the app doesn't say, or it isn't there",
            ),
            ("click 1 2", "error: it says \"half a", "error: it says \"half a"),
            (
                "tab \"Ana\"",
                "error: no_tab: Mail: \"The divorce (2)\"; Chat: \"Bob\"",
                "error: no_tab",
            ),
        ] {
            assert_eq!(how(written, said), kept, "{written}");
        }
        assert_eq!(how("click 1 2", &"a".repeat(500)).len(), MAX_WHY);
    }

    #[test]
    fn of_why_an_order_ended_only_their_own_words_stay() {
        let said = "abre el calendario";
        assert_eq!(
            why("“abre el calendario” did not run: no app by that name", said),
            "“abre el calendario” did not run: no app by that name"
        );
        assert_eq!(why("It says “hunter2”  now", said), "It says (7 letters) now");
        assert_eq!(why("no_tab: Mail: \"The divorce\"", said), "no_tab");
        let lines = ["type \"hunter2\"", "type \"hunter2 it is\"", "press a", "say \"no\""].map(String::from);
        assert_eq!(
            without_texts("Neither hunter2 nor hunter2 it is went in, no.", &lines),
            "Neither (7 letters) nor (13 letters) went in, no."
        );
    }

    #[test]
    fn their_words_stay_as_they_were_understood() {
        assert_eq!(words(" Escribe \"hola\", y mándalo. "), "Escribe \"hola\", y mándalo.");
        assert_eq!(len(&words(&"é".repeat(2000))), MAX_SAID);
        assert!(is_count(&letters("a")) && is_count(&letters("hunter2")) && !is_count("(two letters"));
        assert_eq!(
            words("https://a.example/?key=abcdefgh12"),
            "https://a.example/?key=[redacted]"
        );
    }

    #[test]
    fn what_they_say_about_a_password_is_only_counted() {
        for (said, kept) in [
            (" my password is hunter2 ", "(22 letters)"),
            ("Usa hunter2 como contraseña", "(27 letters)"),
            ("The mat is on the key", "The mat is on the key"),
        ] {
            assert_eq!(words(said), kept);
        }
    }
}
