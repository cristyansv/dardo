//! Patterns that read characters as this crate does, on `fancy-regex`.
//!
//! They are written as for `regex` and `fancy-regex`, except that:
//!
//! - `\w`, `\s` and `\d` are the classes of `tables`: `\s` also takes the
//!   separators U+001C to U+001F, `\w` takes no combining mark, and ignoring
//!   case adds nothing to them. `\b` stands between a `\w` and what is none.
//! - Ignoring case, `i` and `[a-z]` also match `İ` and `ı`.
//! - `$` also matches before a line feed that ends the text, unless
//!   `multiline` is on. `\Z` is the very end.
//! - `[`, `&` and `~` inside a class are plain characters, and `verbose`
//!   leaves the spaces there alone.
//!
//! What would mean something else here (`\W`, `\S`, `\D`, `\B`, a back
//! reference, a named group) panics when the pattern is compiled, so the first
//! test that uses it fails.

use std::iter::Peekable;
use std::str::Chars;

use fancy_regex::{Captures, Regex, RegexBuilder};

use crate::tables::{DIGIT, SPACE, WORD};

/// Steps of one search before it gives up. The default, a million, is too few
/// for the gate's patterns on the longest text a line may type.
const BACKTRACK_LIMIT: usize = 50_000_000;

/// `i` in any case.
const ANY_I: &str = "(?-i:[iI\u{130}\u{131}])";
/// What `[a-z]` leaves out when it ignores case.
const DOTTED_AND_DOTLESS_I: &str = "\u{130}\u{131}";

#[derive(Debug, Clone, Copy, Default)]
pub struct Flags {
    pub ignore_case: bool,
    /// `^` and `$` match at every line.
    pub multiline: bool,
    /// White space and `#` comments in the pattern mean nothing.
    pub verbose: bool,
    /// `.` matches a line feed too.
    pub dotall: bool,
}

/// A compiled pattern. A search that gives up finds nothing: what is not
/// recognized as a line never runs.
pub struct Pattern {
    anywhere: Regex,
    at_start: Regex,
    whole: Regex,
}

impl Pattern {
    /// `pattern` is a constant of the caller: one that does not compile panics.
    pub fn new(pattern: &str, flags: Flags) -> Pattern {
        Pattern {
            anywhere: compile(pattern, flags),
            at_start: compile(&format!(r"\A(?:{pattern})"), flags),
            whole: compile(&format!(r"\A(?:{pattern})\Z"), flags),
        }
    }

    /// Without flags.
    pub fn plain(pattern: &str) -> Pattern {
        Pattern::new(pattern, Flags::default())
    }

    /// Whether any part of the text matches.
    pub fn is_in(&self, text: &str) -> bool {
        self.anywhere.is_match(text).unwrap_or(false)
    }

    /// The match that begins where the text does.
    pub fn at_start<'t>(&self, text: &'t str) -> Option<Captures<'t, str>> {
        self.at_start.captures(text).ok().flatten()
    }

    /// The match of the whole text.
    pub fn whole<'t>(&self, text: &'t str) -> Option<Captures<'t, str>> {
        self.whole.captures(text).ok().flatten()
    }

    pub fn is_whole(&self, text: &str) -> bool {
        self.whole.is_match(text).unwrap_or(false)
    }

    /// The text with something else in place of every match.
    pub fn replace(&self, text: &str, mut with: impl FnMut(&Captures<'_, str>) -> String) -> String {
        let mut out = String::with_capacity(text.len());
        let mut from = 0;
        for found in self.anywhere.captures_iter(text).map_while(Result::ok) {
            let whole = found.get(0).expect("group 0 is the match itself");
            out.push_str(&text[from..whole.start()]);
            out.push_str(&with(&found));
            from = whole.end();
        }
        out.push_str(&text[from..]);
        out
    }

    /// What stands between the matches.
    pub fn split<'t>(&self, text: &'t str) -> Vec<&'t str> {
        let mut parts = vec![];
        let mut from = 0;
        for found in self.anywhere.find_iter(text).map_while(Result::ok) {
            parts.push(&text[from..found.start()]);
            from = found.end();
        }
        parts.push(&text[from..]);
        parts
    }
}

