//! What the user chose.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::ops::RangeInclusive;
use std::path::Path;

use freefall_hands::Tolerance;
use freefall_kernel::private;
use freefall_protocol::Mode;
use freefall_stage::{Speed, TextSize};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::shortcut::{Shortcut, TalkKey};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// It has done something for them, and they know where it lives: nobody
    /// has to tell them any more how it goes.
    pub welcomed: bool,
    /// Of all that was ever new, they know so many, from the oldest.
    pub known_news: usize,

    // What it may do.
    /// With their mouse and keyboard, or behind their windows.
    pub mode: Mode,
    /// It may use them.
    pub drive: bool,
    /// Nothing is sent, deleted or closed before they say yes. Otherwise they
    /// see what is about to happen, and have a moment to stop it.
    pub ask_first: bool,
    /// How many seconds they have for that.
    pub countdown: u8,
    /// It waits for no no, and does what they say though they may go on.
    pub ultra_fast: bool,
    pub tolerance: Tolerance,

    // What it sees, and who else does.
    /// The only app it sees and works in. `None`: the whole screen.
    pub only_app: Option<String>,
    /// Its own windows are in the pictures too.
    pub sees_itself: bool,
    /// The companies they agreed to share with. `None`: nobody asked them yet.
    pub agreed: Option<BTreeSet<String>>,
    /// Remember their last tasks and what they prefer.
    pub memory: bool,
    /// Keep what they ask for and what came of it, on this Mac and for two
    /// weeks.
    pub record: bool,

    // What it shows.
    pub companion: bool,
    pub follows_pointer: bool,
    pub speed: Speed,
    /// How large an answer is, and all that the companion says and asks.
    pub text_size: TextSize,
    /// The model finds its drawings in the pictures.
    pub drawings_seen: bool,

    /// `vendor:model`. `None`: as the brain's settings say.
    pub model: Option<String>,

    // Voice.
    /// It hears them all the time, and not only while they hold the talk keys.
    pub live: bool,
    /// The microphone, by the id macOS gives it. `None`: the one of the system.
    pub microphone: Option<String>,
    /// Who writes down what they say. `None`: as the brain's settings say.
    pub speech: Option<String>,
    /// The language they speak, such as `es`. Empty: detect it.
    pub language: String,
    /// Their own words, as they write them, and the newest at the end: names
    /// of people and of what they work with.
    pub words: Vec<String>,
    /// All that they say is recorded and kept for some days, so that they can
    /// find out what the speech model made of it.
    pub records_voice: bool,
    /// Read the answers aloud.
    pub speaks: bool,
    /// Which voice of the system. `None`: the usual one.
    pub voice: Option<String>,
    /// From 0 to 1.
    pub rate: f64,

    // Shortcuts.
    /// `None`: Control twice.
    pub talk: Option<Shortcut>,
    pub open: Option<Shortcut>,
    /// Besides Esc twice.
    pub stop: Option<Shortcut>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            welcomed: false,
            known_news: 0,
            mode: Mode::Drive,
            drive: true,
            ask_first: false,
            countdown: 3,
            ultra_fast: false,
            tolerance: Tolerance::default(),
            only_app: None,
            sees_itself: false,
            agreed: None,
            memory: true,
            record: false,
            companion: true,
            follows_pointer: true,
            speed: Speed::default(),
            text_size: TextSize::default(),
            drawings_seen: true,
            model: None,
            live: true,
            microphone: None,
            speech: None,
            language: String::new(),
            words: vec![],
            records_voice: false,
            speaks: false,
            voice: None,
            rate: 0.5,
            talk: None,
            open: Some(Shortcut::open()),
            stop: None,
        }
    }
}

impl Settings {
    /// As short and as long as it can be.
    pub const COUNTDOWN: RangeInclusive<u8> = 1..=10;

    /// Who is asked needs no countdown.
    pub fn counts_down(&self) -> bool {
        !self.ask_first && !self.ultra_fast
    }

    pub fn count_down(&mut self, on: bool) {
        self.ultra_fast = !on;
        self.ask_first &= !on;
    }

    /// When this is turned off again, it is as it was before: who had a
    /// countdown is not without one all of a sudden.
    pub fn ask(&mut self, on: bool) {
        self.ask_first = on;
    }

    pub fn load(file: &Path) -> Settings {
        Settings::read(&fs::read(file).unwrap_or_default())
    }

