//! Which `)` closes a `(`. It tells arithmetic, whose two parentheses close
//! together, from a subshell at the start of another: `((x))` and `((a); b)`.

use std::collections::HashMap;

use crate::deny::escapes::unescaped;

/// The place of the `)` for the place of each `(`. Quotes hide a parenthesis,
/// but not the one of a `$(` in double quotes, nor what follows it.
pub(super) fn pairs(text: &[char]) -> HashMap<usize, usize> {
    let mut pairs = HashMap::new();
    // The place of a `(`, or `None` for a double quote.
    let mut open: Vec<Option<usize>> = vec![];
    let mut at = 0;
    while let Some(&c) = text.get(at) {
        let quoted = open.last() == Some(&None);
        match c {
            '\\' => at += 1,
            '"' if quoted => {
                open.pop();
            }
            '"' => open.push(None),
            '$' if quoted && text.get(at + 1) == Some(&'(') => {
                at += 1;
                open.push(Some(at));
            }
            _ if quoted => {}
            '\'' => {
                let rest = &text[at + 1..];
                let close = if at > 0 && text[at - 1] == '$' {
                    unescaped(rest, '\'')
                } else {
                    rest.iter().position(|&c| c == '\'')
                };
                at += 1 + close.unwrap_or(rest.len());
            }
            '(' => open.push(Some(at)),
            ')' => {
                if let Some(Some(start)) = open.pop() {
                    pairs.insert(start, at);
                }
            }
            _ => {}
        }
        at += 1;
    }
    pairs
}
