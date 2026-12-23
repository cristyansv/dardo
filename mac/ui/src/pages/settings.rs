//! The settings: all there is to set, on one page.

use freefall_app::{Modifier, Settings, TalkKey, Update, View, Wish};
use freefall_stage::TextSize;
use freefall_stage::brand::NAME;
use freefall_voice::login_item::State;

use super::capital;
use super::version::news;
use crate::own::{Login, Own, Todo, Window};
use crate::page::{Item, Keys, Page, Row, button, choice, label, line, seconds, switch, title};

/// Where its code is, and where one says that something does not work.
const HOME: &str = "https://github.com/manurueda/dardo";

pub fn page(view: &View, own: &Own) -> Page {
    let settings = &view.settings;
    let is_kept = switch(settings.record, |on, own| {
        own.change(move |settings| settings.record = on);
    });
    let words = button("Open", |own| own.open(Window::MyWords)).named("Open my words");
    let sent = button("Read", |own| own.open(Window::FirstSteps)).named("Read what is sent");
    let history = button("Open", |own| own.open(Window::History)).named("Open the history");
    let voice = [microphone(settings, own), line("My words").with(words)];
    let last = [
        line("Keep what I ask and what came of it, for 14 days").with(is_kept),
        line("What is sent").with(sent),
        line("History").with(history),
        version(view),
    ];
    let first = vec![title("Settings")];
    let all = [
        first,
        at_login(&own.login),
        talk_key(settings, own),
        voice.into(),
        recordings(view),
        vec![text_size(settings)],
        before_it_acts(settings),
        last.into(),
    ];
    Page(all.into_iter().flatten().collect())
}

/// What there is of them is said as long as there is any, also when the switch
/// is off.
fn recordings(view: &View) -> Vec<Row> {
    let records = switch(view.settings.records_voice, |on, own| {
        own.change(move |settings| settings.records_voice = on);
    });
    let records = line("Record my voice, for 7 days").with(records);
    let much = match view.recorded.as_secs() / 60 {
        _ if view.recorded.is_zero() => return vec![records],
        0 => "Less than a minute".to_owned(),
        1 => "1 minute".to_owned(),
        minutes => format!("{minutes} minutes"),
    };
    let delete = button("Delete", |own| own.wish(Wish::DeleteRecordings)).named("Delete what is recorded");
    vec![records, label(format!("{much} recorded")).close().with(delete)]
}

/// It counts down or it asks: each switch turns the other off, and asking no
/// more brings the countdown back that was there. With both off it does it at
/// once.
fn before_it_acts(settings: &Settings) -> Vec<Row> {
    let counts = switch(settings.counts_down(), |on, own| {
        own.change(move |settings| settings.count_down(on));
    });
    let within = seconds(settings.countdown, Settings::COUNTDOWN, |seconds, own| {
        own.change(move |settings| settings.countdown = seconds);
    });
    let asks = switch(settings.ask_first, |on, own| {
        own.change(move |settings| settings.ask(on));
    });
    let mut rows = vec![line("Count down before it sends, deletes or closes").with(counts)];
    if settings.counts_down() {
        rows.push(line("Seconds to cancel").with(within));
    }
    rows.push(line("Ask me before it sends, deletes or closes").with(asks));
    rows
}

/// And where it comes from: a newer one that does not come by itself is there
/// to be fetched.
fn version(view: &View) -> Row {
    let (title, page) = match &view.update {
        Some(Update::Out(release)) => ("Download", release.page.to_string()),
        _ => ("GitHub", HOME.to_owned()),
    };
    let home = button(title, move |own| own.todo.push(Todo::Browse(page.clone())));
    let version = line(format!("{NAME} {}", view.version));
    version.noted(news(view)).loose().with(home)
}

