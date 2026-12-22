//! Where bash decodes a `$'...'`: not in quotes, in a comment or in a
//! here-document, but again in a `$(...)` inside those.
//!
//! It is one pass over the text, with a stack of what is open. The time grows
//! with the length of the text only, however deep things stand in it.

mod context;
mod documents;
mod grammar;
mod parentheses;

use std::collections::{HashMap, VecDeque};

use context::{Context, Kind};
use documents::{Document, Lines};
use freefall_text::text::is_space;
pub(super) use grammar::Grammar;
use grammar::{Next, ends_word};
use parentheses::pairs;

use super::escapes::{decoded, unescaped};
use freefall_lines::keys::LINE_BREAKS;

/// The text with every `$'...'` that bash decodes replaced by what it stands
/// for, and every `$"..."` by `"..."`. `nul_ends`: a NUL ends its string.
pub(super) fn read(text: &[char], grammar: Grammar, nul_ends: bool) -> String {
    let reader = Reader {
        text,
        grammar,
        nul_ends,
        at: 0,
        out: String::with_capacity(text.len()),
        open: vec![Context::new(Kind::Command, text.len())],
        documents: VecDeque::new(),
        lines: None,
        pairs: None,
    };
    reader.read()
}

struct Reader<'t> {
    text: &'t [char],
    grammar: Grammar,
    nul_ends: bool,
    at: usize,
    out: String,
    /// The innermost last. The first is the text itself, which never closes.
    open: Vec<Context>,
    /// The here-documents that begin after this line.
    documents: VecDeque<Document>,
    lines: Option<Lines<'t>>,
    pairs: Option<HashMap<usize, usize>>,
}

impl<'t> Reader<'t> {
    fn read(mut self) -> String {
        loop {
            self.leave();
            let Some(&c) = self.text.get(self.at) else {
                return self.out;
            };
            let next = self.expect(c);
            match c {
                '\\' => self.copy(self.rest().len().min(2)),
                '`' => self.backtick(),
                '$' if self.dollar() => {}
                _ => self.sign(c, next),
            }
        }
    }

    fn here(&mut self) -> &mut Context {
        self.open.last_mut().expect("the text itself never closes")
    }

