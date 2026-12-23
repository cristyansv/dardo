//! What people say alone, in the place of a short text.
//!
//! A model knows a word or two badly when that is all they say: for "envíalo" it
//! writes "India", "Yeah" or "MBL". So it is asked how likely each order is for
//! the same sound, and the best one takes the place of the whole text when that
//! is not much less than what it wrote. "Every website" is "abre WhatsApp" in the
//! same way, and "sierra la ventana" begins with "cierra".
//!
//! There are hundreds of orders. Many begin alike, and that is read once. And
//! the likeliest one goes on first: most others are given up unread when it ends
//! above all that they can still be.

use std::rc::Rc;

use super::orders::Kind;
use super::own_words::{OwnWords, Place};
use super::steps::{Decode, Step, Steps};
use super::surest::{Known, Language};

/// What it writes for an order that was said alone has no more tokens than this.
const SHORT: usize = 8;

/// When it is less sure than this of its best text, it was noise or half a word.
/// An order must be likely by itself then, and not only next to that: whoever
/// says "no lo envíes" and is cut off does not want anything sent.
const LOST: f32 = -1.0;

/// A short text in which there is no order.
struct Heard<'a> {
    text: &'a [usize],
    /// One begins with what is there.
    has_verb: bool,
    /// Nobody says that alone, but it may be the name of an app.
    has_their_word: bool,
    words: &'a OwnWords<'a>,
}

/// An order that is being written.
struct Draft<'a, Past> {
    orders: &'a OwnWords<'a>,
    /// The one of the language comes first.
    tokens: Vec<usize>,
    /// Where the decoder stands after them.
    step: Rc<Step<Past>>,
    /// What comes next.
    piece: usize,
    /// In the order, after that piece.
    place: Place,
    /// The rest is whatever they said after the order.
    is_whole: bool,
    /// The logarithm of the chance of all this.
    sure: f32,
    /// What the order is worth against that.
    worth: f32,
}

/// In `begun` the decoder has read all but the language. `None`: there is an
/// order already, or none is worth more than the text.
pub(super) fn an_order_instead_of<D: Decode>(
    text: &[usize],
    sure: f32,
    known: &Known,
    begun: &Rc<Step<D::Past>>,
    steps: &mut Steps<D>,
) -> ort::Result<Option<Vec<usize>>> {
    let is_there = |counts: fn(Kind) -> bool| {
        let mut languages = known.languages.iter();
        languages.any(|language| language.orders.is_one_in(text, counts))
    };
    if text.is_empty() || text.len() > SHORT || is_there(|kind| kind != Kind::Begins) {
        return Ok(None);
    }
    let heard = Heard {
        text,
        has_verb: is_there(|kind| kind == Kind::Begins),
        has_their_word: known.words.is_one_in(text, |_| true),
        words: known.words,
    };
    let (mut best, mut most) = (None, sure.max(LOST));
    let mut drafts = vec![];
    for language in known.languages {
        for order in heard.could_be(language, begun) {
            drafts.extend(order.on(most, steps)?);
        }
    }
    // The one with the most hope comes last.
    drafts.sort_by(|one, other| one.hope().total_cmp(&other.hope()));
    while let Some(draft) = drafts.pop_if(|draft| draft.hope() > most) {
        let longer = draft.on(most, steps)?.into_iter();
        for draft in longer.filter(|draft| !heard.goes_round(draft)) {
            if draft.piece != known.end {
                let at = drafts.partition_point(|other| other.hope() < draft.hope());
                drafts.insert(at, draft);
            } else if heard.can_be(&draft) {
                (best, most) = (Some(draft.written().to_vec()), draft.hope());
            }
        }
    }
    Ok(best)
}

