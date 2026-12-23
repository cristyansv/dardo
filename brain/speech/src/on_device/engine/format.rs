//! What the export of a model says about itself: what the decoder reads before it
//! writes, and how much of a recording it can take at once.

use std::collections::HashMap;

use serde::Deserialize;

use super::Hints;
use super::mel::HOP;
use super::orders::orders;
use super::own_words::OwnWords;
use super::pieces::Pieces;
use super::surest::Language;
use super::unheard::Unheard;

/// `manifest.json`
#[derive(Deserialize)]
pub(super) struct Format {
    pub dither: f32,
    max_chunk_samples: usize,
    boundary_search_samples: usize,
    energy_window_samples: usize,
    pub eos_token_id: usize,
    pub max_length: usize,
    prompts: HashMap<String, Prompts>,
}

#[derive(Deserialize)]
struct Prompts {
    /// Asks for every word as it was said, not for a cleaned-up text.
    verbatim: Vec<usize>,
}

/// What the decoder reads before it writes.
#[derive(Debug, PartialEq)]
pub(super) struct Prompt<'a> {
    /// The same for every language.
    pub beginning: Vec<usize>,
    /// The last token is the language, one of these, each with its code.
    languages: Vec<(&'a str, usize)>,
}

impl Prompt<'_> {
    pub fn languages<'a>(&self, hints: &Hints, pieces: &'a Pieces, unheard: &Unheard) -> Vec<Language<'a>> {
        let languages = self.languages.iter().map(|(code, token)| Language {
            token: *token,
            orders: OwnWords::orders(&orders(code, &hints.apps), pieces, |text| unheard.chance(*token, text)),
        });
        languages.collect()
    }
}

impl Format {
    pub fn prompt<'a>(&self, languages: &[&'a str]) -> Option<Prompt<'a>> {
        let of = |code: &'a str| Some((code, self.prompts.get(code)?.verbatim.split_last()?));
        let mut known: Vec<_> = languages.iter().filter_map(|code| of(code)).collect();
        if known.is_empty() {
            // It finds out by itself.
            known.push(of("auto")?);
        }
        let (_, (_, beginning)) = known[0];
        Some(Prompt {
            beginning: beginning.to_vec(),
            languages: known.iter().map(|(code, (last, _))| (*code, **last)).collect(),
        })
    }

    /// The recording in parts the model can take, cut at the quietest moment
    /// near the end of each. Parts with nothing in them are left out: from
    /// silence the model writes words nobody said.
    pub fn parts<'a>(&self, mut wave: &'a [f32]) -> Vec<&'a [f32]> {
        let mut parts = vec![];
        while !wave.is_empty() {
            let (part, rest) = wave.split_at(self.cut(wave));
            parts.push(part);
            wave = rest;
        }
        parts.retain(|part| part.len() >= 2 * HOP && part.iter().any(|x| *x != 0.0));
        parts
    }

    fn cut(&self, wave: &[f32]) -> usize {
        if wave.len() <= self.max_chunk_samples {
            return wave.len();
        }
        let from = self.max_chunk_samples - self.boundary_search_samples;
        let window = self.energy_window_samples;
        let energy = |samples: &[f32]| samples.iter().map(|x| x * x).sum::<f32>();
        let quietest = wave[from..self.max_chunk_samples]
            .chunks_exact(window)
            .map(energy)
            .enumerate()
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(0, |(i, _)| i);
        from + quietest * window + window / 2
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format() -> Format {
        serde_json::from_str(
            r#"{"dither": 0, "max_chunk_samples": 1000, "boundary_search_samples": 400, "energy_window_samples": 100,
                "eos_token_id": 3, "max_length": 9, "more": "is ignored", "prompts": {
                    "es": {"verbatim": [7, 4, 169], "clean": [7, 5, 169]}, "en": {"verbatim": [7, 4, 62]},
                    "auto": {"verbatim": [7, 4, 21]}}}"#,
        )
        .unwrap()
    }

    #[test]
    fn a_prompt_asks_for_every_language_the_user_may_speak() {
        for (languages, tokens) in [
            (&["en", "es"][..], &[("en", 62), ("es", 169)][..]),
            (&["es"], &[("es", 169)]),
            (&["sv", "en"], &[("en", 62)]),
            (&["sv"], &[("auto", 21)]),
            (&[], &[("auto", 21)]),
        ] {
            let prompt = format().prompt(languages).unwrap();
            assert_eq!((&prompt.beginning[..], &prompt.languages[..]), (&[7, 4][..], tokens));
        }
    }

    #[test]
    fn a_long_recording_is_cut_where_it_is_quiet() {
        let format = format();
        let lengths = |wave: &[f32]| format.parts(wave).iter().map(|part| part.len()).collect::<Vec<_>>();
        let mut wave = [0.5; 2400];
        assert_eq!(lengths(&wave[..1000]), [1000]);
        wave[810..880].fill(0.1);
        assert_eq!(lengths(&wave), [850, 650, 900]);
        // Silence and scraps are left out.
        assert_eq!(lengths(&[0.0; 1000]), [0usize; 0]);
        assert_eq!(lengths(&wave[..1100]), [850]);
    }
}
