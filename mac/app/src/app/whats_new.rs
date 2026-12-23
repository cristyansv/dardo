//! What is new since they were here last, for them to try. They see it as a
//! list, and what they have said is crossed off.

use freefall_stage::WhatsNew;
use freefall_text::tongue::Tongue;

use super::App;
use crate::show::now;

/// Something new, in English and in Spanish.
struct New {
    title: [&'static str; 2],
    /// What they can say, and the line that comes of it.
    tries: &'static [([&'static str; 2], &'static str)],
}

/// From the oldest. The settings say how many of them they know, so that a new
/// one goes to the end and none is taken out.
const ALL: [New; 1] = [New {
    title: [
        "New: the tabs of your terminal have numbers",
        "Nuevo: las pestañas de tu terminal tienen número",
    ],
    tries: &[
        (
            [
                "Say “one” in any app to go to the first",
                "Di «uno» en cualquier app y vas a la primera",
            ],
            "tab 1",
        ),
        (
            ["Say “two” to go to the second", "Di «dos» y vas a la segunda"],
            "tab 2",
        ),
    ],
}];

/// Whoever is told how it goes has nothing new to learn.
pub(super) const ALL_OF_IT: usize = ALL.len();

/// The first thing that they do not know yet.
pub(super) struct ToTry {
    nth: usize,
    /// In one language from the start to the end.
    says: WhatsNew,
}

impl ToTry {
    /// `known`: so many of them.
    pub fn after(known: usize, tongue: Tongue) -> Option<ToTry> {
        let new = ALL.get(known)?;
        let says = |(says, _): &([&'static str; 2], _)| (tongue.pick(*says).to_owned(), false);
        Some(ToTry {
            nth: known,
            says: WhatsNew {
                title: tongue.pick(new.title).to_owned(),
                tries: new.tries.iter().map(says).collect(),
            },
        })
    }
}

impl App {
    /// As long as somebody hears them say it. It waits until then.
    pub(super) fn show_whats_new(&mut self) {
        let Some(to_try) = &self.to_try else { return };
        let is_heard = self.live.is_on() || self.view.settings.talk.is_some();
        self.show.stage.whats_new(is_heard.then_some(&to_try.says), now());
    }

    /// This was done for them.
    pub(super) fn has_tried(&mut self, line: &str) {
        let Some(to_try) = &mut self.to_try else { return };
        let lines = ALL[to_try.nth].tries.iter().map(|(_, line)| *line);
        if let Some(nth) = lines.into_iter().position(|new| new == line) {
            to_try.says.tries[nth].1 = true;
            self.knows_whats_new();
        }
    }

    /// The next time it is not new to them.
    pub(super) fn knows_whats_new(&mut self) {
        if let Some(ToTry { nth, .. }) = self.to_try {
            self.change(|settings| settings.known_news = nth + 1);
        }
    }
}