impl Heard<'_> {
    /// The orders that somebody may have given, before anything is written.
    fn could_be<'a, Past>(
        &self,
        language: &'a Language<'a>,
        begun: &Rc<Step<Past>>,
    ) -> impl Iterator<Item = Draft<'a, Past>> {
        let orders = &language.orders;
        let counts = |order: &Place| match orders.kind(*order) {
            Kind::Alone => !self.has_their_word,
            Kind::Unique => true,
            Kind::Begins => !self.has_verb,
        };
        orders.begin(0).filter(counts).map(|order| Draft {
            orders,
            tokens: vec![],
            step: begun.clone(),
            piece: language.token,
            place: order,
            is_whole: false,
            sure: 0.0,
            worth: orders.worth_instead_of(order, self.text),
        })
    }

    /// Nobody said so much more than what was heard.
    fn goes_round<Past>(&self, draft: &Draft<Past>) -> bool {
        draft.written().len() >= self.text.len() + draft.orders.letters(draft.place)
    }

    /// What only begins an order is none by itself, and no word of theirs is
    /// lost for it.
    fn can_be<Past>(&self, draft: &Draft<Past>) -> bool {
        let (orders, written) = (draft.orders, draft.written());
        orders.kind(draft.place) != Kind::Begins
            || orders.goes_on(draft.place, written) && (!self.has_their_word || self.words.is_one_in(written, |_| true))
    }
}

