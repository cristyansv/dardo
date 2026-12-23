//! A model that writes as it is told.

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
const PIECES: &str = "<end> 0\n<es> 1\n<en> 2\n▁Abre 3\n▁super 4\n▁base 5\n▁supa 6\nbase 7\n. 8\n▁stage 9\ns 10\n\
                      ▁stay 11\n▁su 12\npabase 13\nper 14\n▁S 15\n";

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
        let mut scores = vec![0.0; PIECES.lines().count()];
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
    let pieces = Pieces::new(&Vocabulary::from_lines(PIECES));
    // Here those of several words are one of a kind, and "stage…" begins one.
    let order = |words: &&str| match words.strip_suffix('…') {
        Some(verb) => Order::new(verb, Kind::Begins),
        None if words.contains(' ') => Order::new(*words, Kind::Unique),
        None => Order::new(*words, Kind::Alone),
    };
    let language = |token, orders: &[&str]| Language {
        token,
        orders: OwnWords::orders(&orders.iter().map(order).collect::<Vec<_>>(), &pieces),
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

/// In every other language than Spanish the model is lost.
pub(super) fn in_spanish(next: impl Fn(&[usize]) -> Next) -> impl Fn(&[usize]) -> Next {
    move |after| match after {
        [] => vec![(SPANISH, 9.0)],
        [SPANISH, rest @ ..] => next(rest),
        _ => vec![],
    }
}
