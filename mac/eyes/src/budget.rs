//! How much of an app is looked at before it is enough: some windows never
//! end, and an app that hangs answers late.

use std::time::{Duration, Instant};

pub(crate) struct Budget<'a> {
    elements: usize,
    is_late: &'a dyn Fn() -> bool,
}

impl<'a> Budget<'a> {
    pub fn new(elements: usize, is_late: &'a dyn Fn() -> bool) -> Budget<'a> {
        Budget { elements, is_late }
    }

    /// For one element more. `false`: that was enough.
    pub fn take(&mut self) -> bool {
        let has_left = self.elements > 0 && !(self.is_late)();
        self.elements = self.elements.saturating_sub(1);
        has_left
    }
}

/// Whether that much time has passed since now.
pub(crate) fn after(time: Duration) -> impl Fn() -> bool {
    let end = Instant::now() + time;
    move || Instant::now() >= end
}

#[cfg(test)]
pub(crate) mod testing {
    /// There is always time.
    pub(crate) fn never() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn it_ends_after_so_many_elements_or_so_much_time() {
        let mut few = Budget::new(2, &testing::never);
        assert_eq!(
            [few.take(), few.take(), few.take(), few.take()],
            [true, true, false, false]
        );
        let late = Cell::new(false);
        let is_late = || late.get();
        let mut slow = Budget::new(9, &is_late);
        assert!(slow.take());
        late.set(true);
        assert!(!slow.take());
        assert!(after(Duration::ZERO)() && !after(Duration::from_secs(3600))());
    }
}