    pub fn save(&self, file: &Path) -> io::Result<()> {
        private::replace(file, &serde_json::to_vec_pretty(self)?)
    }

    /// Another version may have written them, or the user by hand: what
    /// nobody understands is as if it was not there, and the rest holds.
    fn read(text: &[u8]) -> Settings {
        let given: Map<String, Value> = serde_json::from_slice(text).unwrap_or_default();
        let alone = |(name, value): &(String, Value)| serde_json::from_value::<Settings>(json!({name: value})).is_ok();
        let understood: Map<_, _> = given.into_iter().filter(alone).collect();
        let mut settings: Settings = serde_json::from_value(understood.into()).unwrap_or_default();
        settings.tidy();
        settings
    }

    /// Whatever the file or a control says, these hold afterwards.
    pub fn tidy(&mut self) {
        let (least, most) = Settings::COUNTDOWN.into_inner();
        self.countdown = self.countdown.clamp(least, most);
        self.rate = if self.rate.is_finite() {
            self.rate.clamp(0.0, 1.0)
        } else {
            0.5
        };
        // Nothing offers the others any more.
        if self.mode != Mode::Drive {
            self.mode = Mode::Background;
        }
        self.drive |= self.mode == Mode::Drive;
        let blank = |text: &mut Option<String>| {
            if text.as_ref().is_some_and(|text| text.trim().is_empty()) {
                *text = None;
            }
        };
        for text in [&mut self.only_app, &mut self.model, &mut self.speech] {
            blank(text);
        }
        // Whoever writes one again writes it another way.
        let mut known = BTreeSet::new();
        let words = self.words.iter().rev();
        let words = words.map(|word| word.split_whitespace().collect::<Vec<_>>().join(" "));
        let words = words.filter(|word| !word.is_empty() && known.insert(word.to_lowercase()));
        let words: Vec<String> = words.collect();
        self.words = words.into_iter().rev().collect();
        // Earlier ones keep their keys.
        let mut used: Vec<Shortcut> = vec![];
        for shortcut in [&mut self.talk, &mut self.open, &mut self.stop] {
            if shortcut.as_ref().is_some_and(|s| s.refusal(&used).is_some()) {
                *shortcut = None;
            }
            used.extend(shortcut.clone());
        }
    }

