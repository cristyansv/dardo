//! A rectangle of a picture.

/// A rectangle in pixels, the right and bottom edges left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

impl Area {
    /// `X Y W H` cut to an image of this size; `None` when nothing is left.
    pub fn within(x: i64, y: i64, w: i64, h: i64, width: usize, height: usize) -> Option<Area> {
        let clip = |v: i64, max: usize| usize::try_from(v.max(0)).unwrap_or(0).min(max);
        let area = Area {
            left: clip(x, width),
            top: clip(y, height),
            right: clip(x.saturating_add(w), width),
            bottom: clip(y.saturating_add(h), height),
        };
        (area.right > area.left && area.bottom > area.top).then_some(area)
    }

    pub fn width(&self) -> usize {
        self.right - self.left
    }

    pub fn height(&self) -> usize {
        self.bottom - self.top
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_area_is_cut_to_the_picture() {
        let area = |x, y, w, h| Area::within(x, y, w, h, 100, 50);
        assert_eq!(
            area(-5, 40, 20, 20),
            Some(Area {
                left: 0,
                top: 40,
                right: 15,
                bottom: 50
            })
        );
        assert_eq!(area(i64::MAX, 0, i64::MAX, 1), None);
        assert_eq!(
            (area(100, 0, 5, 5), area(5, 5, 0, 5), area(-9, 0, 5, 5)),
            (None, None, None)
        );
    }
}
