//! Smaller and bigger copies.

use crate::{Picture, RGB};

/// The size with this longest side. `None`: it is no longer already.
pub(crate) fn smaller(width: usize, height: usize, longest: usize) -> Option<(usize, usize)> {
    let old = width.max(height);
    let side = |n: usize| ((n * longest + old / 2) / old).max(1);
    (old > longest).then(|| (side(width), side(height)))
}

/// Each new pixel is the mean of the old ones it covers. A pixel has `N`
/// numbers.
pub(crate) fn shrink<const N: usize>(values: &[u8], old: (usize, usize), new: (usize, usize)) -> Vec<u8> {
    let columns = shares(old.0, new.0);
    let mut small = Vec::with_capacity(new.0 * new.1 * N);
    let mut sums = vec![0.0; new.0 * N];
    for row in shares(old.1, new.1) {
        sums.fill(0.0);
        for (y, height) in row {
            let line = &values[y * old.0 * N..][..old.0 * N];
            for (sums, column) in sums.chunks_exact_mut(N).zip(&columns) {
                for &(x, width) in column {
                    for (sum, value) in sums.iter_mut().zip(&line[x * N..][..N]) {
                        *sum += height * width * f32::from(*value);
                    }
                }
            }
        }
        small.extend(sums.iter().map(|sum| sum.round() as u8));
    }
    small
}

/// For each new pixel along one side, the old ones it covers and which share
/// of it each of them is.
fn shares(old: usize, new: usize) -> Vec<Vec<(usize, f32)>> {
    let covers = old as f64 / new as f64;
    let share = |i: usize| {
        let (start, end) = (i as f64 * covers, (i + 1) as f64 * covers);
        let part = move |x: usize| end.min(x as f64 + 1.0) - start.max(x as f64);
        let covered = start as usize..(end.ceil() as usize).min(old);
        covered.map(move |x| (x, (part(x) / covers) as f32)).collect()
    };
    (0..new).map(share).collect()
}

/// Bicubic interpolation (a = -0.5) along one side: for each new pixel, the
/// four old ones around it and their weights.
struct Taps(Vec<[(usize, f64); 4]>);

impl Taps {
    fn new(old: usize, new: usize) -> Taps {
        let scale = old as f64 / new as f64;
        let taps = (0..new).map(|i| {
            let at = (i as f64 + 0.5) * scale - 0.5;
            let first = at.floor() - 1.0;
            std::array::from_fn(|k| {
                let from = first + k as f64;
                (from.clamp(0.0, old as f64 - 1.0) as usize, bicubic(at - from))
            })
        });
        Taps(taps.collect())
    }

    fn sum(&self, i: usize, value: impl Fn(usize) -> f64) -> f64 {
        self.0[i]
            .iter()
            .map(|&(from, weight)| value(from) * weight)
            .sum::<f64>()
            .clamp(0.0, 255.0)
    }
}

fn bicubic(distance: f64) -> f64 {
    let d = distance.abs();
    if d < 1.0 {
        (1.5 * d - 2.5) * d * d + 1.0
    } else if d < 2.0 {
        ((-0.5 * d + 2.5) * d - 4.0) * d + 2.0
    } else {
        0.0
    }
}

impl Picture {
    /// Bigger, for a model to read small text. `scale` is at least 1.
    pub fn enlarged(&self, scale: f64) -> Picture {
        let size = |n: usize| ((n as f64 * scale) as usize).max(1);
        let (width, height) = (size(self.width), size(self.height));
        let (columns, rows) = (Taps::new(self.width, width), Taps::new(self.height, height));
        let mut wide = Vec::with_capacity(width * self.height * RGB);
        for row in self.rgb.chunks_exact(self.width * RGB) {
            for x in 0..width {
                wide.extend((0..RGB).map(|c| columns.sum(x, |i| row[i * RGB + c].into())));
            }
        }
        let mut rgb = Vec::with_capacity(width * height * RGB);
        for y in 0..height {
            rgb.extend((0..width * RGB).map(|i| rows.sum(y, |row| wide[row * width * RGB + i]).round() as u8));
        }
        Picture { width, height, rgb }
    }

    /// Smaller, if need be, so that the longest side has at most so many pixels.
    pub fn shrunk(self, longest: usize) -> Picture {
        let Some((width, height)) = smaller(self.width, self.height, longest) else {
            return self;
        };
        let rgb = shrink::<RGB>(&self.rgb, (self.width, self.height), (width, height));
        Picture { width, height, rgb }
    }
}

#[cfg(test)]
mod tests {
    use crate::Area;
    use crate::testing::picture;

    #[test]
    fn enlarging_keeps_flat_areas_flat_and_edges_in_place() {
        let half = picture(
            10,
            4,
            Some(Area {
                left: 5,
                top: 0,
                right: 10,
                bottom: 4,
            }),
        )
        .enlarged(4.0);
        assert_eq!((half.width, half.height), (40, 16));
        let row: Vec<u8> = half.rgb.chunks(3).take(40).map(|p| p[0]).collect();
        assert!(
            row[..12].iter().all(|&v| v == 90) && row[28..].iter().all(|&v| v == 255),
            "{row:?}"
        );
        assert!(row[19] < 172 && row[20] > 172, "{row:?}");
    }

    #[test]
    fn a_smaller_copy_keeps_its_light_and_its_edges() {
        let half = |width, height| {
            let right = Area::within(width as i64 / 2, 0, width as i64, height as i64, width, height);
            picture(width, height, right)
        };
        for (from, longest, to) in [
            ((60, 40), 30, (30, 20)),
            ((60, 40), 40, (40, 27)),
            ((40, 60), 40, (27, 40)),
            ((60, 40), 60, (60, 40)),
            ((60, 40), 90, (60, 40)),
            ((60, 1), 6, (6, 1)),
        ] {
            let small = half(from.0, from.1).shrunk(longest);
            assert_eq!(
                (small.width, small.height, small.rgb.len()),
                (to.0, to.1, to.0 * to.1 * 3)
            );
            let row: Vec<u8> = small.rgb.chunks(3).take(to.0).map(|p| p[0]).collect();
            let middle = to.0 / 2;
            assert!(row[..middle].iter().all(|&v| v == 90), "{to:?}: {row:?}");
            assert!(row[to.0 - middle..].iter().all(|&v| v == 255), "{to:?}: {row:?}");
        }
        // A thin line is not skipped, wherever it falls.
        for x in 0..6 {
            let line = picture(6, 6, Area::within(x, 0, 1, 6, 6, 6)).shrunk(4);
            let light: i64 = line.rgb.chunks(3).take(4).map(|p| i64::from(p[0]) - 90).sum();
            assert!((light - 165 * 4 / 6).abs() <= 1, "{x}: {light}");
        }
    }
}