    /// What is left of the innermost context.
    fn rest(&self) -> &'t [char] {
        let end = self.open.last().map_or(self.text.len(), |here| here.end);
        &self.text[self.at..end]
    }

    fn starts(&self, with: &str) -> bool {
        self.text[self.at..].iter().take(with.len()).copied().eq(with.chars())
    }

    fn copy(&mut self, length: usize) {
        self.out.extend(&self.text[self.at..self.at + length]);
        self.at += length;
    }

    fn enter(&mut self, kind: Kind) {
        let end = self.here().end;
        self.open.push(Context::new(kind, end));
    }

    /// Leaves what ends here.
    fn leave(&mut self) {
        while self.open.len() > 1 && self.at >= self.here().end {
            let after = self.here().after;
            self.open.pop();
            self.copy(after.saturating_sub(self.at));
        }
    }

    /// What a word is that starts with `c`. `c` decides what comes after.
    fn expect(&mut self, c: char) -> Next {
        let after_semicolon = self.at > 0 && self.text[self.at - 1] == ';';
        let here = self.here();
        let next = here.next;
        here.next = next.after(c, after_semicolon && here.cases > 0);
        next
    }

    fn backtick(&mut self) {
        let mut context = Context::new(Kind::Command, self.here().end);
        if let Some(length) = unescaped(&self.rest()[1..], '`') {
            context.end = self.at + 1 + length;
            context.after = context.end + 1;
        }
        self.open.push(context);
        self.copy(1);
    }

    /// Reads what a `$` begins. `false`: nothing.
    fn dollar(&mut self) -> bool {
        let Some(&after) = self.rest().get(1) else {
            return false;
        };
        let kind = self.here().kind;
        match after {
            '$' => self.copy(2),
            '(' if self.starts("$((") && self.is_arithmetic(self.at + 1) => {
                self.enter(Kind::Arithmetic);
                self.copy(3);
            }
            '(' => {
                self.enter(Kind::Substitution);
                self.copy(2);
            }
            '{' => {
                self.enter(Kind::Parameter);
                self.copy(2);
            }
            '\'' if !matches!(kind, Kind::Quotes | Kind::Document) => self.string(),
            '"' if !matches!(kind, Kind::Quotes | Kind::Document | Kind::Arithmetic) => self.at += 1,
            _ => return false,
        }
        true
    }

    /// Decodes a `$'...'`. One that never closes stays as it is.
    fn string(&mut self) {
        let rest = self.rest();
        match unescaped(&rest[2..], '\'') {
            Some(length) => {
                self.out.push_str(&decoded(&rest[2..2 + length], self.nul_ends));
                self.at += 2 + length + 1;
            }
            None => self.copy(rest.len()),
        }
    }

    /// Reads any other sign or letter.
    fn sign(&mut self, c: char, next: Next) {
        let here = self.here();
        match (here.kind, c) {
            (Kind::Command | Kind::Substitution, _) => return self.command_sign(c, next),
            (Kind::Quotes, '"') | (Kind::Parameter, '}') => {
                self.open.pop();
            }
            (Kind::Parameter, '"') => self.enter(Kind::Quotes),
            // Quotes hide a `}`, also when all of it stands in double quotes:
            // `"${x:-'}'}"`.
            (Kind::Parameter, '\'') => return self.single_quotes(),
            (Kind::Arithmetic, '(') => here.depth += 1,
            (Kind::Arithmetic, ')') if here.depth > 0 => here.depth -= 1,
            (Kind::Arithmetic, ')') => {
                self.open.pop();
                return self.copy(if self.starts("))") { 2 } else { 1 });
            }
            _ => {}
        }
        self.copy(1);
    }

    fn command_sign(&mut self, c: char, next: Next) {
        let loose = self.grammar == Grammar::Loose;
        let starts_word = self.at == 0 || ends_word(self.text[self.at - 1]);
        if !loose && starts_word && !ends_word(c) && c != '\'' && self.known_word(next) {
            return;
        }
        let may_be_case = if loose { starts_word } else { next == Next::Command };
        let after_four = self.text.get(self.at + 4).copied();
        let in_parentheses = self.here().kind == Kind::Substitution;
        match c {
            '\'' => return self.single_quotes(),
            '"' => self.enter(Kind::Quotes),
            '(' if starts_word && self.starts("((") && self.is_arithmetic(self.at) => {
                self.enter(Kind::Arithmetic);
                return self.copy(2);
            }
            '(' if in_parentheses => self.here().depth += 1,
            ')' if in_parentheses && self.here().depth > 0 => self.here().depth -= 1,
            ')' if in_parentheses && self.here().cases == 0 => {
                self.open.pop();
            }
            'c' if may_be_case && self.starts("case") && after_four.is_some_and(is_space) => self.here().cases += 1,
            'e' if loose
                && starts_word
                && self.starts("esac")
                && after_four.is_none_or(|c| " \t\n;&|)".contains(c)) =>
            {
                self.end_case();
            }
            '#' if starts_word => return self.comment(),
            // The last two signs of a `<<<` get here too, though they begin no
            // document. Only the readings without quotes decode what follows.
            '<' if self.starts("<<") && !self.starts("<<<") => return self.document(),
            '\n' => {
                self.copy(1);
                return self.document_lines();
            }
            _ => {}
        }
        self.copy(1);
    }

    /// Reads a word that says what the next one is, if one stands here.
    fn known_word(&mut self, next: Next) -> bool {
        let rest = self.rest();
        let length = rest.iter().position(|&c| ends_word(c)).unwrap_or(rest.len());
        let word: String = rest[..length].iter().collect();
        let Some(after) = next.after_word(&word, self.here().cases > 0) else {
            return false;
        };
        if word == "esac" && next != Next::Name {
            self.end_case();
        }
        self.here().next = after;
        self.copy(length);
        true
    }

    fn end_case(&mut self) {
        let here = self.here();
        here.cases = here.cases.saturating_sub(1);
    }

    fn single_quotes(&mut self) {
        let rest = self.rest();
        let close = rest[1..].iter().position(|&c| c == '\'');
        self.copy(close.map_or(rest.len(), |i| 1 + i + 1));
    }

    fn comment(&mut self) {
        let rest = self.rest();
        let end = rest.iter().position(|c| LINE_BREAKS.contains(c));
        self.copy(end.unwrap_or(rest.len()));
    }

    fn document(&mut self) {
        self.copy(2);
        let (document, length) = Document::asked(self.rest());
        self.documents.extend(document);
        self.copy(length);
    }

    /// Enters the here-document that begins on this line, if one does.
    fn document_lines(&mut self) {
        let Some(document) = self.documents.pop_front() else {
            return;
        };
        let mut context = Context::new(Kind::Document, self.here().end);
        let lines = self.lines.get_or_insert_with(|| Lines::of(self.text));
        if let Some((start, end)) = lines.last(&document, self.at)
            && end <= context.end
        {
            (context.end, context.after) = (start, end);
        }
        if document.quoted {
            self.copy(context.after - self.at);
        } else {
            self.open.push(context);
        }
    }

    /// Whether the `((` at `i` opens arithmetic.
    fn is_arithmetic(&mut self, i: usize) -> bool {
        if self.grammar == Grammar::Loose {
            return true;
        }
        let end = self.here().end;
        let pairs = self.pairs.get_or_insert_with(|| pairs(self.text));
        let (outer, inner) = (pairs.get(&i), pairs.get(&(i + 1)));
        outer.is_some_and(|&outer| outer < end && inner == Some(&(outer - 1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn check(grammar: Grammar, rows: &[(&str, &str)]) {
        for (text, expected) in rows {
            let chars: Vec<char> = text.chars().collect();
            assert_eq!(read(&chars, grammar, true), *expected, "{text}");
        }
    }

    #[test]
    fn a_string_is_decoded_outside_of_quotes_and_comments() {
        check(
            Grammar::Strict,
            &[
                (r"x $'\x41'$'\x42' y", "x AB y"),
                (r#"$"sh""#, r#""sh""#),
                ("echo $'open", "echo $'open"),
                (r"'a$'$'\x41'", "'a$'A"),
                (r#""a\"$'"$'\x41'"#, r#""a\"$'"A"#),
                (r"x$$'\x41'", r"x$$'\x41'"),
                (r"\$'\x41'", r"\$'\x41'"),
                (r"a #$'\x41'", r"a #$'\x41'"),
                (r"a#$'\x41'", "a#A"),
                ("a\u{b}#$'\\x41'", "a\u{b}#A"),
            ],
        );
    }

    #[test]
    fn a_substitution_in_quotes_or_in_a_document_is_a_command_again() {
        check(
            Grammar::Strict,
            &[
                (r#""$(x $'\x41') $'\x41'""#, r#""$(x A) $'\x41'""#),
                (r#""$( (a) ; $'\x41' )""#, r#""$( (a) ; A )""#),
                (r"`echo $'`; $'\x41'", "`echo $'`; A"),
                (r"`echo x` $'\x41'", "`echo x` A"),
                (r#"${x:-"}"} $'\x41'"#, r#"${x:-"}"} A"#),
                (r"${x:-'}'} $'\x41'", "${x:-'}'} A"),
                (r#""${x:-'}'}" $'\x41'"#, r#""${x:-'}'}" A"#),
                (r#""${x:-{}"; $'\x41'"#, r#""${x:-{}"; A"#),
                ("cat <<E\n$'\\x41' $($'\\x41')\nE", "cat <<E\n$'\\x41' $(A)\nE"),
                ("cat <<'E'\n$($'\\x41')\nE", "cat <<'E'\n$($'\\x41')\nE"),
                ("cat <<-E\n\tx\n\tE\n$'\\x41'", "cat <<-E\n\tx\n\tE\nA"),
            ],
        );
    }

    #[test]
    fn the_parentheses_of_arithmetic_end_no_substitution() {
        check(
            Grammar::Strict,
            &[
                (r"$(( $'\x31' + 1 ))", "$(( 1 + 1 ))"),
                (r#""$(( (1) + $'\x31' ))""#, r#""$(( (1) + 1 ))""#),
                (r#"$(( 1 #"(" + $'\x31' ))"#, r#"$(( 1 #"(" + 1 ))"#),
                (r"$(( 1 #\( + $'\x31' ))", r"$(( 1 #\( + 1 ))"),
                (r"$(( 1 #'(' + $'\x31' ))", "$(( 1 #'(' + 1 ))"),
                (r#""$(( 1 #x + $'\x31' ))""#, r#""$(( 1 #x + 1 ))""#),
                ("echo $((1<<2))\n$'\\x41'", "echo $((1<<2))\nA"),
                ("((x<<2))\n$'\\x41'", "((x<<2))\nA"),
                (r#""$((echo x); $'\x41')""#, r#""$((echo x); A)""#),
                (r#""$( ((echo x) ); $'\x41')""#, r#""$( ((echo x) ); A)""#),
            ],
        );
    }

    /// Without it the `)` of a pattern ends the substitution, and what is a
    /// command to bash stands in quotes.
    #[test]
    fn the_parentheses_of_a_case_end_no_substitution() {
        for inside in [
            "case x in x) :;; esac; echo STRING",
            "case x in x) STRING;; esac",
            "case x in x) echo esac;; y) :;; esac; echo STRING",
            "if :; then case x in x) :;; esac; fi; echo STRING",
            "case x in x) case y in y) :;; esac;; z) :;; esac; echo STRING",
            "function f case x in x) :;; esac; echo STRING",
            "time -p case x in x) :;; esac; echo STRING",
            "coproc case x in x) :;; esac; echo STRING",
        ] {
            let quoted = |string: &str| format!(r#""$({})""#, inside.replace("STRING", string));
            check(Grammar::Strict, &[(&quoted(r"$'\x41'"), &quoted("A"))]);
        }
        for ended in [
            "case x in a) :;; esac",
            "echo case x",
            "case x in x) if :; then :; fi esac",
            "case x in x) for i in 1; do :; done esac",
            "case x in x) { :; } esac",
            "case x in x) [[ x ]] esac",
            "case x in x) case y in y) :;; esac esac",
            "case x in esac",
            "case x in x) :;; case | y) :;; esac",
        ] {
            let before = |string: &str| format!(r#""$({ended})" {string}"#);
            check(Grammar::Strict, &[(&before(r"$'\x41'"), &before("A"))]);
        }
    }

    #[test]
    fn a_loose_reading_takes_every_case_and_double_parenthesis_for_one() {
        check(
            Grammar::Loose,
            &[
                (r#""$(echo case x)" $'\x41'"#, r#""$(echo case x)" $'\x41'"#),
                (r#""$((echo x); $'\x41')""#, r#""$((echo x); $'\x41')""#),
                (
                    r#""$(case x in x) :;; esac)" $'\x41'"#,
                    r#""$(case x in x) :;; esac)" A"#,
                ),
            ],
        );
    }
}
