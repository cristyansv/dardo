//! What people say alone, in the place of a short text.
//!
//! A model knows a word or two badly when that is all they say: for "envíalo" it
//! writes "India", "Yeah" or "MBL". So it is asked how likely each order is for
//! the same sound, and the best one takes the place of the whole text when that
//! is not much less than what it wrote. "Every website" is "abre WhatsApp" in the
//! same way, and "sierra la ventana" begins with "cierra".
//!
//! There are hundreds of orders. Many begin alike, and that is read once. And
//! the one that fits best so far goes on first: most others are given up unread
//! when it ends above all that they can still be.

use std::rc::Rc;

use super::orders::Kind;
use super::own_words::{OwnWords, Place};
use super::steps::{Decode, Step, Steps};
use super::surest::{Known, Language};

/// What it writes for an order that was said alone has no more tokens than this:
/// "Cierra para ellos desktop." has eight, and that is Parallels Desktop.
const SHORT: usize = 10;

/// When it is less sure than this of its best text, it was noise or half a word.
/// What people say alone must be likely by itself then, and not only next to
/// that: whoever says "no lo envíes" and is cut off does not want anything sent.
/// But an app that nobody wanted is soon closed again, and music, too.
const LOST: f32 = -1.0;

/// So many tokens are read for all the orders together, and then the best one so
/// far is taken: nearly every right one is found within thirty.
const TOKENS: usize = 44;

/// A short text in which there is no order.
struct Heard<'a> {
    text: &'a [usize],
    /// The logarithm of its chance.
    sure: f32,
    /// What people say alone is a part of it: "no la envía", "abre para ellos".
    has_alone: bool,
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
    let is_there = |counts: fn(Kind, bool) -> bool| {
        let mut languages = known.languages.iter();
        languages.any(|language| language.orders.is_one_in(text, counts))
    };
    let is_right = is_there(|kind, is_all| match kind {
        Kind::Alone => is_all,
        Kind::Unique | Kind::App => true,
        Kind::Begins | Kind::Unexpected => false,
    });
    if text.is_empty() || text.len() > SHORT || is_right {
        return Ok(None);
    }
    let heard = Heard {
        text,
        sure,
        has_alone: is_there(|kind, _| kind == Kind::Alone),
        has_verb: is_there(|kind, _| kind.only_begins()),
        has_their_word: known.words.is_one_in(text, |_, _| true),
        words: known.words,
    };
    let (mut best, mut most) = (None, sure);
    let mut drafts = vec![];
    for language in known.languages {
        for order in heard.could_be(language, begun) {
            drafts.extend(order.on(most, steps)?);
        }
    }
    let last = steps.reads + TOKENS;
    while steps.reads < last
        && let Some(next) = the_best_so_far(&drafts, most)
    {
        let longer = drafts.swap_remove(next).on(most, steps)?.into_iter();
        for draft in longer.filter(|draft| !heard.goes_round(draft)) {
            if draft.piece != known.end {
                drafts.push(draft);
            } else if heard.can_be(&draft) {
                (best, most) = (Some(draft.written().to_vec()), draft.hope());
            }
        }
    }
    Ok(best)
}

