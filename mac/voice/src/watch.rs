//! Whether an open microphone still hears. The Mac does not say so when no
//! more sound comes from one.

/// Seconds without sound until the user should know.
const SILENT: f64 = 2.0;

/// Seconds without sound until it is no use to keep it open.
const DEAD: f64 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alarm {
    /// No sound comes. It may come back.
    Silent,
    /// None came for so long that the microphone had better be closed.
    Dead,
}

/// Made when the microphone opens. Times are seconds of any clock. A quiet
/// room is sound too: what counts is that some comes.
#[derive(Debug, Clone, PartialEq)]
pub struct Watch {
    heard: f64,
    told: Option<Alarm>,
}

impl Watch {
    pub fn new(at: f64) -> Watch {
        Watch { heard: at, told: None }
    }

    /// Sound came. True: after an alarm.
    pub fn heard(&mut self, at: f64) -> bool {
        self.heard = at;
        self.told.take().is_some()
    }

    /// Somebody else told that no sound comes.
    pub fn knows(&mut self, at: f64) {
        (self.heard, self.told) = (at, Some(Alarm::Silent));
    }

    /// Tells each alarm once.
    pub fn look(&mut self, at: f64) -> Option<Alarm> {
        self.next().filter(|next| at >= *next)?;
        self.told = match self.told {
            None => Some(Alarm::Silent),
            Some(_) => Some(Alarm::Dead),
        };
        self.told
    }

    /// When to look again, if no sound comes before.
    pub fn next(&self) -> Option<f64> {
        match self.told {
            None => Some(self.heard + SILENT),
            Some(Alarm::Silent) => Some(self.heard + DEAD),
            Some(Alarm::Dead) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_microphone_that_gives_no_sound_is_told_once() {
        let mut watch = Watch::new(10.0);
        assert_eq!(watch.next(), Some(12.0));
        assert_eq!(watch.look(11.9), None);
        assert_eq!(watch.look(12.0), Some(Alarm::Silent));
        assert_eq!(watch.look(15.0), None);
        assert!(watch.heard(16.0), "it came back");
        assert!(!watch.heard(16.1));
        assert_eq!(watch.look(17.9), None);
        assert_eq!(watch.look(18.1), Some(Alarm::Silent), "a second time");
    }

    #[test]
    fn sound_puts_the_alarm_off() {
        let mut watch = Watch::new(0.0);
        assert!(!watch.heard(1.0));
        assert_eq!(watch.look(2.9), None);
        assert_eq!(watch.look(3.0), Some(Alarm::Silent));
    }

    #[test]
    fn after_twelve_seconds_it_is_no_use_any_more() {
        let mut watch = Watch::new(0.0);
        assert_eq!(watch.look(2.0), Some(Alarm::Silent));
        assert_eq!(watch.next(), Some(12.0));
        assert_eq!(watch.look(11.9), None);
        assert_eq!(watch.look(12.0), Some(Alarm::Dead));
        assert_eq!((watch.next(), watch.look(60.0)), (None, None));
    }

    #[test]
    fn nobody_is_told_what_they_know() {
        let mut watch = Watch::new(0.0);
        watch.knows(1.0);
        assert_eq!((watch.look(3.0), watch.next()), (None, Some(13.0)));
        assert!(watch.heard(4.0), "it came back");
    }

    #[test]
    fn sound_before_that_keeps_it() {
        let mut watch = Watch::new(0.0);
        assert_eq!(watch.look(2.0), Some(Alarm::Silent));
        assert!(watch.heard(11.0));
        assert_eq!(watch.look(12.0), None);
        assert_eq!(watch.look(13.0), Some(Alarm::Silent));
        assert_eq!(watch.next(), Some(23.0));
    }

    #[test]
    fn whoever_looks_late_hears_of_both() {
        let mut watch = Watch::new(0.0);
        assert_eq!(watch.look(30.0), Some(Alarm::Silent));
        assert_eq!(watch.look(30.0), Some(Alarm::Dead));
    }
}
