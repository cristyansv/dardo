//! NVIDIA Parakeet TDT: an encoder over the whole recording, then a small
//! network that walks over what the encoder heard and says, for each place,
//! the next piece of a word or nothing, and how far to jump. It hears 25
//! European languages and needs no hint.

use std::fs;
use std::path::Path;

use ort::session::{RunOptions, Session};
use ort::value::{DynValue, Tensor, TensorRef};

use super::mel::{BANDS, Mel};
use super::runtime::{highest, open, open_encoder};
use super::vocabulary::Vocabulary;
use super::{Engine, Hints, LoadError};

/// Pieces written at one place before moving on all the same.
const MAX_AT_ONE_PLACE: usize = 10;
/// The walker's memory of the pieces so far.
const MEMORY: [usize; 3] = [2, 1, 640];

pub(super) struct Parakeet {
    words: Vocabulary,
    /// The number that means "nothing here".
    nothing: usize,
    mel: Mel,
    encoder: Session,
    walker: Session,
}

impl Parakeet {
    pub fn load(folder: &Path, graphs: &str) -> Result<Parakeet, LoadError> {
        let words = Vocabulary::from_lines(&fs::read_to_string(folder.join("vocab.txt"))?);
        let graphs = folder.join(graphs);
        Ok(Parakeet {
            nothing: words.id("<blk>").ok_or("vocab.txt has no <blk>")?,
            words,
            mel: Mel::new(),
            encoder: open_encoder(&graphs.join("encoder-model.int8.onnx"))?,
            walker: open(&graphs.join("decoder_joint-model.int8.onnx"))?,
        })
    }
}

impl Engine for Parakeet {
    fn transcribe(&mut self, wave: &[f32], _hints: &Hints, run: &RunOptions) -> ort::Result<String> {
        let rows = self.mel.rows(wave);
        let count = rows.len() / BANDS;
        let heard = self.encoder.run_with_options(
            ort::inputs![
                "audio_signal" => Tensor::from_array(([1, BANDS, count], turned(&rows, BANDS)))?,
                "length" => Tensor::from_array(([1], vec![count as i64 - 1]))?, // without the empty row
            ],
            run,
        )?;
        let (shape, places) = heard["outputs"].try_extract_tensor::<f32>()?;
        let (width, places) = (shape[1] as usize, turned(places, shape[2] as usize));
        let end = heard["encoded_lengths"].try_extract_tensor::<i64>()?.1[0] as usize;

        let empty = || Ok::<DynValue, ort::Error>(Tensor::from_array((MEMORY, vec![0f32; 2 * 640]))?.into_dyn());
        let mut memory = (empty()?, empty()?);
        let (mut at, mut here) = (0, 0);
        let mut tokens = vec![];
        while at < end {
            let last = [tokens.last().map_or(self.nothing as i32, |t| *t as i32)];
            let mut said = self.walker.run_with_options(
                ort::inputs![
                    "encoder_outputs" => TensorRef::from_array_view(([1, width, 1], &places[at * width..][..width]))?,
                    "targets" => TensorRef::from_array_view(([1usize, 1], &last[..]))?,
                    "target_length" => Tensor::from_array(([1], vec![1i32]))?,
                    "input_states_1" => &memory.0,
                    "input_states_2" => &memory.1,
                ],
                run,
            )?;
            let (pieces, jumps) = said["outputs"]
                .try_extract_tensor::<f32>()?
                .1
                .split_at(self.words.len());
            let (piece, jump) = (highest(pieces), highest(jumps));
            if piece != self.nothing {
                tokens.push(piece);
                here += 1;
                if let (Some(a), Some(b)) = (said.remove("output_states_1"), said.remove("output_states_2")) {
                    memory = (a, b);
                }
            }
            if jump > 0 {
                (at, here) = (at + jump, 0);
            } else if piece == self.nothing || here == MAX_AT_ONE_PLACE {
                (at, here) = (at + 1, 0);
            }
        }
        Ok(self.words.text(&tokens))
    }
}

/// Rows of `width` numbers with rows and columns exchanged.
fn turned(numbers: &[f32], width: usize) -> Vec<f32> {
    let height = numbers.len() / width;
    let mut out = vec![0.0; numbers.len()];
    for (y, row) in numbers.chunks_exact(width).enumerate() {
        for (x, number) in row.iter().enumerate() {
            out[x * height + y] = *number;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_rows_into_columns() {
        assert_eq!(
            turned(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0], 3),
            [1.0, 4.0, 2.0, 5.0, 3.0, 6.0]
        );
    }
}