/// Which of those goes on that can still be worth more than `most`.
fn the_best_so_far<Past>(drafts: &[Draft<Past>], most: f32) -> Option<usize> {
    let hopeful = drafts.iter().enumerate().filter(|(_, draft)| draft.hope() > most);
    let best = hopeful.max_by(|(_, one), (_, other)| one.so_far().total_cmp(&other.so_far()));
    best.map(|(at, _)| at)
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
            Kind::Alone => !self.has_alone && !self.has_their_word,
            Kind::Unique | Kind::App => true,
            Kind::Begins | Kind::Unexpected => !self.has_alone && !self.has_verb,
        };
        orders.begin(0).filter(counts).map(|order| Draft {
            orders,
            tokens: vec![],
            step: begun.clone(),
            piece: language.token,
            place: order,
            is_whole: false,
            sure: 0.0,
            worth: self.worth(orders, order),
        })
    }

    fn worth(&self, orders: &OwnWords, order: Place) -> f32 {
        let worth = orders.worth_instead_of(order, self.text);
        match orders.kind(order) {
            Kind::Unique | Kind::App | Kind::Unexpected => worth,
            Kind::Alone | Kind::Begins => worth - (LOST - self.sure).max(0.0),
        }
    }

    /// Nobody said so much more than what was heard.
    fn goes_round<Past>(&self, draft: &Draft<Past>) -> bool {
        draft.written().len() >= self.text.len() + draft.orders.letters(draft.place)
    }

    /// What only begins an order is none by itself, and no word of theirs is
    /// lost for it.
    fn can_be<Past>(&self, draft: &Draft<Past>) -> bool {
        let (orders, written) = (draft.orders, draft.written());
        !orders.kind(draft.place).only_begins()
            || orders.goes_on(draft.place, written)
                && (!self.has_their_word || self.words.is_one_in(written, |_, _| true))
    }
}

