//! Text in quotes, as lines carry it.

use std::iter::successors;

use freefall_text::text::strip;

pub(crate) const CUT_OFF: &str = "unterminated quoted string";

/// In double quotes, on one line.
pub fn quote(text: &str) -> String {
    let text = text
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\t', "\\t");
    format!("\"{text}\"")
}

/// It begins and ends with the same quote, double or single.
pub(crate) fn is_quoted(text: &str) -> bool {
    let mut letters = text.chars();
    let first = letters.next();
    matches!(first, Some('"' | '\'')) && letters.next_back() == first
}

/// The text without its quotes. One that has none stays as it is.
pub(crate) fn unquote(text: &str) -> String {
    let text = strip(text);
    if !is_quoted(text) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut letters = text[1..text.len() - 1].chars();
    while let Some(letter) = letters.next() {
        match letter {
            '\\' => match letters.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(escaped @ ('"' | '\'' | '\\')) => out.push(escaped),
                Some(other) => out.extend(['\\', other]),
                None => out.push('\\'),
            },
            _ => out.push(letter),
        }
    }
    out
}

/// What a line says, in quotes or without. One that was cut off does not say it all.
pub fn said(text: &str) -> Result<String, &'static str> {
    let text = strip(text);
    match text.starts_with(['"', '\'']) && quoted_end(text).is_none() {
        true => Err(CUT_OFF),
        false => Ok(unquote(text)),
    }
}

/// Every text in quotes of a line, in order: `"one" "two"`. Models also write
/// `"the file "one" is gone" "two"`.
pub fn all_said(line: &str) -> Vec<String> {
    let mut all = vec![];
    let mut rest = line;
    while let Some(start) = rest.find('"')
        && let Some(end) = one_of_many(&rest[start..])
    {
        let end = start + end;
        all.push(unquote(&rest[start..end]));
        rest = &rest[end..];
    }
    all
}

/// Where the first text of several ends: at the quote after which there is a
/// gap and another one, or nothing. Else at the first.
fn one_of_many(text: &str) -> Option<usize> {
    let is_last = |end: &usize| {
        let after = &text[*end..];
        let next = after.trim_start_matches([' ', ',', ';', '`']);
        next.is_empty() || next.len() < after.len() && next.starts_with('"')
    };
    let first = quoted_end(text)?;
    let next = |end: &usize| quoted_end(&text[end - 1..]).map(|more| end - 1 + more);
    successors(Some(first), next).find(is_last).or(Some(first))
}

/// Where the quoted text that `text` begins with ends. `None`: the line was cut off.
pub(crate) fn quoted_end(text: &str) -> Option<usize> {
    let mut letters = text.char_indices();
    let (_, open) = letters.next()?;
    while let Some((at, letter)) = letters.next() {
        match letter {
            '\\' => drop(letters.next()),
            _ if letter == open => return Some(at + 1),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_come_off_as_they_went_on() {
        for text in [
            "",
            "plain",
            "a \"b\" c",
            "back\\slash",
            "two\nlines\tand a tab",
            "it's",
            "é \\n",
        ] {
            assert_eq!(unquote(&quote(text)), text);
        }
    }

    #[test]
    fn a_model_may_quote_in_its_own_way() {
        for (written, text) in [
            (" 'single' ", "single"),
            ("no quotes ", "no quotes"),
            ("\"C:\\dir\"", "C:\\dir"),
            ("\"ends in \\\"", "ends in \\"),
            ("\"", "\""),
            ("'a\"", "'a\""),
        ] {
            assert_eq!(unquote(written), text, "{written}");
        }
    }

    #[test]
    fn finds_every_text_of_a_line() {
        for (line, texts) in [
            (r#""one" "two""#, vec!["one", "two"]),
            (r#""it's \"it\"", "b", and "c"#, vec!["it's \"it\"", "b"]),
            (
                r#""the file "one" is gone." "two" ""#,
                vec![r#"the file "one" is gone."#, "two"],
            ),
            (r#""no "one"" """#, vec![r#"no "one""#, ""]),
            ("none", vec![]),
        ] {
            assert_eq!(all_said(line), texts, "{line}");
        }
    }

    #[test]
    fn a_quoted_text_ends_at_its_own_quote() {
        for (text, end) in [
            ("\"a\" b", Some(3)),
            ("'it is \"it\"' b", Some(12)),
            ("\"é\\\"\"", Some(6)),
            ("\"half", None),
            ("\"a\\\"", None),
        ] {
            assert_eq!(quoted_end(text), end, "{text}");
        }
    }
}
