//! What a line of the brain asks of the app.

use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use freefall_hands::{Action, Order, Refusal, Use};
use freefall_lines::{Command, Verb, received};
use freefall_protocol::{Mode, NotDone, WireCommand};
use freefall_system::Point;

use super::frames::Frames;
use super::tables::Tables;
use super::told::On;

pub struct Wanted {
    /// The line as it was read.
    pub line: Command,
    pub mode: Mode,
    pub what: What,
    /// It is there to send what is written.
    pub sends: bool,
}

pub enum What {
    /// The brain does it by itself, and only hears that it was its turn.
    Nothing,
    Rest(Duration),
    Show(Box<On>),
    /// `at`: where the user sees it happen.
    Do {
        order: Order,
        at: Option<Point>,
    },
}

impl Wanted {
    /// `mode`: the one the user chose.
    pub fn read(line: &WireCommand, mode: Mode, frames: &Frames, tables: &Tables) -> Result<Wanted, Refusal> {
        let mode = match line.mode {
            // To say what it would do is always fine.
            Some(Mode::DryRun) => Mode::DryRun,
            Some(other) if other != mode => return Err(Refusal::new(NotDone::ModeUnavailable)),
            _ => mode,
        };
        let row = match &line.element {
            // Of a table that is gone: the brain plans again on a newer one.
            Some(element) => Some(tables.find(element).ok_or_else(|| Refusal::new(NotDone::StaleTarget))?),
            None => None,
        };
        let picture = frames.mapping(line.frame_seq);
        let size = picture.map(|picture| (picture.width, picture.height));
        let command = received(line, size, row.map(|row| &row.info), false).map_err(Refusal::told)?;
        let element = row.map(|row| (row.element.clone(), row.facts.clone()));
        let what = match (&command.verb, element) {
            (Verb::Say(_) | Verb::Done(_) | Verb::Note(_) | Verb::Task(_) | Verb::Inspect(_), _) => What::Nothing,
            (Verb::Wait(ms), _) => What::Rest(Duration::from_millis(*ms)),
            (Verb::Point(..) | Verb::Draw(_) | Verb::Erase(_) | Verb::Clear, element) => {
                What::Show(Box::new(On { picture, element }))
            }
            (Verb::Open(what), _) => What::Do {
                order: Order::Open(what.clone()),
                at: None,
            },
            (Verb::Tab(tab), _) => What::Do {
                order: Order::Tab(tab.clone()),
                at: None,
            },
            (Verb::Cancel { any }, _) => What::Do {
                order: Order::Cancel { any: *any },
                at: None,
            },
            (Verb::Copy(_), _) => What::Do {
                order: Order::Copy(copied(line)),
                at: None,
            },
            (Verb::Use(_, deed), Some((element, as_it_was))) => What::Do {
                at: as_it_was.area.map(|area| area.center()),
                order: Order::Use(Box::new(Use {
                    element,
                    as_it_was,
                    deed: deed.clone(),
                    seen: frames.mapping(None).map(|last| last.area).unwrap_or_default(),
                    only_ax: line.ax_only == Some(true),
                })),
            },
            _ => What::Do {
                order: Order::Act(Action::read(&command, picture)?),
                at: command
                    .point()
                    .zip(picture)
                    .map(|((x, y), picture)| picture.on_screen(x as f64, y as f64)),
            },
        };
        Ok(Wanted {
            line: command,
            mode,
            what,
            sends: line.sends == Some(true),
        })
    }
}

