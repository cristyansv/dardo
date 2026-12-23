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
//! And a text of a word or two may be an order that was said alone, which it
//! knows badly: for "envíalo" it writes "India", "Yeah" or "MBL". So it is asked
//! how likely each order is for the same sound, and the best one takes the place
//! of the whole text when that is not much less than what it wrote. "Every
//! website" is "abre WhatsApp" in the same way.

use std::collections::HashMap;
use std::rc::Rc;

use super::own_words::{OwnWords, Place};
use super::runtime::highest;

/// So many ways to write a word are tried in one place: the first pieces that
/// come next the most likely.
const WAYS: usize = 2;
/// What it writes for an order that was said alone has no more tokens than this.
const SHORT: usize = 8;
/// When it is less sure than this of its best text, it was noise or half a word.
/// An order must be likely by itself then, and not only next to that: whoever
/// says "no lo envíes" and is cut off does not want anything sent.
const LOST: f32 = -1.0;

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

/// What could come next in a text.
struct Chances<'s> {
    scores: &'s [f32],
    /// The likeliest token.
    first: usize,
    /// The logarithm of the chance of the text with that one.
    sure: f32,
}

impl Chances<'_> {
    fn after(sure: f32, scores: &[f32]) -> Chances<'_> {
        let first = highest(scores);
        let sure = sure + sureness(scores, first);
        Chances { scores, first, sure }
    }

    /// The logarithm of the chance of the text with this piece.
    fn with(&self, piece: usize) -> f32 {
        self.sure + self.scores[piece] - self.scores[self.first]
    }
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
        languages.sort_by(|a, b| begun.scores[b.token].total_cmp(&begun.scores[a.token]));
        let mut best: Option<Text<D::Past>> = None;
        let mut begins = vec![];
        for language in languages {
            let step = Rc::new(decoder.read(language.token, &begun.past)?);
            let draft = Draft {
                tokens: vec![],
                sure: 0.0,
                word: None,
                step: step.clone(),
            };
            let than = best.as_ref().map_or(f32::NEG_INFINITY, |best| best.sure);
            best = self.write(draft, than, self.longest, decoder)?.or(best);
            begins.push((&language.orders, step));
        }
        let Some(best) = best else { return Ok(vec![]) };
        let best = self.with_their_words(best, decoder)?;
        let order = self.an_order_instead_of(&best, begins, decoder)?;
        Ok(order.unwrap_or(best.tokens))
    }

    fn with_their_words<D: Decode>(&self, mut text: Text<D::Past>, decoder: &mut D) -> ort::Result<Text<D::Past>> {
        let mut from = 0;
        while from < text.tokens.len() {
            let there = &text.tokens[from..];
            if let Some(tokens) = self.words.there(there) {
                from += tokens;
                continue;
            }
            // A word only takes the place of something like it.
            let forks = text.forks.iter().filter(|fork| fork.place.from == from);
            let forks = forks.filter(|fork| self.words.is_like(fork.place, there)).collect();
            let better = self.best_of(forks, &text, text.sure, text.tokens.len(), decoder)?;
            if let Some((better, _)) = better {
                // It has forks only after that word.
                text = better;
            }
            from += 1;
        }
        Ok(text)
    }

    /// An order in the place of a short text, which may be like nothing in it.
    /// `None`: there is one already, or none is worth more than the text.
    fn an_order_instead_of<D: Decode>(
        &self,
        text: &Text<D::Past>,
        begins: Vec<(&OwnWords, Rc<Step<D::Past>>)>,
        decoder: &mut D,
    ) -> ort::Result<Option<Vec<usize>>> {
        let is_heard = begins.iter().any(|(orders, _)| orders.is_one_in(&text.tokens));
        if is_heard || text.tokens.is_empty() || text.tokens.len() > SHORT {
            return Ok(None);
        }
        // Nobody says that alone, but it may be the name of an app.
        let has_their_word = self.words.is_one_in(&text.tokens);
        let (mut order, mut worth) = (None, text.sure.max(LOST));
        for (orders, step) in begins {
            let known = Known { words: orders, ..*self };
            let next = Chances::after(0.0, &step.scores);
            let counts = |order: &Place| !has_their_word || orders.is_one_of_a_kind(*order);
            let forks = orders.begin(0).filter(counts).flat_map(|order| {
                let worth = orders.worth_instead_of(order, &text.tokens);
                known.ways(order, 0, &next).map(move |fork| Fork { worth, ..fork })
            });
            let forks: Vec<Fork> = forks.collect();
            let mut decoder = Once {
                decoder: &mut *decoder,
                steps: HashMap::from([(vec![], step.clone())]),
            };
            let nothing = Text {
                tokens: vec![],
                sure: 0.0,
                forks: vec![],
                step: Rc::new(decoder.after(vec![])),
            };
            let better = known.best_of(forks.iter().collect(), &nothing, worth, text.tokens.len(), &mut decoder)?;
            if let Some((better, more)) = better {
                (order, worth) = (Some(better.tokens), more);
            }
        }
        Ok(order)
    }

    /// The best of the texts that go another way at one of these forks, and what
    /// it is worth. `None`: none is worth more than so much. It takes the place
    /// of so many tokens.
    fn best_of<D: Decode>(
        &self,
        mut forks: Vec<&Fork>,
        text: &Text<D::Past>,
        mut worth: f32,
        tokens: usize,
        decoder: &mut D,
    ) -> ort::Result<Option<(Text<D::Past>, f32)>> {
        forks.sort_by(|a, b| b.hope().total_cmp(&a.hope()));
        let mut best = None;
        for fork in forks {
            if fork.hope() <= worth {
                break;
            }
            let past = decoder.before(&text.step.past, text.tokens.len() - fork.at)?;
            let draft = Draft {
                tokens: [&text.tokens[..fork.at], &[fork.piece]].concat(),
                sure: fork.sure,
                word: Some(fork.place),
                step: Rc::new(decoder.read(fork.piece, &past)?),
            };
            // Whatever is longer than that goes round in circles.
            let longest = tokens + self.words.letters(fork.place);
            let new = self.write(draft, worth - fork.worth, longest, decoder)?;
            if let Some(new) = new.filter(|new| new.tokens.len() < longest) {
                worth = new.sure + fork.worth;
                best = Some((new, worth));
            }
        }
        Ok(best)
    }

    /// The likeliest ways to go on with a word after so many tokens.
    fn ways(&self, word: Place, at: usize, next: &Chances) -> impl Iterator<Item = Fork> {
        let fork = |(piece, place)| Fork {
            at,
            piece,
            place,
            sure: next.with(piece),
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
        decoder: &mut D,
    ) -> ort::Result<Option<Text<D::Past>>> {
        let (mut under_way, mut forks) = (vec![], vec![]);
        loop {
            let step = draft.step.clone();
            let next = Chances::after(draft.sure, &step.scores);
            let mut piece = next.first;
            draft.word.take_if(|word| self.words.is_over(*word, next.first));
            if let Some(word) = draft.word {
                let Some(way) = self.ways(word, 0, &next).next() else {
                    return Ok(None);
                };
                (piece, draft.word) = (way.piece, Some(way.place));
            } else {
                let at = draft.tokens.len();
                under_way.extend(self.words.begin(at));
                for word in &under_way {
                    let others = self.ways(*word, at, &next).filter(|way| way.piece != next.first);
                    forks.extend(others.take(WAYS));
                }
                let on = under_way.iter().flat_map(|word| self.words.on(*word));
                under_way = on
                    .filter(|(piece, _)| *piece == next.first)
                    .map(|(_, place)| place)
                    .collect();
            }
            draft.sure = next.with(piece);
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
            draft.tokens.push(piece);
            draft.step = Rc::new(decoder.read(piece, &step.past)?);
        }
    }
}