impl<Past> Draft<'_, Past> {
    /// What it can be worth at most: no token makes it surer.
    fn hope(&self) -> f32 {
        self.sure + self.worth
    }

    /// The part of its worth counts that is written: an order that is worth much
    /// has much hope before anybody knows whether they said anything like it.
    fn so_far(&self) -> f32 {
        self.sure + self.worth * self.orders.share(self.place)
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
    use super::{SHORT, TOKENS};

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
        for english in [&[SUPER][..], &[DOT], &[SU, PER].repeat(SHORT / 2)] {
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
        let next = |then: usize, less: f32| {
            move |after: &[usize]| match after {
                [] => vec![(ENGLISH, 9.0)],
                // About 1.9 less at each of these.
                [ENGLISH] => vec![(SU, 1.0)],
                [ENGLISH, SU] => vec![(PER, 1.0)],
                [SPANISH] => vec![(OPEN, 20.0), (STAGE, 20.0 - less)],
                [SPANISH, OPEN] | [SPANISH, OPEN, _] => vec![(SU, 0.1)],
                [SPANISH, STAGE] => vec![(then, 20.0)],
                _ => vec![(END, 20.0)],
            }
        };
        let heard = |order, then, less| with_orders([&[], &[order]], &[], 99, next(then, less)).0;
        assert_eq!(heard("stage", END, 4.0), [STAGE]);
        assert_eq!(heard("stage", END, 5.0), [SU, PER]);
        // Next to that text, one about an app only has to be likelier, and so has one
        // that the model does not expect.
        for (order, enough, too_little) in [("stage super", 10.5, 11.0), ("stage…?", 8.0, 8.5)] {
            assert_eq!(heard(order, SUPER, enough), [STAGE, SUPER], "{order}");
            assert_eq!(heard(order, SUPER, too_little), [SU, PER], "{order}");
        }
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
        assert_eq!(heard("stage super", 6.9), [STAGE, SUPER]);
        assert_eq!(heard("stage super", 7.1), [STAY, SUPER]);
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

    /// "Con la radio" is what people say to each other.
    #[test]
    fn what_the_model_hardly_expects_is_worth_the_same_whatever_is_wrong() {
        for wrong in [STAY, SUPER] {
            let next = |less: f32| {
                in_spanish(move |after| match after {
                    [] => vec![(wrong, 20.0), (STAGE, 20.0 - less)],
                    [_] => vec![(A_BASE, 20.0)],
                    _ => vec![(END, 20.0)],
                })
            };
            let heard = |less| with_orders([&[], &["stage…?"]], &[], 99, next(less));
            assert_eq!(heard(4.4).0, [STAGE, A_BASE]);
            assert_eq!(heard(4.6).0, [wrong, A_BASE]);
            assert_eq!(heard(-1.0), written(&[], 99, next(-1.0)), "it is there already");
        }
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
            [STAGE] => vec![(SUPER, 20.0), (SUPA, 18.0), (A_BASE, 16.0)],
            _ => vec![(END, 20.0)],
        });
        let (_, of_text) = written(&[], 99, &next);
        for orders in [
            ["stage base", "stage super", "stage supabase"],
            ["stage supabase", "stage super", "stage base"],
        ] {
            let (text, read) = with_orders([&[], &orders], &[], 99, &next);
            assert_eq!(text, [STAGE, SUPER]);
            assert_eq!(read[of_text.len()..], [&[SPANISH, STAGE][..], &[SPANISH, STAGE, SUPER]]);
        }
    }

    #[test]
    fn the_order_that_fits_best_so_far_goes_on_first() {
        let next = in_spanish(|after| match after {
            [] => vec![(OPEN, 20.0), (STAGE, 19.0), (STAY, 17.5)],
            [STAGE] => vec![(SU, 20.0), (SUPA, 18.0)],
            [STAGE, SUPA] => vec![(BASE, 20.0)],
            _ => vec![(END, 20.0)],
        });
        let (_, of_text) = written(&[], 99, &next);
        let (text, read) = with_orders([&[], &["stay base", "stage supabase"]], &[], 99, &next);
        assert_eq!(text, [STAGE, SUPA, BASE]);
        let of_orders = &read[of_text.len()..];
        let right = [
            &[SPANISH, STAGE][..],
            &[SPANISH, STAGE, SUPA],
            &[SPANISH, STAGE, SUPA, BASE],
        ];
        assert_eq!(of_orders[..3], right, "though less can still come of it");
        assert_eq!(of_orders[3], [SPANISH, STAY]);
    }

    /// Nobody waits longer for it.
    #[test]
    fn after_so_many_tokens_the_best_order_so_far_is_taken() {
        let endless = "stay".to_owned() + &" super base".repeat(9);
        let next = in_spanish(|after| match after {
            [] => vec![(OPEN, 20.0), (STAGE, 19.0), (STAY, 18.0)],
            [STAGE] => vec![(SU, 20.0), (SUPER, 18.0)],
            [STAY, rest @ ..] => vec![([SUPER, A_BASE][rest.len() % 2], 20.0)],
            _ => vec![(END, 20.0)],
        });
        let (_, of_text) = written(&[], 99, &next);
        let (text, read) = with_orders([&[], &["stage super", &endless]], &[], 99, &next);
        assert_eq!(text, [STAGE, SUPER]);
        assert_eq!(read.len(), of_text.len() + TOKENS);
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
            ("they say more", &[SU; SHORT + 1][..], ""),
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

    /// "Para" is in "abre para ellos desktop".
    #[test]
    fn a_text_with_an_order_inside_of_it_may_be_about_an_app() {
        let next = |english| {
            move |after: &[usize]| match after {
                [] => vec![(ENGLISH, 9.0)],
                [ENGLISH, rest @ ..] if rest.len() < 2 => vec![([STAGE, english][rest.len()], 20.0)],
                [SPANISH] => vec![(OPEN, 20.0), (STAY, 20.0), (SUPER, 17.0)],
                [SPANISH, SUPER] => vec![(A_BASE, 20.0)],
                _ => vec![(END, 20.0)],
            }
        };
        let heard = |orders: &[&str], english| with_orders([&[], orders], &[], 99, next(english));
        assert_eq!(heard(&["stage", "super base"], PER).0, [SUPER, A_BASE]);
        assert_eq!(heard(&["stage", "stay"], PER).0, [STAGE, PER], "but not another one");
        // Where it is all of the text, that is right.
        let as_it_is = written(&[], 99, next(DOT));
        assert_eq!(heard(&["stage", "super base"], DOT), as_it_is);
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