fn at_login(Login { state, trouble }: &Login) -> Vec<Row> {
    // Only an app in its bundle can.
    if *state == State::Unavailable {
        return vec![];
    }
    let opens = switch(*state != State::Off, |on, own| own.todo.push(Todo::OpenAtLogin(on)));
    let is_waiting = *state == State::NeedsApproval;
    let approve = is_waiting.then(|| "Approve it in System Settings > General > Login Items".to_owned());
    let wrong = trouble.as_deref().map(capital).or(approve);
    with_a_note(line("Open at login").with(opens), wrong)
}

fn talk_key(settings: &Settings, own: &Own) -> Vec<Row> {
    let row = line("Mute and unmute");
    if own.is_recording {
        let cancel = button("Cancel", |own| own.record(false));
        return with_a_note(row.noted("Press the keys").with(cancel), own.refusal.clone());
    }
    let now = settings.talk_key();
    let mut keys = vec![TalkKey::ControlTwice, now.clone()];
    keys.dedup();
    let keys = keys.into_iter().map(|key| (to_press(&key, own), Some(key)));
    let keys = keys.chain([("Other keys…".to_owned().into(), None)]);
    let keys = keys.map(|(item, key)| (key, item)).collect();
    let trouble = own.keyboard.trouble(&now);
    let how = trouble.is_none().then(|| how_to_mute(&now));
    let keys = choice(keys, &Some(now), |key, own| match key.clone() {
        Some(TalkKey::ControlTwice) => own.change(|settings| settings.talk = None),
        Some(TalkKey::Keys(keys)) => own.change(|settings| settings.talk = Some(keys)),
        None => own.record(true),
    });
    with_a_note(row.hinted(how.unwrap_or_default()).with(keys), trouble)
}

fn to_press(key: &TalkKey, own: &Own) -> Item {
    let keys = match key {
        TalkKey::ControlTwice => Keys::Twice {
            cap: Modifier::Control.cap(),
            has_light: own.keyboard.trouble(key).is_none(),
        },
        TalkKey::Keys(keys) => Keys::Together(keys.caps()),
    };
    Item {
        words: key.words(),
        keys: Some(keys),
    }
}

/// Nobody would guess the last of it.
fn how_to_mute(key: &TalkKey) -> String {
    match key {
        TalkKey::ControlTwice => {
            "Press Control twice to mute, and twice again to unmute. To say one thing while muted, \
                                  keep it down the second time."
                .into()
        }
        TalkKey::Keys(keys) => {
            format!("Press {keys} to mute, and once more to unmute. To say one thing while muted, hold them down.")
        }
    }
}

fn with_a_note(row: Row, note: Option<String>) -> Vec<Row> {
    let note = note.map(|note| label(note).wrapped().close());
    [Some(row), note].into_iter().flatten().collect()
}

fn microphone(settings: &Settings, own: &Own) -> Row {
    let here = own
        .microphones
        .iter()
        .map(|one| (Some(one.id.clone()), one.name.clone()));
    let mut options: Vec<_> = [(None, "System default".to_owned())].into_iter().chain(here).collect();
    if !options.iter().any(|(id, _)| *id == settings.microphone) {
        options.push((settings.microphone.clone(), "One that is not connected".into()));
    }
    line("Microphone").with(choice(options, &settings.microphone, |id, own| {
        let id = id.clone();
        own.change(move |settings| settings.microphone = id);
    }))
}

