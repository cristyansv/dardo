//! Writes what was heard in each language the user may be speaking, and keeps
//! the text the model is surest of. A model that has to find the language by
//! itself takes a short "Sí." for Chinese or for a cough, and one that is told
//! a single language writes the other one badly.

use super::runtime::highest;

/// Where a decoder stands after the tokens so far.
pub(super) struct Step<Past> {
    /// How well each token would come next.
    pub scores: Vec<f32>,
    /// What it keeps of the tokens so far.
    pub past: Past,
}

/// When a text is over.
pub(super) struct End {
    /// The token that says so.
    pub token: usize,
    /// It goes round in circles: so many tokens without that one.
    pub longest: usize,
}

/// The tokens of the surest text. In `begun` the decoder has read all but the
/// language; `read` gives it one more token.
pub(super) fn surest<Past>(
    begun: &Step<Past>,
    languages: &[usize],
    end: &End,
    mut read: impl FnMut(usize, &Past) -> ort::Result<Step<Past>>,
) -> ort::Result<Vec<usize>> {
    let mut languages = languages.to_vec();
    // The one it takes it for comes first, so that the others are given up soon.
    languages.sort_by(|a, b| begun.scores[*b].total_cmp(&begun.scores[*a]));
    let mut best = (f32::NEG_INFINITY, vec![]);
    for language in languages {
        let mut step = read(language, &begun.past)?;
        let (mut sure, mut tokens) = (0.0, vec![]);
        loop {
            let next = highest(&step.scores);
            // Each token can only make the text less sure.
            sure += chance(&step.scores, next);
            if sure <= best.0 {
                break;
            }
            if next == end.token || tokens.len() == end.longest {
                best = (sure, tokens);
                break;
            }
            tokens.push(next);
            step = read(next, &step.past)?;
        }
    }
    Ok(best.1)
}

/// How likely the token with the highest score is, as a logarithm: from 0,
/// which is certain, down.
fn chance(scores: &[f32], highest: usize) -> f32 {
    let highest = scores[highest];
    -scores.iter().map(|score| (score - highest).exp()).sum::<f32>().ln()
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    const END: usize = 0;
    const SPANISH: usize = 1;
    const ENGLISH: usize = 2;

    /// The scores of ten tokens, with the next one so far above the others.
    fn sure(next: usize, by: f32) -> Vec<f32> {
        let mut scores = vec![0.0; 10];
        scores[next] = by;
        scores
    }

    /// What a decoder writes after each language, with how sure it is of each
    /// token: the text, and what was read for it.
    fn written(likely: usize, texts: &[(usize, &[(usize, f32)])], longest: usize) -> (Vec<usize>, Vec<Vec<usize>>) {
        let begun = Step {
            scores: sure(likely, 1.0),
            past: vec![],
        };
        let languages: Vec<usize> = texts.iter().map(|(language, _)| *language).collect();
        let reads = RefCell::new(vec![]);
        let read = |token, past: &Vec<usize>| {
            let past = [&past[..], &[token]].concat();
            reads.borrow_mut().push(past.clone());
            let (_, text) = texts.iter().find(|(language, _)| *language == past[0]).unwrap();
            let (next, by) = text.get(past.len() - 1).copied().unwrap_or((END, 9.0));
            Ok(Step {
                scores: sure(next, by),
                past,
            })
        };
        let end = End { token: END, longest };
        let text = surest(&begun, &languages, &end, read).unwrap();
        (text, reads.take())
    }

    #[test]
    fn the_surest_text_is_kept_whatever_it_took_the_language_for() {
        let si: (usize, &[(usize, f32)]) = (SPANISH, &[(5, 6.0)]);
        let hmm: (usize, &[(usize, f32)]) = (ENGLISH, &[(7, 4.0), (8, 6.0)]);
        for likely in [SPANISH, ENGLISH] {
            for texts in [[si, hmm], [hmm, si]] {
                assert_eq!(written(likely, &texts, 9).0, [5]);
            }
        }
        // One of them alone is written as it is.
        assert_eq!(written(SPANISH, &[hmm], 9).0, [7, 8]);
    }

    #[test]
    fn a_text_is_given_up_when_another_one_is_surer() {
        let spanish: (usize, &[(usize, f32)]) = (SPANISH, &[(5, 9.0), (6, 9.0)]);
        let english: (usize, &[(usize, f32)]) = (ENGLISH, &[(7, 9.0), (8, 1.0), (9, 9.0)]);
        let (text, read) = written(SPANISH, &[english, spanish], 9);
        assert_eq!(text, [5, 6]);
        let of_english = [vec![ENGLISH], vec![ENGLISH, 7]];
        assert_eq!(read[..3], [vec![SPANISH], vec![SPANISH, 5], vec![SPANISH, 5, 6]]);
        assert_eq!(read[3..], of_english, "the language it takes it for comes first");
    }

    #[test]
    fn a_text_without_an_end_is_cut() {
        let circles: (usize, &[(usize, f32)]) = (SPANISH, &[(5, 9.0), (6, 9.0), (5, 9.0), (6, 9.0), (5, 9.0)]);
        assert_eq!(written(SPANISH, &[circles], 3).0, [5, 6, 5]);
    }

    #[test]
    fn a_chance_is_what_the_scores_say_of_it() {
        assert_eq!(chance(&[2.0, -1e9, -1e9], 0), 0.0);
        let half = chance(&[-1e9, 100.0, 100.0], 1);
        assert!((half.exp() - 0.5).abs() < 1e-6, "{half}");
    }
}
