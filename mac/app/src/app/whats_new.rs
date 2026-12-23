//! What is new since they were here last, for them to try. They see it as a
//! list, and what they have said is crossed off.

use freefall_stage::WhatsNew;
use freefall_text::tongue::Tongue;

use super::App;
use crate::show::now;

/// Something new, in English and in Spanish.
struct New {
    title: [&'static str; 2],
    /// What they can say, and what comes of it.
    tries: &'static [([&'static str; 2], Outcome<'static>)],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Outcome<'a> {
    /// The agent has run this line.
    Ran(&'a str),
    /// What they asked for is on the list, and it is not its turn yet.
    Waits,
}

/// From the oldest. The settings say how many of them they know, so that a new
/// one goes to the end and none is taken out.
const ALL: [New; 2] = [
    New {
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
                Outcome::Ran("tab 1"),
            ),
            (
                ["Say “two” to go to the second", "Di «dos» y vas a la segunda"],
                Outcome::Ran("tab 2"),
            ),
        ],
    },
    New {
        title: [
            "New: you see what waits for its turn",
            "Nuevo: ves lo que espera su turno",
        ],
        tries: &[(
            [
                "Ask for something, and for one more thing while I do it",
                "Pídeme algo y, mientras lo hago, pídeme otra cosa",
            ],
            Outcome::Waits,
        )],
    },
];

/// Whoever is told how it goes has nothing new to learn.
pub(super) const ALL_OF_IT: usize = ALL.len();

/// The first thing that they do not know yet.
pub(super) struct ToTry {
    nth: usize,
    /// In one language from the start to the end. `None`: nobody has seen it.
    says: Option<WhatsNew>,
}

impl ToTry {
    /// `known`: so many of them.
    pub fn after(known: usize) -> Option<ToTry> {
        let is_new = known < ALL.len();
        is_new.then_some(ToTry { nth: known, says: None })
    }

    fn says(&mut self, tongue: Tongue) -> &mut WhatsNew {
        let New { title, tries } = &ALL[self.nth];
        let says = |(says, _): &([&'static str; 2], _)| (tongue.pick(*says).to_owned(), false);
        self.says.get_or_insert_with(|| WhatsNew {
            title: tongue.pick(*title).to_owned(),
            tries: tries.iter().map(says).collect(),
        })
    }
}

impl App {
    /// As long as somebody hears them say it. It waits until then.
    pub(super) fn show_whats_new(&mut self) {
        let is_heard = self.live.is_on() || self.view.settings.talk.is_some();
        let Some(to_try) = &mut self.to_try else { return };
        let says = is_heard.then(|| &*to_try.says(self.tongue));
        self.show.stage.whats_new(says, now());
    }

    /// This came of what they said.
    pub(super) fn has_tried(&mut self, outcome: Outcome) {
        let Some(to_try) = &mut self.to_try else { return };
        let mut tries = ALL[to_try.nth].tries.iter();
        if let Some(nth) = tries.position(|(_, new)| *new == outcome) {
            to_try.says(self.tongue).tries[nth].1 = true;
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