    pub fn talk_key(&self) -> TalkKey {
        self.talk.clone().map_or(TalkKey::ControlTwice, TalkKey::Keys)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_ready_at_once_and_shares_nothing_before_they_agree() {
        let settings = Settings::load(Path::new("/nowhere/settings.json"));
        assert_eq!(settings, Settings::default());
        assert_eq!((settings.mode, settings.drive), (Mode::Drive, true));
        assert_eq!(settings.agreed, None);
        assert!(!settings.speaks && !settings.record && !settings.records_voice);
    }

    #[test]
    fn it_asks_for_no_permission_unless_they_want_that() {
        assert!(!Settings::default().ask_first);
        // Every version before saved this, and nobody had chosen it.
        assert!(!Settings::read(br#"{"confirmations": true}"#).ask_first);
        assert!(Settings::read(br#"{"ask_first": true}"#).ask_first);
    }

    /// Whether it counts down, and whether it asks: the switches that they see.
    fn before_it_acts(settings: &Settings) -> [bool; 2] {
        [settings.counts_down(), settings.ask_first]
    }

    #[test]
    fn it_counts_down_or_asks_or_does_it_at_once() {
        let mut settings = Settings::default();
        assert_eq!(before_it_acts(&settings), [true, false]);
        settings.ask(true);
        assert_eq!(before_it_acts(&settings), [false, true], "one turns the other off");
        settings.count_down(true);
        assert_eq!(before_it_acts(&settings), [true, false]);
        settings.count_down(false);
        assert_eq!(before_it_acts(&settings), [false, false]);
        assert!(settings.ultra_fast, "the brain hears of it");
        settings.count_down(true);
        assert!(!settings.ultra_fast);
        for on in [true, false] {
            settings.count_down(on);
            settings.ask(true);
            assert_eq!(before_it_acts(&settings), [false, true]);
            settings.ask(false);
            assert_eq!(before_it_acts(&settings), [on, false], "as it was before");
        }
        assert_eq!(settings.countdown, Settings::default().countdown);
    }

    #[test]
    fn who_wrote_both_by_hand_is_asked() {
        for text in [
            r#"{"ask_first": true, "ultra_fast": false}"#,
            r#"{"ask_first": true, "ultra_fast": true}"#,
        ] {
            let settings = Settings::read(text.as_bytes());
            assert_eq!(before_it_acts(&settings), [false, true], "{text}");
        }
    }

    #[test]
    fn who_had_it_ultra_fast_has_no_countdown_and_the_rest_as_it_was() {
        let settings = Settings::read(br#"{"ultra_fast": true}"#);
        assert_eq!(before_it_acts(&settings), [false, false]);
        assert_eq!(
            settings,
            Settings {
                ultra_fast: true,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn it_uses_their_mouse_or_works_behind_their_windows() {
        let read = |text: &[u8]| {
            let settings = Settings::read(text);
            (settings.mode, settings.drive)
        };
        assert_eq!(
            read(br#"{"mode": "background", "drive": false}"#),
            (Mode::Background, false)
        );
        assert_eq!(read(br#"{"mode": "drive", "drive": false}"#), (Mode::Drive, true));
        for gone in ["dry-run", "guide"] {
            let text = json!({"mode": gone, "drive": true}).to_string();
            assert_eq!(read(text.as_bytes()).0, Mode::Background, "{gone}");
        }
    }

    #[test]
    fn it_hears_them_until_they_turn_that_off() {
        assert!(Settings::default().live && Settings::read(br#"{"welcomed": true}"#).live);
        assert!(!Settings::read(br#"{"live": false}"#).live);
    }

    #[test]
    fn answers_are_as_large_as_before_until_they_choose() {
        let size = |text: &[u8]| Settings::read(text).text_size;
        assert_eq!(size(br#"{"welcomed": true}"#), TextSize::Standard);
        assert_eq!(size(br#"{"text_size": "large"}"#), TextSize::Large);
        assert_eq!(size(br#"{"text_size": "huge"}"#), TextSize::Standard);
    }

    #[test]
    fn come_back_as_they_were() {
        let mut settings = Settings {
            mode: Mode::Drive,
            drive: true,
            tolerance: Tolerance::Assistive,
            only_app: Some("Notes".into()),
            agreed: Some(["Anthropic".into()].into()),
            speed: Speed::Fast,
            text_size: TextSize::ExtraLarge,
            model: Some("claude-code:claude-opus-5-6".into()),
            live: false,
            words: vec!["STAGE".into(), "Supabase".into()],
            talk: Some("option+cmd+k".parse().unwrap()),
            open: None,
            ..Settings::default()
        };
        settings.tidy();
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("Freefall/settings.json");
        settings.save(&file).unwrap();
        assert_eq!(Settings::load(&file), settings);
    }

    #[test]
    fn what_nobody_understands_leaves_the_rest_alone() {
        let settings = Settings::read(br#"{"tolerance": "none", "mode": 7, "from_tomorrow": [], "countdown": 5}"#);
        assert_eq!(
            settings,
            Settings {
                countdown: 5,
                ..Settings::default()
            }
        );
        assert_eq!(Settings::read(b"{half a file"), Settings::default());
    }

    /// Nothing turned it on again.
    #[test]
    fn who_had_paused_the_drawings_has_them_back() {
        let settings = Settings::read(br#"{"drawing": false, "live": false}"#);
        assert_eq!(
            settings,
            Settings {
                live: false,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn what_cannot_be_is_put_right() {
        let settings = Settings::read(
            br#"{"countdown": 200, "rate": -3, "only_app": " ", "model": "",
                "talk": "cmd+space", "stop": "shift+cmd+space"}"#,
        );
        assert_eq!(
            settings,
            Settings {
                countdown: 10,
                rate: 0.0,
                ..Settings::default()
            }
        );
        assert_eq!(Settings::read(br#"{"countdown": 0}"#).countdown, 1);
    }

    #[test]
    fn their_words_are_there_once_and_as_they_wrote_them_last() {
        let settings = Settings::read(br#"{"words": ["stage", " Ada  Byron ", "", "Kontext", "STAGE", " "]}"#);
        assert_eq!(settings.words, ["Ada Byron", "Kontext", "STAGE"]);
    }

    #[test]
    fn who_did_not_choose_other_keys_talks_with_control_twice() {
        let mut settings = Settings::default();
        assert_eq!(settings.talk_key(), TalkKey::ControlTwice);
        settings.talk = Some(Shortcut::open());
        assert_eq!(settings.talk_key(), TalkKey::Keys(Shortcut::open()));
    }
}
