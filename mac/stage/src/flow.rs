//! Where on its lines the letters of a text come in, and how much room it
//! takes meanwhile.

/// So far before the end of a line there begins to be room for the next one.
/// When letters come fast it is still seen to open.
const OPENS: f64 = 120.0;

/// How wide each line is, and from where on them the letters are new: so many
/// points along all of them, one after the other.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Flow {
    lines: Vec<f64>,
    from: f64,
}

impl Flow {
    pub fn new(lines: Vec<f64>, from: f64) -> Flow {
        Flow { lines, from }
    }

    /// How far along the lines it has come, at a share of what is new.
    pub fn along(&self, share: f64) -> f64 {
        let all: f64 = self.lines.iter().sum();
        self.from + (all - self.from) * share
    }

    /// The same as seen from the start of each line: less than 0 before it is
    /// there, and more than its width when it is on a later one.
    pub fn on_lines(&self, along: f64) -> impl Iterator<Item = f64> {
        let starts = self.lines.iter().scan(0.0, |start, width| {
            let this = *start;
            *start += width;
            Some(this)
        });
        starts.map(move |start| along - start)
    }

    /// The line that the newest letter is on, and how far along that.
    pub fn caret(&self, along: f64) -> (usize, f64) {
        let there = self.on_lines(along).zip(&self.lines).enumerate();
        let last = there.filter(|(line, (x, _))| *line == 0 || *x > 0.0).last();
        last.map_or((0, 0.0), |(line, (x, width))| (line, x.clamp(0.0, *width)))
    }

    /// The widest line so far.
    pub fn width(&self, along: f64) -> f64 {
        let (line, x) = self.caret(along);
        self.lines[..line.min(self.lines.len())]
            .iter()
            .copied()
            .fold(x, f64::max)
    }

    /// How many lines it takes. The next one opens before its first letter.
    pub fn rows(&self, along: f64) -> f64 {
        let (line, x) = self.caret(along);
        let rows = line as f64 + 1.0;
        if line + 1 >= self.lines.len() {
            return rows;
        }
        let width = self.lines[line];
        let opens = width.clamp(1.0, OPENS);
        rows + (1.0 - (width - x) / opens).max(0.0)
    }
}

/// On which line a text goes on after so many of its letters, and after how
/// many of that line.
pub(crate) fn reached<'a>(lines: impl IntoIterator<Item = &'a str>, letters: usize) -> (usize, usize) {
    let mut left = letters;
    let mut last = (0, 0);
    for (n, line) in lines.into_iter().enumerate() {
        let long = line.chars().count();
        last = (n, left.min(long));
        if left <= long {
            break;
        }
        left -= long;
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three() -> Flow {
        Flow::new(vec![300.0, 240.0, 60.0], 0.0)
    }

    #[test]
    fn the_letters_come_along_the_lines() {
        let flow = three();
        for (share, caret) in [
            (0.0, (0, 0.0)),
            (0.25, (0, 150.0)),
            (0.5, (0, 300.0)),
            (0.75, (1, 150.0)),
            (0.9, (1, 240.0)),
            (1.0, (2, 60.0)),
        ] {
            assert_eq!(flow.caret(flow.along(share)), caret, "at {share}");
        }
        let seen: Vec<f64> = flow.on_lines(450.0).collect();
        assert_eq!(seen, [450.0, 150.0, -90.0]);
    }

    #[test]
    fn only_what_is_new_comes_in() {
        let flow = Flow::new(vec![100.0, 80.0], 120.0);
        assert_eq!(flow.caret(flow.along(0.0)), (1, 20.0));
        assert_eq!(flow.caret(flow.along(0.5)), (1, 50.0));
        assert_eq!(flow.width(flow.along(0.0)), 100.0, "what was there keeps its room");
    }

    #[test]
    fn it_takes_the_room_of_what_has_come() {
        let flow = three();
        let room = |share: f64| (flow.width(flow.along(share)), flow.rows(flow.along(share)));
        assert_eq!(room(0.0), (0.0, 1.0));
        assert_eq!(room(0.25), (150.0, 1.0));
        assert_eq!(room(0.4), (240.0, 1.5), "the second line opens");
        assert_eq!(room(0.5), (300.0, 2.0));
        assert_eq!(room(0.6), (300.0, 2.0));
        assert_eq!(room(1.0), (300.0, 3.0));
    }

    #[test]
    fn it_goes_on_where_it_was() {
        let lines = ["open the ", "budget and ", "send it"];
        let at = |letters: usize| reached(lines, letters);
        assert_eq!([0, 4, 9].map(at), [(0, 0), (0, 4), (0, 9)]);
        assert_eq!([10, 20, 27, 99].map(at), [(1, 1), (1, 11), (2, 7), (2, 7)]);
        assert_eq!(reached([], 3), (0, 0));
    }

    #[test]
    fn a_text_without_lines_is_one_that_is_empty() {
        let none = Flow::new(vec![], 0.0);
        assert_eq!((none.caret(0.0), none.width(0.0), none.rows(0.0)), ((0, 0.0), 0.0, 1.0));
    }
}
