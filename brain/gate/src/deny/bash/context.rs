//! What is open at a place in the text: a command, quotes, a document.

use super::grammar::Next;

/// It is the innermost one that decides what a sign means.
pub(super) struct Context {
    pub(super) kind: Kind,
    /// Where it ends, if nothing closes it before.
    pub(super) end: usize,
    /// Where the text goes on from `end`: behind the sign or the line that
    /// closes it there.
    pub(super) after: usize,
    /// How many `(` are open in it.
    pub(super) depth: usize,
    /// How many `case` are open in it: a `)` ends a pattern of one.
    pub(super) cases: usize,
    /// What its next word is.
    pub(super) next: Next,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    /// The text itself, or `` `...` ``.
    Command,
    /// `$(...)`: a command that ends with a `)`.
    Substitution,
    /// `((...))` or `$((...))`.
    Arithmetic,
    /// `"..."`
    Quotes,
    /// `${...}`
    Parameter,
    /// The lines of a here-document.
    Document,
}

impl Context {
    pub(super) fn new(kind: Kind, end: usize) -> Context {
        Context {
            kind,
            end,
            after: end,
            depth: 0,
            cases: 0,
            next: Next::Command,
        }
    }
}
