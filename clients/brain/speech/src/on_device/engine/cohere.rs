//! Cohere Transcribe 2 Nano: an encoder over the whole recording, then a
//! decoder that writes one token at a time. It must be told the language.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use ort::memory::Allocator;
use ort::session::{RunOptions, Session, SessionInputValue};
use ort::value::{DynValue, Tensor, TensorRef, ValueType};
use serde::Deserialize;

use super::mel::{BANDS, HOP, Mel};
use super::noise::Noise;
use super::runtime::{highest, open, open_encoder};
use super::vocabulary::Vocabulary;
use super::{Engine, LoadError};

pub(super) struct Cohere {
    format: Format,
    words: Vocabulary,
    mel: Mel,
    noise: Noise,
    encoder: Session,
    /// Turns what the encoder heard into what every step of the decoder reads.
    cache_init: Session,
    decoder: Session,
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

impl Cohere {
    pub fn load(folder: &Path) -> Result<Cohere, LoadError> {
        let graph = |name: &str| folder.join(name).join("model.onnx");
        let (cache_init, decoder) = (open(&graph("cache_init"))?, open(&graph("decoder"))?);
        Ok(Cohere {
            format: serde_json::from_str(&fs::read_to_string(folder.join("manifest.json"))?)?,
            words: Vocabulary::from_tokenizer(&fs::read_to_string(folder.join("tokenizer.json"))?)?,
            mel: Mel::new(),
            noise: Noise::new(),
            encoder: open_encoder(&graph("encoder"))?,
            feeds: feeds(&cache_init, &decoder)?,
            cache_init,
            decoder,
        })
    }

    fn write(&mut self, wave: &[f32], prompt: &[usize], run: &RunOptions) -> ort::Result<String> {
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
        let (hidden, mask) = (&encoded[0], &encoded[1]);
        let heard = self.cache_init.run_with_options(ort::inputs![hidden, mask], run)?;
        let mut past = empty_past(&self.decoder)?;
        let mut tokens = prompt.to_vec();
        for step in 0..self.format.max_length - 1 {
            let token = [tokens[step] as i64];
            let token = TensorRef::from_array_view(([1usize, 1], &token[..]))?;
            let inputs: Vec<SessionInputValue> = self
                .feeds
                .iter()
                .map(|feed| match feed {
                    Feed::Token => (&*token).into(),
                    Feed::Mask => mask.into(),
                    Feed::Past(i) => (&past[*i]).into(),
                    Feed::Heard(i) => (&heard[*i]).into(),
                })
                .collect();
            let mut written = self
                .decoder
                .run_with_options(&inputs[..], run)?
                .into_iter()
                .map(|(_, value)| value);
            let scores = written.next();
            drop(inputs);
            past = written.collect();
            // The prompt goes in one token at a time too.
            let Some(scores) = scores.filter(|_| step + 1 == tokens.len()) else {
                continue;
            };
            let next = highest(scores.try_extract_tensor()?.1);
            if next == self.format.eos_token_id {
                break;
            }
            tokens.push(next);
        }
        Ok(self.words.text(&tokens[prompt.len()..]))
    }
}

impl Engine for Cohere {
    fn transcribe(&mut self, wave: &[f32], language: &str, run: &RunOptions) -> ort::Result<String> {
        let prompts = &self.format.prompts;
        let prompt = prompts.get(language).or_else(|| prompts.get("auto"));
        let prompt = prompt
            .ok_or_else(|| ort::Error::new("it has no prompt for this language"))?
            .verbatim
            .clone();
        let mut texts = vec![];
        for part in self.format.parts(wave) {
            texts.push(self.write(part, &prompt, run)?);
        }
        texts.retain(|text| !text.is_empty());
        Ok(texts.join(" "))
    }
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

/// What the export says about itself (`manifest.json`).
#[derive(Deserialize)]
struct Format {
    dither: f32,
    max_chunk_samples: usize,
    boundary_search_samples: usize,
    energy_window_samples: usize,
    eos_token_id: usize,
    max_length: usize,
    prompts: HashMap<String, Prompt>,
}

#[derive(Deserialize)]
struct Prompt {
    /// Asks for every word as it was said, not for a cleaned-up text.
    verbatim: Vec<usize>,
}

impl Format {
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

    #[test]
    fn a_long_recording_is_cut_where_it_is_quiet() {
        let format: Format = serde_json::from_str(
            r#"{"dither": 0, "max_chunk_samples": 1000, "boundary_search_samples": 400, "energy_window_samples": 100,
                "eos_token_id": 3, "max_length": 9, "prompts": {}, "more": "is ignored"}"#,
        )
        .unwrap();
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
