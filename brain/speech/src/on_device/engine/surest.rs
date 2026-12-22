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

use std::rc::Rc;

use super::own_words::{OwnWords, Place};
use super::runtime::highest;

/// So many ways to write a word are tried in one place: the first pieces that
/// come next the most likely.
const WAYS: usize = 2;

/// Reads one token after the other, and says how well each would come next.
pub(super) trait Decode {
    /// What it keeps of the tokens it has read.
    type Past;

    fn read(&mut self, token: usize, past: &Self::Past) -> ort::Result<Step<Self::Past>>;

    /// What it had kept before it read the last ones, which are so many.
    fn before(&self, past: &Self::Past, last: usize) -> ort::Result<Self::Past>;
}

/// Where a decoder stands after the tokens so far.
pub(super) struct Step<Past> {
    /// How well each token would come next.
    pub scores: Vec<f32>,
    pub past: Past,
}

/// What is known before a recording is written down.
pub(super) struct Known<'a> {
    /// The tokens of the languages the user may be speaking.
    pub languages: &'a [usize],
    pub words: &'a OwnWords<'a>,
    /// The token that ends a text.
    pub end: usize,
    /// It goes round in circles: so many tokens without that one.
    pub longest: usize,
}

/// A text that is being written.
struct Draft<Past> {
    tokens: Vec<usize>,
    /// The logarithm of its chance.
    sure: f32,
    /// The word of the user that it is written for, until that is whole.
    word: Option<Place>,
    /// The token that the decoder has not read yet, and what it kept of those
    /// before it.
    unread: usize,
    past: Rc<Past>,
}

/// One that is written to its end.
struct Text<Past> {
    tokens: Vec<usize>,
    sure: f32,
    forks: Vec<Fork>,
    /// What the decoder kept of all its tokens.
    past: Rc<Past>,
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
}

impl Known<'_> {
    /// The tokens of the best text. In `begun` the decoder has read all but the
    /// language.
    pub fn best<D: Decode>(&self, begun: Step<D::Past>, decoder: &mut D) -> ort::Result<Vec<usize>> {
        let past = Rc::new(begun.past);
        let mut languages = self.languages.to_vec();
        // The one it takes it for comes first, so that the others are given up soon.
        languages.sort_by(|a, b| begun.scores[*b].total_cmp(&begun.scores[*a]));
        let mut best: Option<Text<D::Past>> = None;
        for language in languages {
            let draft = Draft {
                tokens: vec![],
                sure: 0.0,
                word: None,
                unread: language,
                past: past.clone(),
            };
            let than = best.as_ref().map_or(f32::NEG_INFINITY, |best| best.sure);
            best = self.write(draft, than, self.longest, decoder)?.or(best);
        }
        let Some(best) = best else { return Ok(vec![]) };
        Ok(self.with_their_words(best, decoder)?.tokens)
    }

    fn with_their_words<D: Decode>(&self, mut text: Text<D::Past>, decoder: &mut D) -> ort::Result<Text<D::Past>> {
        let mut from = 0;
        while from < text.tokens.len() {
            if let Some(tokens) = self.words.there(&text.tokens[from..]) {
                from += tokens;
                continue;
            }
            if let Some(better) = self.with_a_word_at(from, &text, decoder)? {
                // It has forks only after that word.
                text = better;
            }
            from += 1;
        }
        Ok(text)
    }

    /// The text with one of their words in the place of what begins with this
    /// token. `None`: nothing there is like one, or it is no gain.
    fn with_a_word_at<D: Decode>(
        &self,
        from: usize,
        text: &Text<D::Past>,
        decoder: &mut D,
    ) -> ort::Result<Option<Text<D::Past>>> {
        let there = &text.tokens[from..];
        let forks = text.forks.iter().filter(|fork| fork.place.from == from);
        let mut forks: Vec<_> = forks.filter(|fork| self.words.is_like(fork.place, there)).collect();
        forks.sort_by(|a, b| self.hope(b).total_cmp(&self.hope(a)));
        let (mut best, mut worth) = (None, text.sure);
        for fork in forks {
            if self.hope(fork) <= worth {
                break;
            }
            let draft = Draft {
                tokens: [&text.tokens[..fork.at], &[fork.piece]].concat(),
                sure: fork.sure,
                word: Some(fork.place),
                unread: fork.piece,
                past: Rc::new(decoder.before(&text.past, text.tokens.len() - fork.at)?),
            };
            let gain = self.words.worth(fork.place);
            // It only takes the place of something: whatever is longer goes
            // round in circles.
            let longest = text.tokens.len() + self.words.letters(fork.place);
            let new = self.write(draft, worth - gain, longest, decoder)?;
            if let Some(new) = new.filter(|new| new.tokens.len() < longest) {
                worth = new.sure + gain;
                best = Some(new);
            }
        }
        Ok(best)
    }

    /// What a text with this word can be worth at most: no token makes it surer.
    fn hope(&self, fork: &Fork) -> f32 {
        fork.sure + self.words.worth(fork.place)
    }

    /// Writes it to its end. `None`: it is not surer than `than`, or does not go
    /// on with its word.
    fn write<D: Decode>(
        &self,
        mut draft: Draft<D::Past>,
        than: f32,
        longest: usize,
        decoder: &mut D,
    ) -> ort::Result<Option<Text<D::Past>>> {
        let (mut under_way, mut forks) = (vec![], vec![]);
        loop {
            let step = decoder.read(draft.unread, &draft.past)?;
            draft.past = Rc::new(step.past);
            let first = highest(&step.scores);
            let sure = draft.sure + sureness(&step.scores, first);
            let with = |piece: usize| sure + step.scores[piece] - step.scores[first];
            let surer = |a: &(usize, Place), b: &(usize, Place)| step.scores[b.0].total_cmp(&step.scores[a.0]);
            let mut next = first;
            draft.word.take_if(|word| self.words.is_over(*word, first));
            if let Some(word) = draft.word {
                let Some((piece, place)) = self.words.on(word).min_by(surer) else {
                    return Ok(None);
                };
                (next, draft.word) = (piece, Some(place));
            } else {
                let at = draft.tokens.len();
                under_way.extend(self.words.begin(at));
                for word in &under_way {
                    let mut ways: Vec<_> = self.words.on(*word).filter(|(piece, _)| *piece != first).collect();
                    ways.sort_by(surer);
                    let fork = |(piece, place)| Fork {
                        at,
                        piece,
                        place,
                        sure: with(piece),
                    };
                    forks.extend(ways.into_iter().take(WAYS).map(fork));
                }
                let on = under_way.iter().flat_map(|word| self.words.on(*word));
                under_way = on
                    .filter(|(piece, _)| *piece == first)
                    .map(|(_, place)| place)
                    .collect();
            }
            draft.sure = with(next);
            if draft.sure <= than {
                return Ok(None);
            }
            if next == self.end || draft.tokens.len() == longest {
                forks.retain(|fork| self.hope(fork) > draft.sure);
                return Ok(Some(Text {
                    tokens: draft.tokens,
                    sure: draft.sure,
                    forks,
                    past: draft.past,
                }));
            }
            draft.tokens.push(next);
            draft.unread = next;
        }
    }
}

