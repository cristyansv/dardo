//! Run each streamed line once.
//!
//! The brain runs a command line as soon as it is complete, and a transport
//! can hand over the same text twice: a chunk delivered again, chunks out of
//! order, a retried turn that starts the reply over. Without a guard the
//! parser would see `click 10 20` twice and click twice.
//!
//! An adapter that can see repeats says where each piece belongs
//! ([`freefall_kernel::model::Place`]). The guard turns the pieces back into
//! the reply, in order and once. A new attempt passes on only the text beyond
//! what already ran, after checking that it starts with that text; one that
//! disagrees is a different plan, so the turn stops and the planner looks
//! again instead of running half of two plans.
//!
//! Pieces without a place pass unchanged: a model may write the same line
//! twice on purpose (scroll down, then scroll down).

use std::collections::BTreeMap;

use freefall_kernel::model::{Delta, Place};

/// Pieces waiting for a gap; beyond this the stream is broken.
const MAX_PENDING: usize = 256;

const DIFFERENT_TEXT: &str = "the same part of the reply arrived with different text";
const DIFFERENT_LINES: &str = "the model started its reply over with different lines";
const OUT_OF_ORDER: &str = "too many chunks out of order";

/// Why the stream cannot be trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Diverged(pub &'static str);

#[derive(Debug, Default)]
pub struct StreamGuard {
    /// What was passed on: the reply as the parser sees it.
    passed: String,
    attempt: u32,
    /// This attempt's bytes, without gaps from its start.
    got: Vec<u8>,
    /// Pieces ahead of a gap, by offset.
    pending: BTreeMap<usize, Vec<u8>>,
    diverged: Option<Diverged>,
    pub repeats: u32,
    pub reordered: u32,
    pub restarts: u32,
}

impl StreamGuard {
    /// The reply so far.
    pub fn text(&self) -> &str {
        &self.passed
    }

    /// Pieces still waiting for a gap that was never filled.
    pub fn missing(&self) -> usize {
        self.pending.len()
    }

    /// The new text to pass on; empty when the piece adds nothing yet.
    pub fn feed(&mut self, piece: &Delta) -> Result<String, Diverged> {
        if let Some(why) = self.diverged {
            return Err(why);
        }
        let taken = match piece.place {
            None => {
                self.got.extend_from_slice(piece.text.as_bytes());
                Ok(true)
            }
            Some(place) => self.place(place, piece.text.as_bytes()),
        };
        let new = taken.and_then(|more| if more { self.emit() } else { Ok(String::new()) });
        if let Err(why) = new {
            self.diverged = Some(why);
            self.pending.clear();
        }
        new
    }

    /// Whether the piece made `got` longer.
    fn place(&mut self, Place { offset, attempt }: Place, text: &[u8]) -> Result<bool, Diverged> {
        if attempt < self.attempt {
            self.repeats += 1; // late, from an attempt that was replaced
            return Ok(false);
        }
        if attempt > self.attempt {
            self.attempt = attempt;
            self.restarts += 1;
            self.got.clear();
            self.pending.clear();
        }
        if offset > self.got.len() {
            return self.wait(offset, text);
        }
        if !self.join(offset, text)? {
            self.repeats += 1;
            return Ok(false);
        }
        while let Some(next) = self.pending.first_entry().filter(|e| *e.key() <= self.got.len()) {
            let (offset, text) = next.remove_entry();
            self.join(offset, &text)?;
        }
        Ok(true)
    }

    fn wait(&mut self, offset: usize, text: &[u8]) -> Result<bool, Diverged> {
        match self.pending.get(&offset) {
            Some(known) if known == text => self.repeats += 1,
            Some(_) => return Err(Diverged(DIFFERENT_TEXT)),
            None if self.pending.len() >= MAX_PENDING => return Err(Diverged(OUT_OF_ORDER)),
            None => {
                self.pending.insert(offset, text.to_vec());
                self.reordered += 1;
            }
        }
        Ok(false)
    }

    /// Add a piece that starts at or before the end of `got`. What both have
    /// must be equal. False when it brings nothing new.
    fn join(&mut self, offset: usize, text: &[u8]) -> Result<bool, Diverged> {
        let known = &self.got[offset..];
        let shared = known.len().min(text.len());
        if known[..shared] != text[..shared] {
            return Err(Diverged(DIFFERENT_TEXT));
        }
        self.got.extend_from_slice(&text[shared..]);
        Ok(text.len() > shared)
    }