/// The text of a group, or "" when it took no part in the match.
pub fn group<'t>(found: &Captures<'t, str>, i: usize) -> &'t str {
    found.get(i).map_or("", |m| m.as_str())
}

/// For who has to know that a search gave up. Panics as [`Pattern::new`] does.
pub fn compile(pattern: &str, flags: Flags) -> Regex {
    RegexBuilder::new(&translate(pattern, flags))
        .backtrack_limit(BACKTRACK_LIMIT)
        .build()
        .unwrap_or_else(|e| panic!("pattern {pattern:?}: {e}"))
}

/// The pattern as `regex` and `fancy-regex` have to read it, with its flags.
pub fn translate(pattern: &str, flags: Flags) -> String {
    let named = [(flags.ignore_case, 'i'), (flags.multiline, 'm'), (flags.dotall, 's')];
    let set: String = named.iter().filter(|(on, _)| *on).map(|(_, name)| name).collect();
    let mut out = if set.is_empty() { set } else { format!("(?{set})") };
    let mut rest = pattern.chars().peekable();
    while let Some(c) = rest.next() {
        match c {
            ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c' if flags.verbose => {}
            '#' if flags.verbose => while rest.next_if(|&c| c != '\n').is_some() {},
            '\\' => out.push_str(&escape(rest.next())),
            '[' => out.push_str(&class(&mut rest, flags.ignore_case)),
            '(' if rest.next_if_eq(&'?').is_some() => out.push_str(&open_group(&mut rest)),
            '$' if !flags.multiline => out.push_str(r"(?=\n?\z)"),
            'i' | 'I' if flags.ignore_case => out.push_str(ANY_I),
            _ => out.push(c),
        }
    }
    out
}

/// What a backslash and `c` mean outside a class.
fn escape(c: Option<char>) -> String {
    let word = || format!("(?-i:[{WORD}])");
    match c {
        Some('w') => word(),
        Some('s') => format!("(?-i:[{SPACE}])"),
        Some('d') => format!("(?-i:[{DIGIT}])"),
        Some('b') => format!("(?:(?<={w})(?!{w})|(?<!{w})(?={w}))", w = word()),
        Some('Z') => r"\z".into(),
        Some(c) if !"DWSBgN0123456789".contains(c) => format!(r"\{c}"),
        _ => panic!(r"no pattern here can use \{c:?}"),
    }
}

/// The start of a group, after its `(?`.
fn open_group(rest: &mut Peekable<Chars>) -> String {
    let behind = if rest.next_if_eq(&'<').is_some() { "<" } else { "" };
    match rest.next() {
        Some(c @ ('!' | '=')) => format!("(?{behind}{c}"),
        Some(':') if behind.is_empty() => "(?:".into(),
        c => panic!("no pattern here can use the group (?{behind}{c:?}"),
    }
}