/// The hands refuse a copy of nothing.
fn copied(line: &WireCommand) -> Vec<u8> {
    let image = line.image.as_ref();
    let png = image.and_then(|image| BASE64_STANDARD.decode(&image.png).ok());
    png.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use freefall_eyes::{Row, Shot, Table};
    use freefall_kernel::SessionClock;
    use freefall_lines::{Deed, Reach};
    use freefall_protocol::brain::AxElement;
    use freefall_protocol::{ElementRef, WireImage};
    use freefall_system::testing::FakeElement;
    use freefall_system::{Handle, Mapping, Rect};

    use super::*;

    /// 200 x 100 pixels of a screen of 400 x 200 points, and the button Save.
    /// Since then came a picture of a smaller part.
    struct Seen {
        frames: Frames,
        tables: Tables,
        save: Handle,
    }

    fn seen() -> Seen {
        let mapping = Mapping {
            width: 200,
            height: 100,
            display: 1,
            area: Rect::new(0.0, 0.0, 400.0, 200.0),
        };
        let shot = Shot {
            jpeg: vec![],
            mapping,
            windows: None,
            changed: None,
            captured: std::time::Instant::now(),
        };
        let mut frames = Frames::default();
        let clock = SessionClock::start();
        frames.add(&shot, clock);
        let part = Mapping {
            width: 100,
            area: LAST,
            ..mapping
        };
        frames.add(&Shot { mapping: part, ..shot }, clock);
        let save = FakeElement::new("AXButton")
            .titled("Save")
            .placed(Rect::new(10.0, 20.0, 30.0, 40.0));
        let save: Handle = save;
        let row = Row {
            info: AxElement {
                n: Some(3),
                role: "AXButton".into(),
                title: Some("Save".into()),
                ..AxElement::default()
            },
            element: save.clone(),
            facts: save.facts().unwrap(),
        };
        let mut tables = Tables::default();
        let rows = vec![row];
        tables.add(Table { rows, cut: false }, mapping, 1);
        Seen { frames, tables, save }
    }

    const LAST: Rect = Rect::new(0.0, 0.0, 200.0, 200.0);

    fn line(text: &str) -> WireCommand {
        WireCommand {
            cmd_id: "c_1".into(),
            line: text.into(),
            frame_seq: Some(1),
            mode: Some(Mode::Background),
            element: None,
            ax_only: None,
            image: None,
            reach: None,
            sends: None,
        }
    }

    fn on_save(text: &str) -> WireCommand {
        let element = Some(ElementRef {
            table: "e1".into(),
            n: 3,
        });
        WireCommand { element, ..line(text) }
    }

    fn read(line: &WireCommand) -> Result<Wanted, String> {
        let Seen { frames, tables, .. } = seen();
        Wanted::read(line, Mode::Background, &frames, &tables).map_err(|refused| refused.error.into())
    }

    fn what(line: &WireCommand) -> What {
        read(line).unwrap().what
    }

    fn why(line: &WireCommand) -> String {
        read(line).err().expect("a refusal")
    }

    #[test]
    fn what_the_brain_does_by_itself_is_nothing_to_do() {
        for text in [
            "say \"Hello\"",
            "done \"ready\"",
            "note \"halfway\"",
            "task add \"tidy up\"",
            "inspect 1 2 30 40",
        ] {
            assert!(matches!(what(&line(text)), What::Nothing), "{text}");
        }
        assert!(matches!(what(&line("wait 300")), What::Rest(time) if time.as_millis() == 300));
    }

    #[test]
    fn a_click_is_where_the_picture_shows_it() {
        let What::Do { order, at } = what(&line("click 10 20")) else {
            panic!("an order")
        };
        let place = Point::new(21.0, 41.0);
        assert_eq!(at, Some(place));
        assert!(matches!(order, Order::Act(Action::Click { at, .. }) if at == place));
        assert!(matches!(
            what(&line("press cmd+t")),
            What::Do {
                order: Order::Act(Action::Press(_)),
                at: None
            }
        ));
        assert!(why(&line("click 900 20")).starts_with("bad_command: "), "outside of it");
    }

    #[test]
    fn a_scroll_goes_where_its_words_say() {
        // Without the words it is as far as the line says. With them that is
        // for apps that do not know them: this one takes a page of the picture.
        for (words, reach, points) in [
            (Some("next section"), Some(Reach::NextSection), 240.0),
            (Some("\"Usage\""), Some(Reach::Words("Usage".into())), 240.0),
            (None, None, 140.0),
        ] {
            let line = WireCommand {
                reach: words.map(String::from),
                ..line("scroll 10 20 0 70")
            };
            let What::Do {
                order: Order::Act(action),
                ..
            } = what(&line)
            else {
                panic!("an order")
            };
            let (at, by) = (Point::new(21.0, 41.0), (0.0, points));
            assert_eq!(action, Action::Scroll { at, by, reach });
        }
    }

    #[test]
    fn an_element_is_used_as_it_was_listed() {
        let wanted = read(&WireCommand {
            ax_only: Some(true),
            ..on_save("type #3 \"hello\"")
        });
        let wanted = wanted.unwrap();
        let What::Do {
            order: Order::Use(it),
            at,
        } = wanted.what
        else {
            panic!("a use")
        };
        assert_eq!(it.as_it_was, seen().save.facts().unwrap());
        assert_eq!((it.deed, it.only_ax), (Deed::Type("hello".into()), true));
        assert_eq!(it.seen, LAST, "what the brain sees now");
        assert_eq!(at, Some(Point::new(25.0, 40.0)));
        let gone = WireCommand {
            element: Some(ElementRef {
                table: "e0".into(),
                n: 3,
            }),
            ..line("press #3")
        };
        assert_eq!(why(&gone), "stale_target");
        assert!(why(&line("press #3")).starts_with("bad_command: "), "no element at all");
    }

    #[test]
    fn what_is_shown_is_on_the_picture_or_on_an_element() {
        let What::Show(on) = what(&line("circle 10 20 30")) else {
            panic!("a drawing")
        };
        assert!(on.element.is_none() && on.picture.unwrap().width == 200);
        for text in ["point #3 \"here\"", "box #3"] {
            assert!(
                matches!(what(&on_save(text)), What::Show(on) if on.element.is_some()),
                "{text}"
            );
        }
        assert!(matches!(what(&line("clear")), What::Show(_)));
    }

    #[test]
    fn what_an_app_asks_is_cancelled_wherever_it_is() {
        for (text, may_be_written_in) in [("cancel", false), ("cancel any", true)] {
            let What::Do {
                order: Order::Cancel { any },
                at: None,
            } = what(&line(text))
            else {
                panic!("an order without a place")
            };
            assert_eq!(any, may_be_written_in, "{text}");
        }
    }

    #[test]
    fn a_copy_brings_its_picture() {
        let copy = |png: &str| WireCommand {
            image: Some(WireImage {
                png: png.into(),
                width: None,
                height: None,
            }),
            ..line("copy 1 2 30 40")
        };
        let copied = |line: &WireCommand| match what(line) {
            What::Do {
                order: Order::Copy(png),
                ..
            } => png,
            _ => panic!("a copy"),
        };
        assert_eq!(copied(&copy("aGk=")), b"hi");
        assert!(copied(&copy("not base64")).is_empty());
    }

    #[test]
    fn a_line_never_acts_in_a_mode_the_user_did_not_choose() {
        let Seen { frames, tables, .. } = seen();
        let mode = |asked, chosen| {
            let line = WireCommand {
                mode: asked,
                ..line("press tab")
            };
            let read = Wanted::read(&line, chosen, &frames, &tables);
            read.map(|wanted| wanted.mode).map_err(|refused| refused.error)
        };
        assert_eq!(mode(Some(Mode::DryRun), Mode::Drive), Ok(Mode::DryRun));
        assert_eq!(mode(None, Mode::Background), Ok(Mode::Background));
        for (asked, chosen) in [
            (Mode::Drive, Mode::Background),
            (Mode::Background, Mode::Guide),
            (Mode::Drive, Mode::DryRun),
        ] {
            assert_eq!(mode(Some(asked), chosen), Err("mode_unavailable".into()));
        }
    }
}
