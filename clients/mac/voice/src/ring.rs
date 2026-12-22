//! Hands sound from one thread to another, and neither ever waits: where the
//! thread of the sound itself waits, there is a gap in the sound.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

/// One thread writes and one reads.
pub struct Ring {
    /// The bits of the samples. How many there are is a power of two.
    cells: Box<[AtomicU32]>,
    /// How many were written and read, of all that ever came.
    written: AtomicUsize,
    read: AtomicUsize,
}

impl Ring {
    /// With room for this many samples, or a few more.
    pub fn new(room: usize) -> Ring {
        Ring {
            cells: (0..room.next_power_of_two()).map(|_| AtomicU32::new(0)).collect(),
            written: AtomicUsize::new(0),
            read: AtomicUsize::new(0),
        }
    }

    /// Takes from `sound` what there is room for, and no more.
    pub fn write(&self, sound: impl IntoIterator<Item = f32>) {
        let mut at = self.written.load(Ordering::Relaxed);
        // Cells that were read are free again.
        let end = self.read.load(Ordering::Acquire) + self.cells.len();
        for (cell, sample) in (at..end).zip(sound) {
            self.cell(cell).store(sample.to_bits(), Ordering::Relaxed);
            at = cell + 1;
        }
        self.written.store(at, Ordering::Release);
    }

    /// Fills the start of `into`: with how many.
    pub fn read(&self, into: &mut [f32]) -> usize {
        let at = self.read.load(Ordering::Relaxed);
        let count = into.len().min(self.written.load(Ordering::Acquire) - at);
        for (cell, sample) in (at..).zip(&mut into[..count]) {
            *sample = f32::from_bits(self.cell(cell).load(Ordering::Relaxed));
        }
        self.read.store(at + count, Ordering::Release);
        count
    }

    /// Samples that nobody has read yet. For the thread that writes.
    pub fn waiting(&self) -> usize {
        self.written.load(Ordering::Relaxed) - self.read.load(Ordering::Acquire)
    }

    /// Forgets them. For the thread that writes, while none reads.
    pub fn clear(&self) {
        self.read.store(self.written.load(Ordering::Relaxed), Ordering::Release);
    }

    fn cell(&self, at: usize) -> &AtomicU32 {
        &self.cells[at & (self.cells.len() - 1)]
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    fn read(ring: &Ring, most: usize) -> Vec<f32> {
        let mut sound = vec![0.0; most];
        let count = ring.read(&mut sound);
        sound.truncate(count);
        sound
    }

    #[test]
    fn sound_comes_out_as_it_went_in() {
        let ring = Ring::new(4);
        assert!(read(&ring, 9).is_empty());
        for round in 0..5u8 {
            let sound = [round, round + 1, round + 2].map(f32::from);
            ring.write(sound);
            assert_eq!(ring.waiting(), 3);
            assert_eq!([read(&ring, 2), read(&ring, 9)].concat(), sound);
        }
        assert_eq!(ring.waiting(), 0);
    }

    #[test]
    fn what_does_not_fit_stays_with_whoever_writes() {
        let ring = Ring::new(4);
        let mut sound = (0..6u8).map(f32::from);
        ring.write(&mut sound);
        assert_eq!(sound.next(), Some(4.0));
        assert_eq!(read(&ring, 1), [0.0]);
        ring.write(&mut sound);
        assert_eq!(read(&ring, 9), [1.0, 2.0, 3.0, 5.0]);
    }

    #[test]
    fn what_was_forgotten_makes_room() {
        let ring = Ring::new(4);
        ring.write([1.0, 2.0, 3.0]);
        ring.clear();
        assert_eq!((ring.waiting(), read(&ring, 9)), (0, vec![]));
        ring.write([4.0, 5.0, 6.0, 7.0]);
        assert_eq!(read(&ring, 9), [4.0, 5.0, 6.0, 7.0]);
    }

    #[test]
    fn two_threads_lose_nothing() {
        const ALL: u16 = 50_000;
        let ring = Ring::new(64);
        thread::scope(|threads| {
            threads.spawn(|| {
                let mut sound = (0..ALL).map(f32::from).peekable();
                while sound.peek().is_some() {
                    ring.write(std::iter::from_fn(|| sound.next()));
                    thread::yield_now();
                }
            });
            let mut heard = Vec::new();
            while heard.len() < usize::from(ALL) {
                heard.extend(read(&ring, 48));
                thread::yield_now();
            }
            assert!(heard.iter().copied().eq((0..ALL).map(f32::from)));
        });
    }
}