/// A decoder that reads everything once: many orders begin alike.
struct Once<'a, D: Decode> {
    decoder: &'a mut D,
    /// By all the tokens that were read for them.
    steps: HashMap<Vec<usize>, Rc<Step<D::Past>>>,
}

impl<D: Decode> Once<'_, D> {
    fn after(&self, tokens: Vec<usize>) -> Step<Vec<usize>> {
        Step {
            scores: self.steps[&tokens].scores.clone(),
            past: tokens,
        }
    }
}

impl<D: Decode> Decode for Once<'_, D> {
    type Past = Vec<usize>;

    fn read(&mut self, token: usize, past: &Vec<usize>) -> ort::Result<Step<Vec<usize>>> {
        let tokens = [&past[..], &[token]].concat();
        if !self.steps.contains_key(&tokens) {
            let step = self.decoder.read(token, &self.steps[past].past)?;
            self.steps.insert(tokens.clone(), Rc::new(step));
        }
        Ok(self.after(tokens))
    }

    fn before(&self, past: &Vec<usize>, last: usize) -> ort::Result<Vec<usize>> {
        Ok(past[..past.len() - last].to_vec())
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
    use super::super::orders::Order;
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
        with_orders([&[], &[]], words, longest, next)
    }

    /// The same for somebody who may also give these orders in English, or those
    /// in Spanish.
    fn with_orders(
        [english, spanish]: [&[&str]; 2],
        words: &[&str],
        longest: usize,
        next: impl Fn(&[usize]) -> Next,
    ) -> (Vec<usize>, Vec<Vec<usize>>) {
        let pieces = Pieces::new(&Vocabulary::from_lines(PIECES));
        // Those of several words are one of a kind here.
        let order = |words: &&str| Order {
            words: (*words).into(),
            is_one_of_a_kind: words.contains(' '),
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
        assert_eq!(
            with_orders([&[], &["stage super"]], &[], 99, next(4.9)).0,
            [STAGE, SUPER]
        );
        assert_eq!(
            with_orders([&[], &["stage super"]], &[], 99, next(5.1)).0,
            [STAY, SUPER]
        );
        assert_eq!(
            with_orders(IN_SPANISH, &[], 99, next(4.9)).0,
            [STAY, SUPER],
            "one alone"
        );
    }

    #[test]
    fn an_order_about_a_word_of_theirs_is_heard() {
        let next = in_spanish(|after| match after {
            [] => vec![(STAY, 20.0), (STAGE, 17.0)],
            [_] => vec![(SUPA, 20.0)],
            [_, SUPA] => vec![(BASE, 20.0)],
            _ => vec![(END, 20.0)],
        });
        let heard = |order| with_orders([&[], &[order]], &["Supabase"], 99, &next).0;
        assert_eq!(heard("stage supabase"), [STAGE, SUPA, BASE]);
        assert_eq!(heard("stage"), [STAY, SUPA, BASE], "it was not said alone");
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

    #[test]
    fn a_chance_is_what_the_scores_say_of_it() {
        assert_eq!(sureness(&[2.0, -1e9, -1e9], 0), 0.0);
        let half = sureness(&[-1e9, 100.0, 100.0], 1);
        assert!((half.exp() - 0.5).abs() < 1e-6, "{half}");
    }
}
