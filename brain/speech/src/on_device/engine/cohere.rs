//! Cohere Transcribe 2 Nano: an encoder over the whole recording, then a
//! decoder that writes one token at a time, in the language it is told.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use ort::memory::Allocator;
use ort::session::{RunOptions, Session, SessionInputValue, SessionOutputs};
use ort::value::{DynValue, Tensor, TensorRef, ValueType};
use serde::Deserialize;

use super::mel::{BANDS, HOP, Mel};
use super::noise::Noise;
use super::orders::orders;
use super::own_words::{OwnWords, Pieces};
use super::runtime::{open, open_encoder};
use super::surest::{Decode, Known, Language, Step};
use super::vocabulary::Vocabulary;
use super::{Engine, Hints, LoadError};

pub(super) struct Cohere {
    format: Format,
    words: Vocabulary,
    pieces: Pieces,
    mel: Mel,
    noise: Noise,
    encoder: Session,
    /// Turns what the encoder heard into what every step of the decoder reads.
    cache_init: Session,
    decoder: Decoder,
}

/// Writes one token at a time.
struct Decoder {
    session: Session,
    feeds: Vec<Feed>,
}

/// What one input of the decoder reads.
enum Feed {
    Token,
    Mask,
    /// Written by the step before: what it keeps of the tokens so far.
    Past(usize),
    /// The same in every step: what it keeps of the recording.
    Heard(usize),
}

/// A recording, as every step of the decoder reads it.
struct Heard {
    mask: DynValue,
    kept: Vec<DynValue>,
}

/// The decoder while it writes down one recording.
struct Writer<'a> {
    decoder: &'a mut Decoder,
    heard: &'a Heard,
    run: &'a RunOptions,
}

impl Cohere {
    pub fn load(folder: &Path) -> Result<Cohere, LoadError> {
        let graph = |name: &str| folder.join(name).join("model.onnx");
        let (cache_init, decoder) = (open(&graph("cache_init"))?, open(&graph("decoder"))?);
        let words = Vocabulary::from_tokenizer(&fs::read_to_string(folder.join("tokenizer.json"))?)?;
        Ok(Cohere {
            format: serde_json::from_str(&fs::read_to_string(folder.join("manifest.json"))?)?,
            pieces: Pieces::new(&words),
            words,
            mel: Mel::new(),
            noise: Noise::new(),
            encoder: open_encoder(&graph("encoder"))?,
            decoder: Decoder {
                feeds: feeds(&cache_init, &decoder)?,
                session: decoder,
            },
            cache_init,
        })
    }

    fn hear(&mut self, wave: &[f32], run: &RunOptions) -> ort::Result<Heard> {
        // The model was trained with a little noise under every recording.
        let noise = self.noise.series(wave.len() as u32);
        let wave: Vec<f32> = wave
            .iter()
            .zip(noise)
            .map(|(x, n)| x + self.format.dither * n)
            .collect();
        let rows = self.mel.rows(&wave);
        let count = rows.len() / BANDS;
        let mut mask = vec![true; count];
        mask[count - 1] = false; // the empty row
        let encoded = self.encoder.run_with_options(
            ort::inputs![
                "input_features" => Tensor::from_array(([1, count, BANDS], rows))?,
                "input.attention_mask" => Tensor::from_array(([1, count], mask))?,
            ],
            run,
        )?;
        let mut encoded = values(encoded);
        let (hidden, mask) = (encoded.next(), encoded.next());
        let (hidden, mask) = hidden
            .zip(mask)
            .ok_or_else(|| ort::Error::new("the encoder wrote nothing"))?;
        let kept = self.cache_init.run_with_options(ort::inputs![&hidden, &mask], run)?;
        let kept = values(kept).collect();
        Ok(Heard { mask, kept })
    }
}

impl Decode for Writer<'_> {
    type Past = Vec<DynValue>;

    fn read(&mut self, token: usize, past: &Vec<DynValue>) -> ort::Result<Step<Vec<DynValue>>> {
        let token = [token as i64];
        let token = TensorRef::from_array_view(([1usize, 1], &token[..]))?;
        let inputs: Vec<SessionInputValue> = self
            .decoder
            .feeds
            .iter()
            .map(|feed| match feed {
                Feed::Token => (&*token).into(),
                Feed::Mask => (&self.heard.mask).into(),
                Feed::Past(i) => (&past[*i]).into(),
                Feed::Heard(i) => (&self.heard.kept[*i]).into(),
            })
            .collect();
        let mut written = values(self.decoder.session.run_with_options(&inputs[..], self.run)?);
        let scores = written.next();
        let scores = scores.ok_or_else(|| ort::Error::new("the decoder wrote nothing"))?;
        Ok(Step {
            scores: scores.try_extract_tensor()?.1.to_vec(),
            past: written.collect(),
        })
    }

    fn before(&self, past: &Vec<DynValue>, last: usize) -> ort::Result<Vec<DynValue>> {
        let before = |kept: &DynValue| {
            let (shape, kept) = kept.try_extract_tensor::<f32>()?;
            let (shape, kept) = without_the_last(shape, kept, last);
            Ok(Tensor::from_array((shape, kept))?.into_dyn())
        };
        past.iter().map(before).collect()
    }
}

