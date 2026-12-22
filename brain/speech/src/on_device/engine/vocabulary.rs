//! The pieces of words a model writes, by number.

use std::collections::HashMap;

use serde::Deserialize;

/// How the tokenizers write a space.
const SPACE: char = '\u{2581}';

/// Bytes, not text: a letter outside a model's own pieces comes as the bytes
/// it is made of, one piece each.
pub(super) struct Vocabulary(Vec<Vec<u8>>);

/// The parts of a Hugging Face `tokenizer.json` that turn numbers into text.
#[derive(Deserialize)]
struct Tokenizer {
    added_tokens: Vec<Added>,
    model: Pieces,
}

#[derive(Deserialize)]
struct Added {
    id: usize,
    special: bool,
}

#[derive(Deserialize)]
struct Pieces {
    vocab: HashMap<String, usize>,
}

impl Vocabulary {
    pub fn from_tokenizer(json: &str) -> serde_json::Result<Vocabulary> {
        let tokenizer: Tokenizer = serde_json::from_str(json)?;
        let mut words = Vocabulary(vec![]);
        for (piece, id) in &tokenizer.model.vocab {
            words.put(*id, byte(piece).map_or_else(|| spaced(piece), |b| vec![b]));
        }
        for marker in tokenizer.added_tokens.iter().filter(|t| t.special) {
            words.put(marker.id, vec![]);
        }
        Ok(words)
    }

    /// One `piece number` per line.
    pub fn from_lines(text: &str) -> Vocabulary {
        let mut words = Vocabulary(vec![]);
        for (piece, id) in text.lines().filter_map(|line| line.rsplit_once(' ')) {
            if let Ok(id) = id.parse() {
                words.put(id, spaced(piece));
            }
        }
        words
    }

    fn put(&mut self, id: usize, piece: Vec<u8>) {
        if self.0.len() <= id {
            self.0.resize(id + 1, vec![]);
        }
        self.0[id] = piece;
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn id(&self, piece: &str) -> Option<usize> {
        self.0.iter().position(|p| p == piece.as_bytes())
    }

    /// All of them, with a space where a word begins. What is no text by itself
    /// is empty.
    pub fn pieces(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|piece| str::from_utf8(piece).unwrap_or(""))
    }

    pub fn text(&self, ids: &[usize]) -> String {
        let bytes: Vec<u8> = ids.iter().filter_map(|id| self.0.get(*id)).flatten().copied().collect();
        String::from_utf8_lossy(&bytes).trim().to_owned()
    }
}

fn spaced(piece: &str) -> Vec<u8> {
    piece.replace(SPACE, " ").into_bytes()
}

/// `<0xE4>` is the byte E4.
fn byte(piece: &str) -> Option<u8> {
    u8::from_str_radix(
        piece
            .strip_prefix("<0x")?
            .strip_suffix('>')
            .filter(|hex| hex.len() == 2)?,
        16,
    )
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tokenizer_file_writes_text() {
        let words = Vocabulary::from_tokenizer(
            r#"{"added_tokens": [{"id": 3, "special": true}, {"id": 4, "special": false}],
                "model": {"vocab": {"<s>": 3, "<kept>": 4, "\u2581hola": 5, "s": 6, "<0xE4>": 7, "<0xB8>": 8, "<0xAD>": 9}}}"#,
        )
        .unwrap();
        assert_eq!(words.text(&[3, 5, 6, 5]), "holas hola");
        assert_eq!(words.text(&[5, 7, 8, 9, 4]), "hola中<kept>");
        assert_eq!(words.text(&[5, 7]), "hola\u{fffd}");
        assert_eq!(
            words.pieces().collect::<Vec<_>>()[3..8],
            ["", "<kept>", " hola", "s", ""]
        );
        assert_eq!(words.text(&[3, 99]), "");
    }

    #[test]
    fn a_word_list_writes_text() {
        let words = Vocabulary::from_lines("<unk> 0\n\u{2581}the 1\ny 2\n<blk> 3\n");
        assert_eq!(
            (words.len(), words.id("<blk>"), words.id("nothing")),
            (4, Some(3), None)
        );
        assert_eq!(words.text(&[1, 2, 1]), "they the");
    }
}