/// How sure the model is of the token with the highest score, as the logarithm
/// of its chance: 0 is certain.
fn sureness(scores: &[f32], highest: usize) -> f32 {
    let highest = scores[highest];
    -scores.iter().map(|score| (score - highest).exp()).sum::<f32>().ln()
}

#[cfg(test)]
mod tests {
    use super::super::own_words::Pieces;
    use super::super::vocabulary::Vocabulary;
    use super::*;

    const END: usize = 0;
    const SPANISH: usize = 1;
    const ENGLISH: usize = 2;
    const OPEN: usize = 3;
    const SUPER: usize = 4;
    const A_BASE: usize = 5;
    const SUPA: usize = 6;
    const BASE: usize = 7;
    const DOT: usize = 8;
    const STAGE: usize = 9;
    const S: usize = 10;
    const STAY: usize = 11;
    const SU: usize = 12;
    const PABASE: usize = 13;
    const PER: usize = 14;
    const PIECES: &str = "<end> 0\n<es> 1\n<en> 2\n▁Abre 3\n▁super 4\n▁base 5\n▁supa 6\nbase 7\n. 8\n▁stage 9\ns 10\n\
                          ▁stay 11\n▁su 12\npabase 13\nper 14\n▁S 15\n";

    /// How well tokens would come next: all others are at 0.
    type Next = Vec<(usize, f32)>;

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
            Step { scores, past }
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
    fn written(words: &[&str], longest: usize, next: impl Fn(&[usize]) -> Next) -> (Vec<usize>, Vec<Vec<usize>>) {
        let pieces = Pieces::new(&Vocabulary::from_lines(PIECES));
        let words: Vec<String> = words.iter().map(|word| word.to_string()).collect();
        let known = Known {
            languages: &[ENGLISH, SPANISH],
            words: &OwnWords::new(&words, &pieces),
            end: END,
            longest,
        };
        let mut script = Script { next, reads: vec![] };
        let text = known.best(script.after(vec![]), &mut script).unwrap();
        (text, script.reads)
    }

    /// In every other language than Spanish the model is lost.
    fn in_spanish(next: impl Fn(&[usize]) -> Next) -> impl Fn(&[usize]) -> Next {
        move |after| match after {
            [] => vec![(SPANISH, 9.0)],
            [SPANISH, rest @ ..] => next(rest),
            _ => vec![],
        }
    }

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

    #[test]
    fn a_chance_is_what_the_scores_say_of_it() {
        assert_eq!(sureness(&[2.0, -1e9, -1e9], 0), 0.0);
        let half = sureness(&[-1e9, 100.0, 100.0], 1);
        assert!((half.exp() - 0.5).abs() < 1e-6, "{half}");
    }
}
