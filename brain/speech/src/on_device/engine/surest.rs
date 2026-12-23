//! Writes down what was heard, and keeps the text the model is surest of.
//!
//! It writes in each language the user may be speaking: a model that has to
//! find the language by itself takes a short "Sí." for Chinese or for a cough,
//! and one that is told a single language writes the other one badly.
//!
//! Then it looks for the user's own words. Where the text has something like
//! one of them, it is written once more from there on, with that word in its
//! place, and stays so when the word is worth more than the model is less sure
//! of it. A word only ever takes the place of something: if it were a gain
//! anywhere, a model that likes to repeat itself would write it without end.
//!
//! And a short text may be [an order](super::instead) that it knows badly.

use std::rc::Rc;

use super::instead::an_order_instead_of;
use super::own_words::{OwnWords, Place};
use super::steps::{Decode, Step, Steps};

/// So many ways to write a word are tried in one place: the first pieces that
/// come next the most likely.
const WAYS: usize = 2;

/// What is known before a recording is written down.
pub(super) struct Known<'a> {
    /// The ones the user may be speaking.
    pub languages: &'a [Language<'a>],
    pub words: &'a OwnWords<'a>,
    /// The token that ends a text.
    pub end: usize,
    /// It goes round in circles: so many tokens without that one.
    pub longest: usize,
}

pub(super) struct Language<'a> {
    /// After this token the model writes in it.
    pub token: usize,
    /// What people say alone in it.
    pub orders: OwnWords<'a>,
}

/// A text that is being written.
struct Draft<Past> {
    /// The one of the language comes first.
    tokens: Vec<usize>,
    /// The logarithm of its chance.
    sure: f32,
    /// The word of the user that it is written for, until that is whole.
    word: Option<Place>,
    /// Where the decoder stands after them.
    step: Rc<Step<Past>>,
}

/// One that is written to its end.
struct Text<Past> {
    tokens: Vec<usize>,
    sure: f32,
    forks: Vec<Fork>,
    /// Where the decoder stands after all its tokens.
    step: Rc<Step<Past>>,
}

/// Where a word of the user could begin or go on, and the text went another
/// way. It has only those that can still be better than it.
struct Fork {
    /// After so many tokens of the text.
    at: usize,
    piece: usize,
    /// The place in the word after this piece.
    place: Place,
    /// The logarithm of the chance of the text up to and with this piece.
    sure: f32,
    /// What the word is worth against that.
    worth: f32,
}

impl Fork {
    /// What a text with this word can be worth at most: no token makes it surer.
    fn hope(&self) -> f32 {
        self.sure + self.worth
    }
}