    /// The part of this attempt beyond what already ran, once this attempt
    /// agrees with everything that ran.
    fn emit(&mut self) -> Result<String, Diverged> {
        let passed = self.passed.as_bytes();
        let shared = passed.len().min(self.got.len());
        if passed[..shared] != self.got[..shared] {
            return Err(Diverged(DIFFERENT_LINES));
        }
        // A character can be split over two pieces: pass on whole ones.
        let new = match std::str::from_utf8(&self.got[shared..]) {
            Ok(all) => all,
            Err(e) => std::str::from_utf8(&self.got[shared..][..e.valid_up_to()]).unwrap_or_default(),
        };
        let new = new.to_owned();
        self.passed.push_str(&new);
        Ok(new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the guard passes on for pieces `(attempt, offset, text)`.
    fn run(guard: &mut StreamGuard, pieces: &[(u32, usize, &str)]) -> Result<String, Diverged> {
        pieces
            .iter()
            .map(|&(attempt, offset, text)| {
                guard.feed(&Delta {
                    text: text.into(),
                    place: Some(Place { offset, attempt }),
                })
            })
            .collect()
    }

    #[test]
    fn plain_pieces_pass_unchanged_even_twice() {
        let mut guard = StreamGuard::default();
        let line: Delta = "scroll 1 1 0 5\n".into();
        assert_eq!(guard.feed(&line).unwrap(), line.text);
        assert_eq!(guard.feed(&line).unwrap(), line.text);
        assert_eq!(guard.text(), line.text.repeat(2));
    }

    #[test]
    fn a_piece_delivered_again_is_dropped() {
        let mut guard = StreamGuard::default();
        let got = run(
            &mut guard,
            &[(0, 0, "click 1 2\n"), (0, 0, "click 1 2\n"), (0, 6, "1 2\nwait 5\n")],
        );
        assert_eq!(got.unwrap(), "click 1 2\nwait 5\n");
        assert_eq!(guard.repeats, 1);
    }

    #[test]
    fn a_piece_ahead_of_a_gap_waits() {
        let mut guard = StreamGuard::default();
        assert_eq!(
            run(&mut guard, &[(0, 4, "ef"), (0, 2, "cd"), (0, 2, "cd")]).unwrap(),
            ""
        );
        assert_eq!(guard.missing(), 2);
        assert_eq!(run(&mut guard, &[(0, 0, "ab")]).unwrap(), "abcdef");
        assert_eq!((guard.missing(), guard.reordered, guard.repeats), (0, 2, 1));
    }

    #[test]
    fn a_new_attempt_passes_only_what_is_new() {
        let mut guard = StreamGuard::default();
        let got = run(
            &mut guard,
            &[(0, 0, "a\nb\n"), (1, 0, "a\n"), (0, 4, "late"), (1, 2, "b\nc\n")],
        );
        assert_eq!(got.unwrap(), "a\nb\nc\n");
        assert_eq!((guard.restarts, guard.repeats), (1, 1));
    }

    #[test]
    fn a_different_plan_stops_the_turn_for_good() {
        for pieces in [
            &[(0, 0, "click 1 2\n"), (1, 0, "click 9")][..],
            &[(0, 0, "abc"), (0, 1, "xc")],
            &[(0, 5, "x"), (0, 5, "y")],
            &[(0, 0, "abc"), (0, 2, "xd")],
        ] {
            let mut guard = StreamGuard::default();
            assert!(run(&mut guard, pieces).is_err(), "{pieces:?}");
            assert!(guard.feed(&"more".into()).is_err());
            assert_eq!(guard.missing(), 0);
        }
    }

    #[test]
    fn too_many_pieces_out_of_order_are_a_broken_stream() {
        let mut guard = StreamGuard::default();
        let pieces: Vec<_> = (0..=MAX_PENDING).map(|i| (0, 2 + 2 * i, "x")).collect();
        assert_eq!(run(&mut guard, &pieces), Err(Diverged(OUT_OF_ORDER)));
    }
}
