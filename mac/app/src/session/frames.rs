//! The pictures the brain got, by their numbers: a line names pixels of one.

use std::collections::VecDeque;

use freefall_eyes::Shot;
use freefall_kernel::SessionClock;
use freefall_protocol::brain::FrameMeta;
use freefall_system::Mapping;

/// The brain keeps fewer.
const KEPT: usize = 64;

#[derive(Default)]
pub struct Frames(VecDeque<(u32, Mapping)>);

impl Frames {
    /// The next one, with its number and what the brain is told about it.
    pub fn add(&mut self, shot: &Shot, clock: SessionClock) -> (u32, FrameMeta) {
        let number = self.0.back().map_or(1, |(last, _)| last + 1);
        self.0.push_back((number, shot.mapping));
        if self.0.len() > KEPT {
            self.0.pop_front();
        }
        let Mapping {
            width,
            height,
            display,
            area,
        } = shot.mapping;
        let details = FrameMeta {
            seq: number.into(),
            width: Some(width),
            height: Some(height),
            display: Some(display),
            scale: Some(shot.scale),
            changed_rect: Some(shot.changed.map_or(vec![], |changed| changed.to_vec())),
            region: shot.cropped.then_some([area.x, area.y, area.w, area.h]),
            windows: shot.windows,
            captured: Some(clock.at(shot.captured.into())),
        };
        (number, details)
    }

    /// Where the pixels of that one are on the screens; of the last one when
    /// it has no number or is too old.
    pub fn mapping(&self, number: Option<u32>) -> Option<Mapping> {
        let named = self.0.iter().find(|(known, _)| Some(*known) == number);
        named.or(self.0.back()).map(|(_, mapping)| *mapping)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use freefall_system::Rect;

    use super::*;

    fn shot(width: u32) -> Shot {
        Shot {
            jpeg: vec![],
            mapping: Mapping {
                width,
                height: 100,
                display: 7,
                area: Rect::new(10.0, 20.0, 300.0, 200.0),
            },
            scale: 2.0,
            cropped: false,
            windows: None,
            changed: Some([1, 2, 3, 4]),
            captured: Instant::now(),
        }
    }

    #[test]
    fn a_line_finds_the_picture_it_was_written_for() {
        let (mut frames, clock) = (Frames::default(), SessionClock::start());
        assert_eq!(frames.mapping(Some(1)), None);
        let numbers: Vec<_> = (1..=100).map(|width| frames.add(&shot(width), clock).0).collect();
        assert_eq!(numbers, (1..=100).collect::<Vec<_>>());
        let width = |number| frames.mapping(number).unwrap().width;
        assert_eq!((width(Some(99)), width(Some(37))), (99, 37));
        assert_eq!((width(Some(36)), width(None)), (100, 100), "too old, and none");
    }

    #[tokio::test]
    async fn the_brain_knows_what_a_picture_shows() {
        let (mut frames, clock) = (Frames::default(), SessionClock::start());
        let whole = Shot {
            captured: Instant::now() + Duration::from_secs(2),
            ..shot(200)
        };
        let (_, details) = frames.add(&whole, clock);
        assert_eq!((details.seq, details.width, details.display), (1, Some(200), Some(7)));
        assert_eq!((details.changed_rect, details.region), (Some(vec![1, 2, 3, 4]), None));
        assert!((details.captured.unwrap() - 2.0).abs() < 0.1);
        let same_app = Shot {
            cropped: true,
            windows: Some(3),
            changed: None,
            ..shot(200)
        };
        let (_, details) = frames.add(&same_app, clock);
        assert_eq!(details.region, Some([10.0, 20.0, 300.0, 200.0]));
        assert_eq!((details.windows, details.changed_rect), (Some(3), Some(vec![])));
    }
}