fn text_size(settings: &Settings) -> Row {
    let sizes = [
        (TextSize::Standard, "Standard"),
        (TextSize::Large, "Large"),
        (TextSize::ExtraLarge, "Extra large"),
    ];
    let sizes = sizes.map(|(size, name)| (size, name.to_owned())).into();
    line("Text size of answers").with(choice(sizes, &settings.text_size, |size, own| {
        let size = *size;
        own.change(move |settings| settings.text_size = size);
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use freefall_app::{Cap, Shortcut};
    use freefall_voice::Input;

    use super::*;
    use crate::testing::samples::{ready, release, with_keys, with_news};

    const MUTE: &str = "Mute and unmute";
    const COUNTS: &str = "Count down before it sends, deletes or closes";
    const SECONDS: &str = "Seconds to cancel";
    const ASKS: &str = "Ask me before it sends, deletes or closes";
    const OTHERS: &str = "Other keys…";
    const KEEP: &str = "Keep what I ask and what came of it, for 14 days";
    const RECORD: &str = "Record my voice, for 7 days";

    fn with(settings: Settings) -> View {
        View {
            settings: Arc::new(settings),
            ..View::default()
        }
    }

    fn shown(own: &Own) -> Page {
        page(&ready(), own)
    }

    fn keys(text: &str) -> Shortcut {
        text.parse().unwrap()
    }

    /// What is under the pointer on the row with the keys to mute.
    fn how(page: &Page) -> &str {
        &page.0.iter().find(|row| row.words == MUTE).unwrap().tip
    }

    #[test]
    fn there_is_only_this() {
        assert_eq!(
            shown(&Own::default()).words(),
            [
                "Settings",
                "Open at login",
                MUTE,
                "Microphone",
                "My words",
                RECORD,
                "Text size of answers",
                COUNTS,
                SECONDS,
                ASKS,
                KEEP,
                "What is sent",
                "History",
                &format!("{NAME} 1.2.3"),
            ]
        );
    }

    #[test]
    fn a_control_changes_its_own_setting_and_no_other() {
        let mut own = Own {
            microphones: vec![Input {
                id: "2".into(),
                name: "AirPods".into(),
            }],
            ..Own::default()
        };
        let usual = Settings::default();
        let page = shown(&own);
        page.turn(KEEP, !usual.record, &mut own);
        page.turn(RECORD, !usual.records_voice, &mut own);
        page.choose("Microphone", "AirPods", &mut own);
        page.choose("Text size of answers", "Large", &mut own);
        page.set(SECONDS, 5, &mut own);
        let expected = Settings {
            countdown: 5,
            record: !usual.record,
            records_voice: !usual.records_voice,
            microphone: Some("2".into()),
            text_size: TextSize::Large,
            ..usual.clone()
        };
        assert_eq!(own.changed(&usual), expected);
        assert!(!shown(&Own::default()).is_on(KEEP), "until they want it");
    }

    #[test]
    fn of_two_switches_one_turns_the_other_off() {
        let mut own = Own::default();
        let mut settings = Settings::default();
        let shown = |settings: &Settings| page(&with(settings.clone()), &Own::default());
        assert!(shown(&settings).is_on(COUNTS));
        for (switch, on, counts, asks) in [
            (ASKS, true, false, true),
            (COUNTS, true, true, false),
            (ASKS, true, false, true),
            (ASKS, false, true, false),
            (COUNTS, false, false, false),
            (ASKS, true, false, true),
            (ASKS, false, false, false),
        ] {
            shown(&settings).turn(switch, on, &mut own);
            settings = own.changed(&settings);
            let page = shown(&settings);
            assert_eq!([page.is_on(COUNTS), page.is_on(ASKS)], [counts, asks], "{switch}: {on}");
            assert_eq!(page.has(SECONDS), counts, "they are there while it counts");
        }
    }

    #[test]
    fn they_choose_how_long_they_have_to_cancel() {
        let settings = Settings {
            countdown: 7,
            ..Settings::default()
        };
        let seconds = page(&with(settings), &Own::default()).seconds(SECONDS);
        assert_eq!((seconds.least, seconds.now, seconds.most), (1, 7, 10));
    }

    #[test]
    fn what_is_recorded_can_be_deleted_also_when_the_switch_is_off() {
        assert!(!shown(&Own::default()).is_on(RECORD));
        for (seconds, says) in [
            (4, "Less than a minute recorded"),
            (60, "1 minute recorded"),
            (14 * 60 + 59, "14 minutes recorded"),
        ] {
            let view = View {
                recorded: Duration::from_secs(seconds),
                ..ready()
            };
            let (page, mut own) = (page(&view, &Own::default()), Own::default());
            assert!(page.words().contains(&says), "{:?}", page.words());
            page.press("Delete what is recorded", &mut own);
            assert!(matches!(own.wishes()[..], [Wish::DeleteRecordings]));
        }
    }

    #[test]
    fn answers_come_in_three_sizes() {
        let sizes = vec!["Standard", "Large", "Extra large"];
        let options = |page: &Page| {
            let (options, chosen) = page.options("Text size of answers");
            assert_eq!(options, sizes);
            chosen.map(str::to_owned)
        };
        assert_eq!(options(&shown(&Own::default())).as_deref(), Some("Standard"));
        let large = Settings {
            text_size: TextSize::ExtraLarge,
            ..Settings::default()
        };
        assert_eq!(
            options(&page(&with(large), &Own::default())).as_deref(),
            Some("Extra large")
        );
    }

    #[test]
    fn a_microphone_that_is_gone_stays_the_one() {
        let settings = Settings {
            microphone: Some("2".into()),
            ..Settings::default()
        };
        let page = page(&with(settings), &Own::default());
        assert_eq!(
            page.options("Microphone"),
            (
                vec!["System default", "One that is not connected"],
                Some("One that is not connected")
            )
        );
    }

    #[test]
    fn it_leads_to_their_words_to_what_is_sent_to_the_history_and_to_its_home() {
        let mut own = Own::default();
        let page = shown(&own);
        page.press("Open my words", &mut own);
        page.press("Read what is sent", &mut own);
        page.press("Open the history", &mut own);
        page.press("GitHub", &mut own);
        let [
            Todo::Open(Window::MyWords),
            Todo::Open(Window::FirstSteps),
            Todo::Open(Window::History),
            Todo::Browse(home),
        ] = &own.todo[..]
        else {
            panic!("four things to do");
        };
        assert_eq!(home, HOME);
    }

    #[test]
    fn a_newer_version_comes_by_itself_or_is_there_to_be_fetched() {
        let mut own = Own::default();
        let comes = page(&with_news(Update::Coming(release())), &own);
        assert_eq!(comes.words().last(), Some(&"Updating to 9.0.1"));
        assert!(comes.has("GitHub"));
        page(&with_news(Update::Out(release())), &own).press("Download", &mut own);
        assert!(matches!(&own.todo[..], [Todo::Browse(page)] if *page == release().page.to_string()));
    }

    #[test]
    fn it_opens_at_login_when_macos_lets_it() {
        let with = |state| {
            let login = Login { state, trouble: None };
            shown(&Own {
                login,
                ..Own::default()
            })
        };
        let mut own = Own::default();
        assert!(!with(State::Off).is_on("Open at login"));
        with(State::Off).turn("Open at login", true, &mut own);
        assert!(matches!(own.todo[..], [Todo::OpenAtLogin(true)]));
        assert!(with(State::On).is_on("Open at login"));
        // The user has to approve it in the System Settings, and can take it back here.
        let waits = with(State::NeedsApproval);
        assert!(waits.is_on("Open at login"));
        assert_eq!(
            waits.words()[2],
            "Approve it in System Settings > General > Login Items"
        );
        assert!(!with(State::Unavailable).has("Open at login"));
    }

    #[test]
    fn it_says_why_macos_did_not_let_it() {
        let login = Login {
            state: State::Off,
            trouble: Some("could not turn on opening at login: not allowed".into()),
        };
        let page = shown(&Own {
            login,
            ..Own::default()
        });
        assert!(!page.is_on("Open at login"));
        assert_eq!(page.words()[2], "Could not turn on opening at login: not allowed");
    }

    #[test]
    fn the_next_keys_they_press_are_the_ones_to_talk() {
        let mut own = Own::default();
        assert_eq!(
            shown(&own).options(MUTE),
            (vec!["Control twice", OTHERS], Some("Control twice"))
        );
        shown(&own).choose(MUTE, OTHERS, &mut own);
        assert!(shown(&own).words().contains(&"Press the keys"));
        own.pressed(keys("option+cmd+k"), &Settings::default());
        let settings = own.changed(&Settings::default());
        assert_eq!(settings.talk, Some(keys("option+cmd+k")));
        // Nobody asked for these.
        own.pressed(keys("option+cmd+j"), &Settings::default());
        assert!(own.todo.is_empty());

        let page = page(&with(settings.clone()), &own);
        let theirs = "Option, Command and K";
        assert_eq!(
            page.options(MUTE),
            (vec!["Control twice", theirs, OTHERS], Some(theirs))
        );
        assert!(how(&page).starts_with("Press ⌥⌘K to mute"));
        page.choose(MUTE, theirs, &mut own);
        assert_eq!(own.changed(&settings).talk, settings.talk);
        page.choose(MUTE, "Control twice", &mut own);
        assert_eq!(own.changed(&settings).talk, None);
    }

    #[test]
    fn the_keys_to_mute_look_as_on_the_keyboard() {
        let cap = |sign, name: &str| Cap {
            sign,
            name: name.into(),
        };
        let twice = |has_light| Keys::Twice {
            cap: cap(Some('⌃'), "control"),
            has_light,
        };
        let mut own = Own::default();
        assert_eq!(shown(&own).keys(MUTE), [Some(&twice(true)), None]);
        let theirs = Keys::Together(vec![cap(Some('⌥'), "option"), cap(None, "space")]);
        own.keyboard.dictates = true;
        let page = page(&with_keys("option+space"), &own);
        assert_eq!(page.keys(MUTE), [Some(&twice(false)), Some(&theirs), None]);
    }

    #[test]
    fn how_to_mute_is_under_the_pointer_unless_the_keys_do_something_else() {
        let mut own = Own::default();
        assert!(how(&shown(&own)).starts_with("Press Control twice to mute, and twice again"));
        own.keyboard.dictates = true;
        let page = shown(&own);
        assert_eq!(how(&page), "");
        assert!(page.words()[3].starts_with("macOS starts its own dictation"));
    }

    #[test]
    fn esc_or_cancel_leaves_them_as_they_were() {
        let mut own = Own::default();
        shown(&own).choose(MUTE, OTHERS, &mut own);
        own.pressed(keys("escape"), &Settings::default());
        assert!(shown(&own).has(MUTE));
        shown(&own).choose(MUTE, OTHERS, &mut own);
        shown(&own).press("Cancel", &mut own);
        assert!(shown(&own).has(MUTE));
        assert!(own.todo.is_empty());
    }

    #[test]
    fn keys_they_cannot_have_are_refused_and_it_waits_for_others() {
        let mut own = Own::default();
        shown(&own).choose(MUTE, OTHERS, &mut own);
        for (refused, why) in [
            ("cmd+space", "Spotlight"),
            ("shift+cmd+space", "already a Freefall shortcut"),
        ] {
            own.pressed(keys(refused), &Settings::default());
            let words = shown(&own).words().join("\n");
            assert!(words.contains(why) && words.contains("Press the keys"), "{words}");
        }
        own.pressed(keys("option+cmd+k"), &Settings::default());
        assert_eq!(own.changed(&Settings::default()).talk, Some(keys("option+cmd+k")));
        assert!(!shown(&own).words().join("\n").contains("already"));
    }

    #[test]
    fn it_says_when_another_app_has_them() {
        let mut own = Own::default();
        let theirs = keys("option+cmd+k");
        own.keyboard.taken = vec![theirs.clone()];
        let page = page(
            &with(Settings {
                talk: Some(theirs),
                ..Settings::default()
            }),
            &own,
        );
        assert!(page.words().contains(&"Another app uses ⌥⌘K. Pick other keys."));
    }
}
