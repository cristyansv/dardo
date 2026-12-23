//! What a decoder reads, one token after the other.

use std::collections::HashMap;
use std::rc::Rc;

use super::runtime::highest;

/// What is longer than this is not read twice, and to keep it would take much
/// memory: each step has all that the decoder knows of the tokens before it.
const SHORT: usize = 16;

/// Reads one token after the other, and says how well each would come next.
pub(super) trait Decode {
    /// What it keeps of the tokens it has read.
    type Past;

    fn read(&mut self, token: usize, past: &Self::Past) -> ort::Result<Step<Self::Past>>;

    /// What it had kept before it read the last ones, which are so many.
    fn before(&self, past: &Self::Past, last: usize) -> ort::Result<Self::Past>;

    /// The logarithm of the chance that these tokens come after that step.
    fn chance(&mut self, step: &Step<Self::Past>, tokens: &[usize]) -> ort::Result<f32> {
        let [next, others @ ..] = tokens else { return Ok(0.0) };
        let chance = step.chance(*next);
        if others.is_empty() {
            return Ok(chance);
        }
        let step = self.read(*next, &step.past)?;
        Ok(chance + self.chance(&step, others)?)
    }
}

/// Where a decoder stands after the tokens so far.
pub(super) struct Step<Past> {
    /// How well each token would come next.
    scores: Vec<f32>,
    /// The likeliest one.
    pub first: usize,
    /// The logarithm of its chance: 0 is certain.
    sure: f32,
    pub past: Past,
}

impl<Past> Step<Past> {
    /// Where it has read nothing there are no scores.
    pub fn new(scores: Vec<f32>, past: Past) -> Step<Past> {
        let first = highest(&scores);
        let share = |highest: &f32| scores.iter().map(|score| (score - highest).exp()).sum::<f32>();
        let sure = scores.get(first).map_or(0.0, |highest| -share(highest).ln());
        Step {
            scores,
            first,
            sure,
            past,
        }
    }

    /// The logarithm of the chance that this token comes next.
    pub fn chance(&self, token: usize) -> f32 {
        self.sure + self.scores[token] - self.scores[self.first]
    }
}

/// A decoder that reads what is short only once: many orders begin alike, and
/// some as the text does.
pub(super) struct Steps<'a, D: Decode> {
    pub decoder: &'a mut D,
    /// Where it stands after these tokens.
    read: HashMap<Vec<usize>, Rc<Step<D::Past>>>,
    /// So many tokens it has read here.
    pub reads: usize,
}

impl<'a, D: Decode> Steps<'a, D> {
    pub fn new(decoder: &'a mut D) -> Steps<'a, D> {
        Steps {
            decoder,
            read: HashMap::new(),
            reads: 0,
        }
    }

    /// Reads this token after those with which it came to `step`.
    pub fn after(&mut self, tokens: &[usize], step: &Step<D::Past>, token: usize) -> ort::Result<Rc<Step<D::Past>>> {
        let tokens = [tokens, &[token]].concat();
        if let Some(step) = self.read.get(&tokens) {
            return Ok(step.clone());
        }
        let step = Rc::new(self.decoder.read(token, &step.past)?);
        self.reads += 1;
        if tokens.len() <= SHORT {
            self.read.insert(tokens, step.clone());
        }
        Ok(step)
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;

    #[test]
    fn a_chance_is_what_the_scores_say_of_it() {
        let step = |scores: &[f32]| Step::new(scores.to_vec(), ());
        assert_eq!(step(&[2.0, -1e9, -1e9]).chance(0), 0.0);
        let half = step(&[-1e9, 100.0, 100.0]);
        assert_eq!((half.first, half.chance(2)), (1, half.chance(1)));
        assert!((half.chance(1).exp() - 0.5).abs() < 1e-6);
    }

    #[test]
    fn several_tokens_are_as_likely_as_each_after_the_others() {
        let next = |after: &[usize]| match after {
            [] => vec![(SU, 20.0), (STAY, 20.0)],
            [SU] => vec![(PER, 20.0)],
            _ => vec![(BASE, 20.0), (DOT, 20.0)],
        };
        for (tokens, likely, read) in [
            (&[SU, PER, BASE][..], 0.25, &[&[SU][..], &[SU, PER]][..]),
            (&[STAY], 0.5, &[]),
            (&[], 1.0, &[]),
        ] {
            let (chance, reads) = chance(tokens, next);
            assert!((chance.exp() - likely).abs() < 1e-3, "{tokens:?}: {chance}");
            assert_eq!(reads, read, "nothing comes after the last one");
        }
    }
}
