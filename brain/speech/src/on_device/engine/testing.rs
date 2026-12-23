//! A model that writes as it is told.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use super::orders::{Kind, Order};
use super::own_words::OwnWords;
use super::pieces::Pieces;
use super::steps::{Decode, Step};
use super::surest::{Known, Language};
use super::vocabulary::Vocabulary;

pub(super) const END: usize = 0;
pub(super) const SPANISH: usize = 1;
pub(super) const ENGLISH: usize = 2;
pub(super) const OPEN: usize = 3;
pub(super) const SUPER: usize = 4;
pub(super) const A_BASE: usize = 5;
pub(super) const SUPA: usize = 6;
pub(super) const BASE: usize = 7;
pub(super) const DOT: usize = 8;
pub(super) const STAGE: usize = 9;
pub(super) const S: usize = 10;
pub(super) const STAY: usize = 11;
pub(super) const SU: usize = 12;
pub(super) const PABASE: usize = 13;
pub(super) const PER: usize = 14;
const SHOWN: &str = "<end> 0\n<es> 1\n<en> 2\n▁Abre 3\n▁super 4\n▁base 5\n▁supa 6\nbase 7\n. 8\n▁stage 9\ns 10\n\
                      ▁stay 11\n▁su 12\npabase 13\nper 14\n▁S 15\n";

/// The model learned to join letters, one after the other: so it has a piece for
/// each beginning of those, too, first of all for those of whole words. It never
/// writes one.
static PIECES: LazyLock<String> = LazyLock::new(|| {
    let shown: Vec<&str> = SHOWN.lines().filter_map(|line| Some(line.split_once(' ')?.0)).collect();
    let mut others = BTreeSet::new();
    for piece in &shown {
        for (at, letter) in piece.char_indices() {
            let end = at + letter.len_utf8();
            others.extend([&piece[at..end], &piece[..end]].map(|piece| (!piece.starts_with('▁'), piece)));
        }
    }
    others.retain(|(_, piece)| !shown.contains(piece));
    let lines = (shown.len()..)
        .zip(others)
        .map(|(id, (_, piece))| format!("{piece} {id}\n"));
    SHOWN.to_owned() + &lines.collect::<String>()
});

/// How well tokens would come next: all others are at 0.
pub(super) type Next = Vec<(usize, f32)>;

/// A decoder that goes on like this after each beginning, and all that it
/// was given to read.
struct Script<F> {
    next: F,
    reads: Vec<Vec<usize>>,
}

impl<F: Fn(&[usize]) -> Next> Script<F> {
    fn after(&self, past: Vec<usize>) -> Step<Vec<usize>> {
        let mut scores = vec![f32::NEG_INFINITY; PIECES.lines().count()];
        scores[..SHOWN.lines().count()].fill(0.0);
        for (token, score) in (self.next)(&past) {
            scores[token] = score;
        }
        Step::new(scores, past)
    }
}

impl<F: Fn(&[usize]) -> Next> Decode for Script<F> {
    type Past = Vec<usize>;

    fn read(&mut self, token: usize, past: &Vec<usize>) -> ort::Result<Step<Vec<usize>>> {
        let past = [&past[..], &[token]].concat();
        self.reads.push(past.clone());
        Ok(self.after(past))
    }

    fn before(&self, past: &Vec<usize>, last: usize) -> ort::Result<Vec<usize>> {
        Ok(past[..past.len() - last].to_vec())
    }
}

/// What is written with these words of the user, and what was read for it.
pub(super) fn written(
    words: &[&str],
    longest: usize,
    next: impl Fn(&[usize]) -> Next,
) -> (Vec<usize>, Vec<Vec<usize>>) {
    with_orders([&[], &[]], words, longest, next)
}

/// The same for somebody who may also give these orders in English, or those
/// in Spanish.
pub(super) fn with_orders(
    [english, spanish]: [&[&str]; 2],
    words: &[&str],
    longest: usize,
    next: impl Fn(&[usize]) -> Next,
) -> (Vec<usize>, Vec<Vec<usize>>) {
    let pieces = Pieces::new(&Vocabulary::from_lines(&PIECES));
    // Here those of several words are about an app, "stage…" begins one, and so
    // does "stage…?", which the model hardly expects.
    let order = |words: &&str| match words.split_once('…') {
        Some((verb, "")) => Order::new(verb, Kind::Begins),
        Some((verb, _)) => Order::new(verb, Kind::Unexpected),
        None if words.contains(' ') => Order::new(*words, Kind::App),
        None => Order::new(*words, Kind::Alone),
    };
    let language = |token, orders: &[&str]| Language {
        token,
        orders: OwnWords::orders(&orders.iter().map(order).collect::<Vec<_>>(), &pieces, |_| None),
    };
    let known = Known {
        languages: &[language(ENGLISH, english), language(SPANISH, spanish)],
        words: &OwnWords::new(words, &pieces),
        end: END,
        longest,
    };
    let mut script = Script { next, reads: vec![] };
    let text = known.best(script.after(vec![]), &mut script).unwrap();
    (text, script.reads)
}

/// How likely it is that a text begins with these tokens, and what was read to
/// find out.
pub(super) fn chance(tokens: &[usize], next: impl Fn(&[usize]) -> Next) -> (f32, Vec<Vec<usize>>) {
    let mut script = Script { next, reads: vec![] };
    let begun = script.after(vec![]);
    (script.chance(&begun, tokens).unwrap(), script.reads)
}

/// In every other language than Spanish the model is lost.
pub(super) fn in_spanish(next: impl Fn(&[usize]) -> Next) -> impl Fn(&[usize]) -> Next {
    move |after| match after {
        [] => vec![(SPANISH, 9.0)],
        [SPANISH, rest @ ..] => next(rest),
        _ => vec![],
    }
}