impl Engine for Cohere {
    fn transcribe(&mut self, wave: &[f32], hints: &Hints, run: &RunOptions) -> ort::Result<String> {
        let prompt = self.format.prompt(&hints.languages);
        let prompt = prompt.ok_or_else(|| ort::Error::new("it has no prompt for this language"))?;
        let mut texts = vec![];
        for part in self.format.parts(wave) {
            let heard = self.hear(part, run)?;
            let mut begun = Step {
                scores: vec![],
                past: empty_past(&self.decoder.session)?,
            };
            let mut writer = Writer {
                decoder: &mut self.decoder,
                heard: &heard,
                run,
            };
            for token in &prompt.beginning {
                begun = writer.read(*token, &begun.past)?;
            }
            let language = |(code, token): &(&str, usize)| Language {
                token: *token,
                orders: OwnWords::orders(&orders(code, &hints.apps), &self.pieces),
            };
            let known = Known {
                languages: &prompt.languages.iter().map(language).collect::<Vec<_>>(),
                words: &OwnWords::new(&hints.words, &self.pieces),
                end: self.format.eos_token_id,
                longest: self.format.max_length - prompt.beginning.len() - 1,
            };
            texts.push(self.words.text(&known.best(begun, &mut writer)?));
        }
        texts.retain(|text| !text.is_empty());
        Ok(texts.join(" "))
    }
}

/// What a graph wrote, in its order.
fn values(outputs: SessionOutputs) -> impl Iterator<Item = DynValue> {
    outputs.into_iter().map(|(_, value)| value)
}

/// Which input of the decoder reads what, by its name.
fn feeds(cache_init: &Session, decoder: &Session) -> Result<Vec<Feed>, LoadError> {
    let feed = |name: &str| match name {
        "decoder_input_ids" => Some(Feed::Token),
        "encoder_outputs.attention_mask" => Some(Feed::Mask),
        name => {
            let name = name.strip_prefix("input.")?;
            let written = |by: &Session, name: &str| by.outputs().iter().position(|o| o.name() == name);
            // The decoder's first output is not kept: the scores.
            let past = written(decoder, &format!("output.{name}")).map(|i| Feed::Past(i - 1));
            past.or_else(|| written(cache_init, name).map(Feed::Heard))
        }
    };
    let names = decoder.inputs().iter().map(|input| input.name());
    names
        .map(|name| feed(name).ok_or_else(|| format!("the decoder asks for {name}").into()))
        .collect()
}

/// Before the first token the decoder has kept nothing.
fn empty_past(decoder: &Session) -> ort::Result<Vec<DynValue>> {
    let kept = decoder
        .outputs()
        .iter()
        .skip(1)
        .filter_map(|output| match output.dtype() {
            ValueType::Tensor { shape, .. } => Some([1, shape[1], 0, shape[3]]),
            _ => None,
        });
    kept.map(|shape| Ok(Tensor::<f32>::new(&Allocator::default(), shape)?.into_dyn()))
        .collect()
}

/// What the decoder kept of all tokens but the last ones, so many. It keeps
/// `[1, heads, tokens, size]` numbers, and those of a token never change.
fn without_the_last(shape: &[i64], kept: &[f32], last: usize) -> ([usize; 4], Vec<f32>) {
    let [_, heads, tokens, size] = [0, 1, 2, 3].map(|side| shape[side] as usize);
    let left = tokens - last;
    let of_each_head = kept.chunks(tokens * size).map(|kept| &kept[..left * size]);
    ([1, heads, left, size], of_each_head.collect::<Vec<_>>().concat())
}

/// What the export says about itself (`manifest.json`).
#[derive(Deserialize)]
struct Format {
    dither: f32,
    max_chunk_samples: usize,
    boundary_search_samples: usize,
    energy_window_samples: usize,
    eos_token_id: usize,
    max_length: usize,
    prompts: HashMap<String, Prompts>,
}

#[derive(Deserialize)]
struct Prompts {
    /// Asks for every word as it was said, not for a cleaned-up text.
    verbatim: Vec<usize>,
}

/// What the decoder reads before it writes.
#[derive(Debug, PartialEq)]
struct Prompt<'a> {
    /// The same for every language.
    beginning: Vec<usize>,
    /// The last token is the language, one of these, each with its code.
    languages: Vec<(&'a str, usize)>,
}

impl Format {
    fn prompt<'a>(&self, languages: &[&'a str]) -> Option<Prompt<'a>> {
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
    fn parts<'a>(&self, mut wave: &'a [f32]) -> Vec<&'a [f32]> {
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
    fn a_decoder_can_forget_the_last_tokens() {
        // Two heads, three tokens, two numbers for each.
        let kept: Vec<f32> = (0..12).map(|x| x as f32).collect();
        assert_eq!(
            without_the_last(&[1, 2, 3, 2], &kept, 1),
            ([1, 2, 2, 2], vec![0.0, 1.0, 2.0, 3.0, 6.0, 7.0, 8.0, 9.0])
        );
        assert_eq!(without_the_last(&[1, 2, 3, 2], &kept, 0), ([1, 2, 3, 2], kept));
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