/// A class, after its `[`.
fn class(rest: &mut Peekable<Chars>, ignore_case: bool) -> String {
    let negated = if rest.next_if_eq(&'^').is_some() { "^" } else { "" };
    let mut body = String::new();
    // The characters it names itself, apart from its `\w`, `\s` and `\d`.
    let mut spelled = String::new();
    let mut has_set = false;
    if rest.next_if_eq(&']').is_some() {
        body.push_str(r"\]");
    }
    loop {
        let c = rest.next().expect("a class ends in ]");
        let set = match c {
            ']' => break,
            '\\' => match rest.next() {
                Some('w') => WORD,
                Some('s') => SPACE,
                Some('d') => DIGIT,
                Some(c) if !"DWSb".contains(c) => {
                    body.extend(['\\', c]);
                    continue;
                }
                c => panic!(r"no class here can use \{c:?}"),
            },
            _ => {
                // `regex` reads a class inside a class, and `&&` and `~~`
                // between two of them.
                if matches!(c, '[' | '&' | '~') {
                    body.push('\\');
                }
                body.push(c);
                spelled.push(c);
                continue;
            }
        };
        body.push_str(set);
        has_set = true;
    }
    if ignore_case && spelled.contains("a-z") {
        // In front: after a `-` that ends the class they would make a range.
        body.insert_str(0, DOTTED_AND_DOTLESS_I);
    }
    let class = format!("[{negated}{body}]");
    if !has_set {
        return class;
    }
    assert!(
        !spelled.contains(|c: char| c.is_ascii_alphabetic()),
        "a letter beside \\w, \\s or \\d would not ignore case: {spelled:?}"
    );
    format!("(?-i:{class})")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{every_character, recorded};

    const IGNORE_CASE: Flags = Flags {
        ignore_case: true,
        multiline: false,
        verbose: false,
        dotall: false,
    };

    fn matched(pattern: &Pattern, text: &str) -> String {
        let mut all = String::new();
        pattern.replace(text, |found| {
            all.push_str(group(found, 0));
            String::new()
        });
        all
    }

    #[test]
    fn a_class_holds_the_recorded_characters() {
        for (class, name) in [(r"\w", "word"), (r"\s", "space")] {
            let got = matched(&Pattern::plain(class), &every_character());
            assert!(got == recorded(&["classes", name]), "{class}");
        }
        assert!(Pattern::plain(r"-?\d+").is_whole("-٣٤"));
    }

    #[test]
    fn a_letter_matches_its_recorded_other_cases() {
        for letter in ('a'..='z').map(String::from).chain(["[a-z]".into()]) {
            let got = matched(&Pattern::new(&letter, IGNORE_CASE), &every_character());
            assert_eq!(got, recorded(&["fold", &letter]), "{letter}");
        }
    }

    #[test]
    fn a_hyphen_at_the_end_of_a_class_stays_a_hyphen() {
        for (class, yes, no) in [
            (
                "[a-z-]",
                ["-", "a", "Z", "\u{130}", "\u{131}", "\u{212a}"],
                ["/", ".", "0", "~", "@", "\u{ad}"],
            ),
            (
                r"[\w./-]",
                ["-", "/", ".", "_", "a", "\u{130}"],
                ["~", "@", "\u{ad}", " ", ",", "\u{301}"],
            ),
        ] {
            let class = Pattern::new(class, IGNORE_CASE);
            assert!(yes.iter().all(|c| class.is_whole(c)) && !no.iter().any(|c| class.is_whole(c)));
        }
    }

    #[test]
    fn the_end_of_a_text_may_be_before_its_last_line_feed() {
        let line = Pattern::plain(r"([A-Za-z_]+)\b(.*)$");
        assert_eq!(
            line.at_start("click 1 2\n").map(|found| group(&found, 1).to_owned()),
            Some("click".into())
        );
        for text in ["click\n1", "click2 3"] {
            assert!(line.at_start(text).is_none(), "{text:?}");
        }
        let lines = Flags {
            multiline: true,
            ..Flags::default()
        };
        assert!(Pattern::new("a$", lines).is_in("a\nb") && !Pattern::plain("a$").is_in("a\nb"));
        assert!(Pattern::plain("a$").is_in("a\n") && !Pattern::plain(r"a\Z").is_in("a\n"));
    }

    #[test]
    fn spaces_and_comments_in_a_verbose_pattern_mean_nothing() {
        let verbose = Flags {
            verbose: true,
            ..Flags::default()
        };
        assert_eq!(translate("a b # c\n [ #]d", verbose), "ab[ #]d");
    }

    #[test]
    fn signs_that_mean_something_in_a_class_elsewhere_are_plain_here() {
        assert_eq!(translate("[^;&|~[]", Flags::default()), r"[^;\&|\~\[]");
    }

    #[test]
    fn matches_are_replaced_and_split_at() {
        let list = Pattern::plain(r"[\s,]+");
        assert_eq!(list.split("a,\x1cb"), ["a", "b"]);
        assert_eq!(
            list.replace(", a  b", |found| group(found, 0).len().to_string()),
            "2a2b"
        );
        assert_eq!(
            Pattern::plain(r"^\s*(?:[-*]+\s*)?").replace("- x - y", |_| String::new()),
            "x - y"
        );
    }

    #[test]
    #[should_panic(expected = "no pattern here can use")]
    fn a_back_reference_is_refused() {
        translate(r"(['])x\1", Flags::default());
    }
}
