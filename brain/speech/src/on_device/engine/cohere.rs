//! Cohere Transcribe 2 Nano: an encoder over the whole recording, then a
//! decoder that writes one token at a time, in the language it is told.

use std::fs;
use std::path::Path;

use ort::memory::Allocator;
use ort::session::{RunOptions, Session, SessionInputValue, SessionOutputs};
use ort::value::{DynValue, Tensor, TensorRef, ValueType};

use super::format::{Format, Prompt};
use super::mel::{BANDS, Mel, RATE};
use super::noise::Noise;
use super::own_words::OwnWords;
use super::pieces::Pieces;
use super::runtime::{open, open_encoder};
use super::steps::{Decode, Step};
use super::surest::Known;
use super::unheard::Unheard;
use super::vocabulary::Vocabulary;
use super::{Engine, Hints, LoadError};

pub(super) struct Cohere {
    format: Format,
    words: Vocabulary,
    pieces: Pieces,
    ear: Ear,
    decoder: Decoder,
    unheard: Unheard,
    /// While it finds that out.
    silence: Option<Silence>,
}

/// Turns a recording into what the decoder reads of it.
struct Ear {
    mel: Mel,
    noise: Noise,
    /// How loud the noise under each recording is.
    dither: f32,
    encoder: Session,
    /// Turns what the encoder heard into what every step of the decoder reads.
    cache_init: Session,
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

/// A second in which nobody says a word.
struct Silence {
    heard: Heard,
    /// Where the decoder stands after all of the prompt but the language.
    begun: Step<Vec<DynValue>>,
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
        let format: Format = serde_json::from_str(&fs::read_to_string(folder.join("manifest.json"))?)?;
        Ok(Cohere {
            pieces: Pieces::new(&words),
            words,
            decoder: Decoder {
                feeds: feeds(&cache_init, &decoder)?,
                session: decoder,
            },
            ear: Ear {
                mel: Mel::new(),
                noise: Noise::new(),
                dither: format.dither,
                encoder: open_encoder(&graph("encoder"))?,
                cache_init,
            },
            format,
            unheard: Unheard::open(folder.join("unheard.json")),
            silence: None,
        })
    }
}

impl Ear {
    fn hear(&mut self, wave: &[f32], run: &RunOptions) -> ort::Result<Heard> {
        // The model was trained with a little noise under every recording.
        let noise = self.noise.series(wave.len() as u32);
        let wave: Vec<f32> = wave.iter().zip(noise).map(|(x, n)| x + self.dither * n).collect();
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

impl Decoder {
    fn writer<'a>(&'a mut self, heard: &'a Heard, run: &'a RunOptions) -> Writer<'a> {
        Writer {
            decoder: self,
            heard,
            run,
        }
    }
}

impl Silence {
    fn new(ear: &mut Ear, decoder: &mut Decoder, prompt: &Prompt, run: &RunOptions) -> ort::Result<Silence> {
        let heard = ear.hear(&[0.0; RATE as usize], run)?;
        let begun = decoder.writer(&heard, run).begin(prompt)?;
        Ok(Silence { heard, begun })
    }
}

impl Writer<'_> {
    /// Reads all of the prompt but the language.
    fn begin(&mut self, prompt: &Prompt) -> ort::Result<Step<Vec<DynValue>>> {
        let nothing = Step::new(vec![], empty_past(&self.decoder.session)?);
        let read = |begun: Step<Vec<DynValue>>, token: &usize| self.read(*token, &begun.past);
        prompt.beginning.iter().try_fold(nothing, read)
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
        let scores = scores.try_extract_tensor()?.1.to_vec();
        Ok(Step::new(scores, written.collect()))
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
        let languages = prompt.languages(hints, &self.pieces, &self.unheard);
        let mut texts = vec![];
        for part in self.format.parts(wave) {
            let heard = self.ear.hear(part, run)?;
            let mut writer = self.decoder.writer(&heard, run);
            let begun = writer.begin(&prompt)?;
            let known = Known {
                languages: &languages,
                words: &OwnWords::new(&hints.words, &self.pieces),
                end: self.format.eos_token_id,
                longest: self.format.max_length - prompt.beginning.len() - 1,
            };
            texts.push(self.words.text(&known.best(begun, &mut writer)?));
        }
        texts.retain(|text| !text.is_empty());
        Ok(texts.join(" "))
    }

    /// How rare one more of the orders is for it, in one of the ways to write it.
    fn prepare(&mut self, hints: &Hints) -> ort::Result<bool> {
        let Some(prompt) = self.format.prompt(&hints.languages) else {
            return Ok(false);
        };
        let languages = prompt.languages(hints, &self.pieces, &self.unheard);
        let texts = languages.iter().flat_map(|language| {
            let texts = language.orders.unknown();
            texts.map(|text| (language.token, text))
        });
        let mut unknown = texts.filter(|(language, text)| self.unheard.chance(*language, text).is_none());
        let Some((language, text)) = unknown.next() else {
            self.unheard.keep();
            self.silence = None;
            return Ok(false);
        };
        let run = &RunOptions::new()?;
        let silence = match self.silence.take() {
            Some(silence) => silence,
            None => Silence::new(&mut self.ear, &mut self.decoder, &prompt, run)?,
        };
        let Silence { heard, begun } = self.silence.insert(silence);
        let mut writer = self.decoder.writer(heard, run);
        let step = writer.read(language, &begun.past)?;
        self.unheard.learn(language, text, writer.chance(&step, text)?);
        Ok(true)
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
