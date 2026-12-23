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
}

impl<'a, D: Decode> Steps<'a, D> {
    pub fn new(decoder: &'a mut D) -> Steps<'a, D> {
        Steps {
            decoder,
            read: HashMap::new(),
        }
    }

    /// Reads this token after those with which it came to `step`.
    pub fn after(&mut self, tokens: &[usize], step: &Step<D::Past>, token: usize) -> ort::Result<Rc<Step<D::Past>>> {
        let tokens = [tokens, &[token]].concat();
        if let Some(step) = self.read.get(&tokens) {
            return Ok(step.clone());
        }
        let step = Rc::new(self.decoder.read(token, &step.past)?);
        if tokens.len() <= SHORT {
            self.read.insert(tokens, step.clone());
        }
        Ok(step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chance_is_what_the_scores_say_of_it() {
        let step = |scores: &[f32]| Step::new(scores.to_vec(), ());
        assert_eq!(step(&[2.0, -1e9, -1e9]).chance(0), 0.0);
        let half = step(&[-1e9, 100.0, 100.0]);
        assert_eq!((half.first, half.chance(2)), (1, half.chance(1)));
        assert!((half.chance(1).exp() - 0.5).abs() < 1e-6);
    }
}