impl Known<'_> {
    /// The tokens of the best text. In `begun` the decoder has read all but the
    /// language.
    pub fn best<D: Decode>(&self, begun: Step<D::Past>, decoder: &mut D) -> ort::Result<Vec<usize>> {
        let mut languages: Vec<&Language> = self.languages.iter().collect();
        // The one it takes it for comes first, so that the others are given up soon.
        languages.sort_by(|a, b| begun.chance(b.token).total_cmp(&begun.chance(a.token)));
        let (begun, mut steps) = (Rc::new(begun), Steps::new(decoder));
        let mut best: Option<Text<D::Past>> = None;
        for language in languages {
            let draft = Draft {
                tokens: vec![language.token],
                sure: 0.0,
                word: None,
                step: steps.after(&[], &begun, language.token)?,
            };
            let than = best.as_ref().map_or(f32::NEG_INFINITY, |best| best.sure);
            best = self.write(draft, than, 1 + self.longest, &mut steps)?.or(best);
        }
        let Some(best) = best else { return Ok(vec![]) };
        let text = self.with_their_words(best, &mut steps)?;
        let tokens = &text.tokens[1..];
        let order = an_order_instead_of(tokens, text.sure, self, &begun, &mut steps)?;
        Ok(order.unwrap_or_else(|| tokens.to_vec()))
    }

    fn with_their_words<D: Decode>(&self, mut text: Text<D::Past>, steps: &mut Steps<D>) -> ort::Result<Text<D::Past>> {
        let mut from = 1;
        while from < text.tokens.len() {
            let there = &text.tokens[from..];
            if let Some(tokens) = self.words.there(there) {
                from += tokens;
                continue;
            }
            // A word only takes the place of something like it.
            let forks = text.forks.iter().filter(|fork| fork.place.from == from);
            let forks = forks.filter(|fork| self.words.is_like(fork.place, there)).collect();
            if let Some(better) = self.best_of(forks, &text, steps)? {
                // It has forks only after that word.
                text = better;
            }
            from += 1;
        }
        Ok(text)
    }

    /// The best of the texts that go another way at one of these forks. `None`:
    /// this one is surer than any of them is worth.
    fn best_of<D: Decode>(
        &self,
        mut forks: Vec<&Fork>,
        text: &Text<D::Past>,
        steps: &mut Steps<D>,
    ) -> ort::Result<Option<Text<D::Past>>> {
        forks.sort_by(|a, b| b.hope().total_cmp(&a.hope()));
        let (mut best, mut worth) = (None, text.sure);
        for fork in forks {
            if fork.hope() <= worth {
                break;
            }
            let past = steps.decoder.before(&text.step.past, text.tokens.len() - fork.at)?;
            let draft = Draft {
                tokens: [&text.tokens[..fork.at], &[fork.piece]].concat(),
                sure: fork.sure,
                word: Some(fork.place),
                step: Rc::new(steps.decoder.read(fork.piece, &past)?),
            };
            // Whatever is longer than that goes round in circles.
            let longest = text.tokens.len() + self.words.letters(fork.place);
            let new = self.write(draft, worth - fork.worth, longest, steps)?;
            if let Some(new) = new.filter(|new| new.tokens.len() < longest) {
                worth = new.sure + fork.worth;
                best = Some(new);
            }
        }
        Ok(best)
    }

    /// The likeliest ways to go on with a word after such a text.
    fn ways<Past>(&self, word: Place, draft: &Draft<Past>) -> impl Iterator<Item = Fork> {
        let fork = |(piece, place)| Fork {
            at: draft.tokens.len(),
            piece,
            place,
            sure: draft.sure + draft.step.chance(piece),
            worth: self.words.worth(place),
        };
        let mut ways: Vec<Fork> = self.words.on(word).map(fork).collect();
        ways.sort_by(|a, b| b.sure.total_cmp(&a.sure));
        ways.into_iter()
    }

    /// Writes it to its end. `None`: it is not surer than `than`, or does not go
    /// on with its word.
    fn write<D: Decode>(
        &self,
        mut draft: Draft<D::Past>,
        than: f32,
        longest: usize,
        steps: &mut Steps<D>,
    ) -> ort::Result<Option<Text<D::Past>>> {
        let (mut under_way, mut forks) = (vec![], vec![]);
        loop {
            let step = draft.step.clone();
            let mut piece = step.first;
            draft.word.take_if(|word| self.words.is_over(*word, step.first));
            if let Some(word) = draft.word {
                let Some(way) = self.ways(word, &draft).next() else {
                    return Ok(None);
                };
                (piece, draft.word) = (way.piece, Some(way.place));
            } else {
                under_way.extend(self.words.begin(draft.tokens.len()));
                for word in &under_way {
                    let others = self.ways(*word, &draft).filter(|way| way.piece != step.first);
                    forks.extend(others.take(WAYS));
                }
                let on = under_way.iter().flat_map(|word| self.words.on(*word));
                under_way = on
                    .filter(|(piece, _)| *piece == step.first)
                    .map(|(_, place)| place)
                    .collect();
            }
            draft.sure += step.chance(piece);
            if draft.sure <= than {
                return Ok(None);
            }
            if piece == self.end || draft.tokens.len() == longest {
                forks.retain(|fork| fork.hope() > draft.sure);
                return Ok(Some(Text {
                    tokens: draft.tokens,
                    sure: draft.sure,
                    forks,
                    step,
                }));
            }
            draft.step = steps.after(&draft.tokens, &step, piece)?;
            draft.tokens.push(piece);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;

    #[test]
    fn the_surest_text_is_kept_whatever_it_took_the_language_for() {
        let next = |likely| {
            move |after: &[usize]| match after {
                [] => vec![(likely, 1.0)],
                [SPANISH] => vec![(STAGE, 6.0)],
                [ENGLISH] => vec![(SUPER, 4.0)],
                [ENGLISH, SUPER] => vec![(BASE, 6.0)],
                _ => vec![(END, 9.0)],
            }
        };
        for likely in [SPANISH, ENGLISH] {
            assert_eq!(written(&[], 9, next(likely)).0, [STAGE]);
        }
    }

    #[test]
    fn a_text_is_given_up_when_another_one_is_surer() {
        let (text, read) = written(&[], 9, |after| match after {
            [] => vec![(SPANISH, 1.0)],
            [SPANISH] => vec![(OPEN, 9.0)],
            [SPANISH, OPEN] => vec![(STAGE, 9.0)],
            [ENGLISH] => vec![(SUPER, 9.0)],
            [ENGLISH, SUPER] => vec![(BASE, 1.0)],
            _ => vec![(END, 9.0)],
        });
        assert_eq!(text, [OPEN, STAGE]);
        let of_spanish = [vec![SPANISH], vec![SPANISH, OPEN], vec![SPANISH, OPEN, STAGE]];
        assert_eq!(read[..3], of_spanish, "the language it takes it for comes first");
        assert_eq!(read[3..], [vec![ENGLISH], vec![ENGLISH, SUPER]]);
    }

    #[test]
    fn a_text_without_an_end_is_cut() {
        let circles = |_: &[usize]| vec![(SUPER, 9.0)];
        assert_eq!(written(&[], 3, circles).0, [SUPER; 3]);
    }

    /// "Abre super base", or "Abre supa" so much less surely, and then "base".
    fn open_super_base(less: f32, base: f32) -> impl Fn(&[usize]) -> Next {
        in_spanish(move |after| match after {
            [] => vec![(OPEN, 20.0)],
            [OPEN] => vec![(SUPER, 20.0), (SUPA, 20.0 - less)],
            [OPEN, SUPER] => vec![(A_BASE, 20.0)],
            [OPEN, SUPA] => vec![(BASE, base), (DOT, 10.0)],
            _ => vec![(END, 20.0)],
        })
    }

    #[test]
    fn a_word_of_theirs_takes_the_place_of_what_is_like_it() {
        let next = open_super_base(4.0, 12.0);
        assert_eq!(written(&[], 9, &next).0, [OPEN, SUPER, A_BASE]);
        assert_eq!(written(&["Supabase"], 9, &next).0, [OPEN, SUPA, BASE]);
        assert_eq!(written(&["STAGE", "SUPA BASE"], 9, &next).0, [OPEN, SUPA, BASE]);
    }

    #[test]
    fn a_word_that_nobody_said_costs_nothing() {
        let next = open_super_base(15.0, 12.0);
        let (without, with) = (written(&[], 9, &next), written(&["Supabase"], 9, &next));
        assert_eq!(without, with);
    }

    #[test]
    fn a_word_that_is_like_nothing_they_said_is_not_tried() {
        let next = in_spanish(|after| match after {
            [] => vec![(OPEN, 20.0)],
            [OPEN] => vec![(SUPER, 20.0), (STAGE, 19.0)],
            [OPEN, SUPER] => vec![(A_BASE, 20.0)],
            _ => vec![(END, 20.0)],
        });
        let (without, with) = (written(&[], 9, &next), written(&["STAGE"], 9, &next));
        assert_eq!(without, with);
    }

    #[test]
    fn a_word_that_stands_there_is_not_written_twice() {
        let next = in_spanish(|after| match after {
            [] => vec![(OPEN, 20.0), (SUPA, 18.0)],
            [OPEN] => vec![(SUPA, 20.0)],
            [.., SUPA] => vec![(BASE, 20.0), (SUPA, 18.0)],
            _ => vec![(END, 20.0)],
        });
        let (without, with) = (written(&[], 9, &next), written(&["Supabase"], 9, &next));
        assert_eq!(without, with, "not in the place of \"Abre\" or \"base\" either");
    }

    /// Of a long word, half of the letters can be a short one before it.
    #[test]
    fn a_word_before_theirs_stays() {
        let next = in_spanish(|after| match after {
            [] => vec![(SU, 20.0), (SUPA, 17.0)],
            [SU] => vec![(SUPER, 20.0), (SUPA, 17.0)],
            [.., SUPER] => vec![(A_BASE, 20.0)],
            [.., SUPA] => vec![(BASE, 20.0)],
            _ => vec![(END, 20.0)],
        });
        assert_eq!(written(&[], 9, &next).0, [SU, SUPER, A_BASE]);
        assert_eq!(written(&["Supabase"], 9, next).0, [SU, SUPA, BASE]);
    }

    #[test]
    fn a_word_that_breaks_off_is_given_up() {
        let (text, read) = written(&["Supabase"], 9, open_super_base(6.0, 8.0));
        assert_eq!(text, [OPEN, SUPER, A_BASE]);
        assert_eq!(read.last().unwrap()[..], [SPANISH, OPEN, SUPA]);
    }

    #[test]
    fn a_word_goes_on_from_what_the_text_has_of_it() {
        let next = in_spanish(|after| match after {
            [] => vec![(SU, 20.0)],
            [SU] => vec![(PER, 20.0), (PABASE, 17.0)],
            _ => vec![(END, 20.0)],
        });
        let (text, read) = written(&["Supabase"], 9, next);
        assert_eq!(text, [SU, PABASE]);
        let of_the_text = [&[SPANISH][..], &[SPANISH, SU], &[SPANISH, SU, PER], &[ENGLISH]];
        assert_eq!(read[..4], of_the_text);
        assert_eq!(read[4..], [[SPANISH, SU, PABASE]], "only what is new is read");
    }

    #[test]
    fn a_word_is_tried_in_another_way_when_the_first_leads_nowhere() {
        let next = in_spanish(|after| match after {
            [] => vec![(SUPER, 20.0), (SU, 18.0), (SUPA, 17.0)],
            [SUPA] => vec![(BASE, 20.0)],
            _ => vec![(END, 20.0)],
        });
        assert_eq!(written(&["Supabase"], 9, next).0, [SUPA, BASE]);
    }

    #[test]
    fn the_likeliest_way_to_write_a_word_comes_first() {
        let next = in_spanish(|after| match after {
            [] => vec![(SUPER, 20.0), (SUPA, 18.0), (SU, 17.0)],
            [SUPA] => vec![(BASE, 20.0)],
            _ => vec![(END, 20.0)],
        });
        let (text, read) = written(&["Supabase"], 9, next);
        assert_eq!(text, [SUPA, BASE]);
        assert_eq!(
            read[3..],
            [vec![SPANISH, SUPA], vec![SPANISH, SUPA, BASE]],
            "the other one cannot be better"
        );
    }

    #[test]
    fn a_longer_word_is_another_one() {
        let next = |ending: f32| {
            in_spanish(move |after| match after {
                [] => vec![(OPEN, 20.0)],
                [OPEN] => vec![(STAY, 20.0), (STAGE, 17.0)],
                [OPEN, STAGE] => vec![(S, ending), (END, 10.0)],
                _ => vec![(END, 20.0)],
            })
        };
        assert_eq!(written(&["STAGE"], 9, next(5.0)).0, [OPEN, STAGE]);
        assert_eq!(
            written(&["STAGE"], 9, next(15.0)).0,
            [OPEN, STAY],
            "it would be \"stages\""
        );
    }

    #[test]
    fn a_text_goes_on_after_their_word_and_may_have_more_of_them() {
        let next = in_spanish(|after| match after {
            [.., SUPER] => vec![(A_BASE, 20.0)],
            [.., SUPA] => vec![(BASE, 20.0)],
            [_, _, _, _] => vec![(END, 20.0)],
            _ => vec![(SUPER, 20.0), (SUPA, 17.0)],
        });
        assert_eq!(written(&[], 9, &next).0, [SUPER, A_BASE, SUPER, A_BASE]);
        assert_eq!(written(&["Supabase"], 9, next).0, [SUPA, BASE, SUPA, BASE]);
    }

    /// Once it has written a word, this model likes to write it again.
    #[test]
    fn a_word_is_there_as_often_as_they_said_it() {
        let next = in_spanish(|after| match after {
            [] => vec![(STAY, 20.0), (STAGE, 18.0)],
            [.., STAY | STAGE] => vec![(DOT, 20.0)],
            _ => vec![(END, 20.0), (STAGE, 19.0)],
        });
        assert_eq!(written(&["STAGE"], 99, next).0, [STAGE, DOT]);
    }

    #[test]
    fn a_word_that_leads_round_in_circles_is_not_taken() {
        let next = in_spanish(|after| match after {
            [] => vec![(STAY, 20.0), (STAGE, 18.0)],
            [.., STAGE] => vec![(STAGE, 20.0)],
            _ => vec![(END, 20.0)],
        });
        let (text, read) = written(&["STAGE"], 99, next);
        assert_eq!(text, [STAY]);
        assert!(read.len() < 20, "it goes on for {} tokens", read.len());
    }
}
