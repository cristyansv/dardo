//! What a word means to bash, by where it stands: `case` begins a command,
//! `echo case` prints it.

/// When `case`, `esac` and `((` mean something. That decides which `)` ends a
/// substitution, and so whether what follows it is quoted.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::deny) enum Grammar {
    /// Where bash looks for a command, and for `((` when its parentheses
    /// close together.
    Strict,
    /// At the start of any word.
    Loose,
}

/// What the next word of a command is.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Next {
    /// A command.
    Command,
    /// No command, but it can be `esac`.
    Esac,
    /// The name of a function.
    Name,
    Argument,
}

impl Next {
    /// After one more character. `ends_item`: it is the last of a `;;`, `;&`
    /// or `;;&` in a `case`, where the next pattern follows.
    pub(super) fn after(self, c: char, ends_item: bool) -> Next {
        match c {
            _ if self == Next::Name => Next::Name,
            ' ' | '\t' => self,
            ';' | '&' if ends_item => Next::Esac,
            ';' | '&' | '|' | '(' | ')' | '\n' => Next::Command,
            _ => Next::Argument,
        }
    }

    /// After a word that says what follows it. `None`: `word` is no such one
    /// where `self` was expected.
    pub(super) fn after_word(self, word: &str, in_case: bool) -> Option<Next> {
        let begins = self == Next::Command;
        match word {
            _ if self == Next::Name => Some(Next::Command),
            "if" | "then" | "else" | "elif" | "while" | "until" | "do" if begins => Some(Next::Command),
            "time" | "-p" | "!" | "{" | "coproc" if begins => Some(Next::Command),
            "function" if begins => Some(Next::Name),
            "fi" | "done" | "}" if begins => Some(Next::Esac),
            "esac" if begins || self == Next::Esac => Some(Next::Esac),
            "in" if in_case && !begins => Some(Next::Esac),
            "]]" => Some(Next::Esac),
            _ => None,
        }
    }
}

/// A blank or a sign of the grammar. To bash, any other white space is part
/// of a word.
pub(super) fn ends_word(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | ';' | '&' | '|' | '(' | ')' | '<' | '>')
}