impl<Past> Draft<'_, Past> {
    /// What it can be worth at most: no token makes it surer.
    fn hope(&self) -> f32 {
        self.sure + self.worth
    }

    /// Without the language, and what comes next.
    fn written(&self) -> &[usize] {
        &self.tokens[1..]
    }

    /// With its next piece, in every way to go on from there that can still be
    /// worth more than `most`.
    fn on<D: Decode<Past = Past>>(self, most: f32, steps: &mut Steps<D>) -> ort::Result<Vec<Self>> {
        let step = steps.after(&self.tokens, &self.step, self.piece)?;
        let tokens = [&self.tokens[..], &[self.piece]].concat();
        let is_whole = self.is_whole || self.orders.is_over(self.place, step.first);
        let ways: Vec<(usize, Place)> = if is_whole {
            vec![(step.first, self.place)]
        } else {
            self.orders.on(self.place).collect()
        };
        let ways = ways
            .into_iter()
            .map(|(piece, place)| (piece, place, self.sure + step.chance(piece)));
        let hopeful = ways.filter(|(.., sure)| sure + self.worth > most);
        let draft = |(piece, place, sure)| Draft {
            orders: self.orders,
            tokens: tokens.clone(),
            step: step.clone(),
            piece,
            place,
            is_whole,
            sure,
            worth: self.worth,
        };
        Ok(hopeful.map(draft).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;

    const IN_SPANISH: [&[&str]; 2] = [&[], &["Stage"]];

    /// They said "stage", an order in Spanish. For the model that is so much less
    /// likely than "Abre", and in English it is sure of this.
    fn stage_alone(less: f32, english: &[usize]) -> impl Fn(&[usize]) -> Next {
        move |after| match after {
            [] => vec![(ENGLISH, 9.0)],
            [ENGLISH, rest @ ..] => vec![(*english.get(rest.len()).unwrap_or(&END), 20.0)],
            [SPANISH] => vec![(OPEN, 20.0), (STAGE, 20.0 - less)],
            _ => vec![(END, 20.0)],
        }
    }

    #[test]
    fn an_order_takes_the_place_of_a_short_text_whatever_that_is() {
        for english in [&[SUPER][..], &[DOT], &[SU, PER, SU, PER, SU, PER, SU, PER]] {
            let next = stage_alone(3.0, english);
            assert_eq!(written(&[], 99, &next).0, english);
            assert_eq!(with_orders(IN_SPANISH, &[], 99, &next).0, [STAGE], "{english:?}");
        }
    }

    #[test]
    fn a_text_stays_when_it_is_surer_than_an_order_is_worth() {
        let next = stage_alone(5.0, &[SUPER]);
        assert_eq!(with_orders(IN_SPANISH, &[], 99, &next).0, [SUPER]);
    }

    #[test]
    fn where_the_model_is_lost_an_order_must_be_likely_by_itself() {
        let next = |less: f32| {
            move |after: &[usize]| match after {
                [] => vec![(ENGLISH, 9.0)],
                // About 1.9 less at each of these.
                [ENGLISH] => vec![(SU, 1.0)],
                [ENGLISH, SU] => vec![(PER, 1.0)],
                [SPANISH] => vec![(OPEN, 20.0), (STAGE, 20.0 - less)],
                [SPANISH, OPEN] | [SPANISH, OPEN, _] => vec![(SU, 0.1)],
                _ => vec![(END, 20.0)],
            }
        };
        assert_eq!(with_orders(IN_SPANISH, &[], 99, next(4.0)).0, [STAGE]);
        assert_eq!(with_orders(IN_SPANISH, &[], 99, next(5.0)).0, [SU, PER]);
    }

    #[test]
    fn the_likeliest_order_is_taken() {
        let next = in_spanish(|after| match after {
            [] => vec![(OPEN, 20.0), (STAGE, 17.0), (SUPER, 18.0)],
            _ => vec![(END, 20.0)],
        });
        for orders in [["stage", "super"], ["super", "stage"]] {
            assert_eq!(with_orders([&[], &orders], &[], 99, &next).0, [SUPER]);
        }
    }

    #[test]
    fn the_likeliest_order_is_taken_in_whatever_language() {
        let next = |english: f32, spanish: f32| {
            move |after: &[usize]| match after {
                [] => vec![(ENGLISH, 9.0)],
                [ENGLISH] => vec![(OPEN, 20.0), (SUPER, 20.0 - english)],
                [SPANISH] => vec![(OPEN, 20.0), (STAGE, 20.0 - spanish)],
                _ => vec![(END, 20.0)],
            }
        };
        let orders: [&[&str]; 2] = [&["super"], &["stage"]];
        assert_eq!(with_orders(orders, &[], 99, next(1.0, 2.0)).0, [SUPER]);
        assert_eq!(with_orders(orders, &[], 99, next(2.0, 1.0)).0, [STAGE]);
    }

    /// "Stay super" is like "stage super", but nobody says that.
    #[test]
    fn an_order_that_nothing_is_like_may_be_less_sure() {
        let next = |less: f32| {
            in_spanish(move |after| match after {
                [] => vec![(STAY, 20.0), (STAGE, 20.0 - less)],
                [_] => vec![(SUPER, 20.0)],
                _ => vec![(END, 20.0)],
            })
        };
        let heard = |order, less| with_orders([&[], &[order]], &[], 99, next(less)).0;
        // It has ten letters.
        assert_eq!(heard("stage super", 7.4), [STAGE, SUPER]);
        assert_eq!(heard("stage super", 7.6), [STAY, SUPER]);
        assert_eq!(heard("stage", 3.1), [STAY, SUPER], "one alone");
    }

    /// Nobody can expect "stage super", but "stage" begins what they want.
    #[test]
    fn what_begins_an_order_is_heard_whatever_comes_after_it() {
        let next = |less: f32| {
            in_spanish(move |after| match after {
                [] => vec![(STAY, 20.0), (STAGE, 20.0 - less)],
                [_] => vec![(SUPER, 20.0)],
                _ => vec![(END, 20.0)],
            })
        };
        let heard = |less| with_orders([&[], &["stage…"]], &[], 99, next(less)).0;
        // "Stay" has two letters wrong.
        assert_eq!(heard(2.9), [STAGE, SUPER]);
        assert_eq!(heard(3.1), [STAY, SUPER]);
    }

    /// "Encierra eso" has "cierra" in it.
    #[test]
    fn a_longer_word_with_what_begins_an_order_stays() {
        let next = in_spanish(|after| match after {
            [] => vec![(SUPER, 20.0), (STAGE, 19.0)],
            [SUPER] => vec![(STAGE, 20.0)],
            [STAGE] => vec![(SUPER, 20.0)],
            _ => vec![(END, 20.0)],
        });
        let (text, read) = with_orders([&[], &["stage…"]], &[], 99, &next);
        assert_eq!((text, read), written(&[], 99, &next));
    }

    #[test]
    fn what_begins_an_order_is_none_by_itself() {
        let next = in_spanish(|after| match after {
            [] => vec![(STAY, 20.0), (STAGE, 19.0)],
            [_] => vec![(DOT, 20.0)],
            _ => vec![(END, 20.0)],
        });
        assert_eq!(with_orders([&[], &["stage…"]], &[], 99, &next).0, [STAY, DOT]);
        assert_eq!(with_orders([&[], &["stage"]], &[], 99, &next).0, [STAGE, DOT]);
    }

    #[test]
    fn an_order_that_begins_right_may_go_on_wrong() {
        let next = in_spanish(|after| match after {
            [] => vec![(STAGE, 20.0)],
            [STAGE] => vec![(A_BASE, 20.0), (SUPER, 16.0)],
            _ => vec![(END, 20.0)],
        });
        let (text, read) = with_orders([&[], &["stage…"]], &[], 99, &next);
        assert_eq!((text, read), written(&[], 99, &next), "it costs nothing");
        let orders = [&[][..], &["stage…", "stage super"]];
        assert_eq!(with_orders(orders, &[], 99, &next).0, [STAGE, SUPER]);
    }

    #[test]
    fn an_order_about_a_word_of_theirs_is_heard() {
        let next = in_spanish(|after| match after {
            [] => vec![(STAY, 20.0), (STAGE, 17.5)],
            [_] => vec![(SUPA, 20.0)],
            [_, SUPA] => vec![(BASE, 20.0)],
            _ => vec![(END, 20.0)],
        });
        let heard = |order| with_orders([&[], &[order]], &["Supabase"], 99, &next).0;
        assert_eq!(heard("stage supabase"), [STAGE, SUPA, BASE]);
        assert_eq!(heard("stage…"), [STAGE, SUPA, BASE]);
        assert_eq!(heard("stage"), [STAY, SUPA, BASE], "it was not said alone");
    }

    /// "Sierra Supabase" would be "cierra super base".
    #[test]
    fn a_word_of_theirs_is_not_lost_for_what_begins_an_order() {
        let next = in_spanish(|after| match after {
            [] => vec![(STAY, 20.0), (STAGE, 19.0)],
            [STAY] => vec![(SUPER, 20.0), (SUPA, 19.0)],
            [_] => vec![(SUPER, 20.0)],
            [.., SUPER] => vec![(A_BASE, 20.0)],
            [.., SUPA] => vec![(BASE, 20.0)],
            _ => vec![(END, 20.0)],
        });
        let heard = |words| with_orders([&[], &["stage…"]], words, 99, &next).0;
        assert_eq!(heard(&["Supabase"]), [STAY, SUPA, BASE]);
        assert_eq!(heard(&[]), [STAGE, SUPER, A_BASE]);
    }

    /// The first one that is likely enough spares the rest.
    #[test]
    fn what_cannot_be_the_best_order_is_not_read() {
        let next = in_spanish(|after| match after {
            [] => vec![(OPEN, 20.0), (STAGE, 18.0)],
            [STAGE] => vec![(SUPA, 20.0), (SUPER, 18.0), (A_BASE, 17.0)],
            [STAGE, SUPA] => vec![(BASE, 20.0)],
            _ => vec![(END, 20.0)],
        });
        for orders in [
            ["stage base", "stage super", "stage supabase"],
            ["stage supabase", "stage super", "stage base"],
        ] {
            let (text, read) = with_orders([&[], &orders], &[], 99, &next);
            assert_eq!(text, [STAGE, SUPA, BASE]);
            let of_orders = [&[STAGE][..], &[STAGE, SUPA], &[STAGE, SUPA, BASE]];
            let of_orders: Vec<_> = of_orders.iter().map(|tokens| [&[SPANISH], *tokens].concat()).collect();
            assert_eq!(read[read.len() - 3..], of_orders);
        }
    }

    /// "Su" is likelier than "Supa", but nothing goes on to "Supabase" from there.
    #[test]
    fn an_order_is_found_on_a_way_that_is_less_likely_at_first() {
        let next = in_spanish(|after| match after {
            [] => vec![(OPEN, 20.0), (STAGE, 18.0)],
            [STAGE] => vec![(SU, 20.0), (SUPA, 18.0)],
            [STAGE, SUPA] => vec![(BASE, 20.0)],
            _ => vec![(END, 20.0)],
        });
        let (text, _) = with_orders([&[], &["stage supabase"]], &[], 99, next);
        assert_eq!(text, [STAGE, SUPA, BASE]);
    }

    #[test]
    fn what_an_order_and_the_text_begin_with_is_read_once() {
        let next = in_spanish(|after| match after {
            [] => vec![(STAGE, 20.0)],
            [STAGE] => vec![(A_BASE, 20.0), (SUPER, 18.0)],
            _ => vec![(END, 20.0)],
        });
        let (text, read) = with_orders([&[], &["stage super"]], &[], 99, next);
        assert_eq!(text, [STAGE, SUPER]);
        assert_eq!(read.iter().filter(|read| **read == [SPANISH, STAGE]).count(), 1);
    }

    #[test]
    fn what_many_orders_begin_with_is_read_once() {
        let next = in_spanish(|after| match after {
            [] => vec![(OPEN, 20.0), (STAGE, 18.0)],
            [STAGE] => vec![(SUPA, 20.0), (SUPER, 19.0), (A_BASE, 18.0)],
            _ => vec![(END, 20.0)],
        });
        let orders = ["stage base", "stage super", "stage super s", "stage"];
        let (text, mut read) = with_orders([&[], &orders], &[], 99, next);
        assert_eq!(text, [STAGE, SUPER]);
        let all = read.len();
        read.sort();
        read.dedup();
        assert_eq!(read.len(), all, "{read:?}");
    }

    #[test]
    fn what_they_say_after_an_order_is_written_too() {
        let next = in_spanish(|after| match after {
            [] => vec![(OPEN, 20.0), (STAGE, 18.0)],
            [STAGE] => vec![(SUPER, 20.0)],
            _ => vec![(END, 20.0)],
        });
        assert_eq!(with_orders(IN_SPANISH, &[], 99, next).0, [STAGE, SUPER]);
    }

    /// Where it is nothing for an order, nobody waits for it either.
    #[test]
    fn a_text_that_is_no_order_stays_and_costs_nothing() {
        for (what, english, own) in [
            ("they say more", &[SU, PER, SU, PER, SU, PER, SU, PER, SU][..], ""),
            ("nobody said anything", &[], ""),
            ("one stands there", &[STAGE, DOT], ""),
            ("one is a part of it: \"don't send it\"", &[SUPER, STAGE, S], ""),
            ("it is a word of their own", &[SUPA, BASE], "Supabase"),
        ] {
            let next = stage_alone(3.0, english);
            let without = written(&[own], 99, &next);
            assert_eq!(without.0, english);
            assert_eq!(with_orders(IN_SPANISH, &[own], 99, &next), without, "{what}");
        }
    }

    #[test]
    fn an_order_belongs_to_its_language() {
        let next = |after: &[usize]| match after {
            [] => vec![(ENGLISH, 9.0)],
            [ENGLISH] => vec![(SUPER, 20.0), (STAGE, 19.0)],
            [SPANISH] => vec![(OPEN, 9.0), (SU, 9.0)],
            _ => vec![(END, 20.0)],
        };
        assert_eq!(with_orders(IN_SPANISH, &[], 99, next).0, [SUPER]);
    }
}
