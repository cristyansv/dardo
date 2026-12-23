//! Who gets what the app sees and hears. Nothing leaves the Mac before the
//! user agreed to everybody in it.

use std::collections::BTreeSet;

use freefall_kernel::Config;
use freefall_kernel::egress::{gets_words, speech_is_local};
use freefall_kernel::recipient::recipients;

use crate::settings::Settings;

/// Also when nobody gets anything else.
const UPDATES: &str =
    " Every two minutes Freefall asks GitHub for a newer version, and takes only one that its author signed.";

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sharing {
    /// Companies, and servers that are not on this Mac.
    to: Vec<String>,
    /// What the user says becomes text here.
    voice_stays: bool,
    /// All the time, and not only when the user asks for something.
    live: bool,
    /// Only Claude gets it, and their plan with it pays.
    is_on_their_plan: bool,
    /// It looks for newer versions of itself.
    updates: bool,
}

impl Sharing {
    /// With a brain that has these settings.
    pub fn of(config: &Config, live: bool) -> Sharing {
        let mut asked = vec![&config.provider, &config.decider, &config.stt];
        let mut voice_stays = speech_is_local(&config.stt, config);
        if live {
            asked.push(&config.live_provider);
            if !gets_words(&config.live_provider) {
                voice_stays = false;
                // It finds the places that the live model talks about.
                asked.extend(Some(&config.grounder).filter(|finder| config.missing_key(finder).is_none()));
            }
        }
        let asked = asked.into_iter().map(String::as_str);
        let others = asked.clone().filter(|spec| !spec.starts_with("claude-code:"));
        let is_on_their_plan = recipients(others, config).is_empty();
        let to = recipients(asked, config);
        Sharing {
            to,
            voice_stays,
            live,
            is_on_their_plan,
            updates: config.updates,
        }
    }

    pub fn to(&self) -> &[String] {
        &self.to
    }

    pub fn is_on_their_plan(&self) -> bool {
        self.is_on_their_plan
    }

    /// The ones the user has not agreed to.
    pub fn new_to(&self, agreed: Option<&BTreeSet<String>>) -> Vec<&str> {
        let known = |name: &&str| agreed.is_some_and(|agreed| agreed.contains(*name));
        self.to.iter().map(String::as_str).filter(|name| !known(name)).collect()
    }

    /// Also when nobody gets anything, the user is told so once.
    pub fn is_agreed(&self, agreed: Option<&BTreeSet<String>>) -> bool {
        agreed.is_some() && self.new_to(agreed).is_empty()
    }

    /// For whoever reads it before they agree, and at any time after that.
    pub fn sentence(&self, settings: &Settings) -> String {
        // Nobody asks GitHub before they have agreed.
        let asks = self.updates && settings.agreed.is_some();
        let updates = if asks { UPDATES } else { "" };
        format!("{}{updates}", self.of_the_user(settings))
    }

    fn of_the_user(&self, settings: &Settings) -> String {
        if self.to.is_empty() {
            return "Your screen and your voice stay on this Mac.".into();
        }
        // What nearly everybody reads, before anything else of the app. So it
        // has only what goes there, and in few words.
        if self.live && self.voice_stays && self.is_on_their_plan && settings.only_app.is_none() {
            return "Freefall listens until you mute it. It sends the words it hears and pictures of your screen to \
                    Claude, on your plan. Your voice stays on this Mac."
                .into();
        }
        let when = if self.live {
            "While Live is on"
        } else {
            "When you ask for something"
        };
        let mut what: Vec<String> = match &settings.only_app {
            Some(app) => vec![format!("the windows of {app}"), "the text in them".into()],
            None => vec!["your screen".into(), "the text in it".into()],
        };
        if !self.voice_stays {
            what.push("your voice".into());
        }
        if settings.memory {
            what.push("what you asked before".into());
        }
        let voice = if self.voice_stays {
            " Your voice stays on this Mac."
        } else {
            ""
        };
        format!("{when}, Freefall sends {} to {}.{voice}", list(&what), list(&self.to))
    }
}

/// "one", "one and two", "one, two and three".
pub fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The brain of whoever has no key: Claude Code plans, and a model on
    /// this Mac writes down what they say.
    fn claude() -> Config {
        Config {
            provider: "claude-code:claude-opus-5-6".into(),
            decider: "local".into(),
            stt: "cohere:transcribe-2-nano".into(),
            live_provider: "claude-code:claude-opus-5-6".into(),
            updates: false,
            ..Config::default()
        }
    }

    fn keys(names: &[&str]) -> Config {
        Config {
            env: names.iter().map(|name| (name.to_string(), "x".to_string())).collect(),
            ..Config::default()
        }
    }

    fn agreed(names: &[&str]) -> Option<BTreeSet<String>> {
        Some(names.iter().map(|name| name.to_string()).collect())
    }

    #[test]
    fn everybody_the_brain_asks_is_named_once() {
        let config = Config {
            provider: "openrouter:google/gemini-3.1-flash-lite".into(),
            decider: "openai:gpt-6-luna".into(),
            stt: "openai:gpt-4o-mini-transcribe".into(),
            ..Config::default()
        };
        assert_eq!(
            Sharing::of(&config, false).to(),
            ["OpenRouter (Google model)", "OpenAI"]
        );
        assert_eq!(Sharing::of(&claude(), false).to(), ["Anthropic"]);
    }

    #[test]
    fn a_server_on_another_computer_is_named() {
        let at = |url: &str| Config {
            provider: "ollama:qwen3-vl:4b".into(),
            base_urls: [("ollama".into(), url.into())].into(),
            ..claude()
        };
        assert!(Sharing::of(&at("http://127.0.0.1:11434"), false).to().is_empty());
        assert_eq!(
            Sharing::of(&at("http://gpu-box.lan:11434"), false).to(),
            ["the Ollama server at gpu-box.lan"]
        );
    }

    #[test]
    fn a_conversation_may_be_with_somebody_else() {
        let with = |live: &str, config: Config| Config {
            live_provider: live.into(),
            provider: claude().provider,
            decider: claude().decider,
            stt: claude().stt,
            grounder: "gemini-computer-use:x".into(),
            ..config
        };
        let live = |config: &Config| Sharing::of(config, true);
        let words = live(&claude());
        assert_eq!((words.to(), words.voice_stays), (&["Anthropic".to_string()][..], true));
        let voice = live(&with("openai-realtime:x", keys(&[])));
        assert_eq!(
            (voice.to().last().unwrap().as_str(), voice.voice_stays),
            ("OpenAI", false)
        );
        // Without a key nobody asks the one that finds places.
        let finds = live(&with("openai-realtime:x", keys(&["GEMINI_API_KEY"])));
        assert_eq!(finds.to(), ["Anthropic", "OpenAI", "Google"]);
    }

    #[test]
    fn whoever_is_new_needs_a_yes() {
        let sharing = Sharing::of(&claude(), false);
        assert_eq!(sharing.new_to(None), ["Anthropic"]);
        assert_eq!(sharing.new_to(agreed(&["OpenAI"]).as_ref()), ["Anthropic"]);
        assert!(!sharing.is_agreed(agreed(&["OpenAI"]).as_ref()));
        assert!(sharing.is_agreed(agreed(&["Anthropic", "OpenAI"]).as_ref()));
        // Nobody gets anything, which the user has to read all the same.
        let nobody = Sharing::default();
        assert!(!nobody.is_agreed(None) && nobody.is_agreed(agreed(&[]).as_ref()));
    }

    #[test]
    fn a_few_words_say_what_goes_where() {
        let settings = Settings::default();
        let sentence = |sharing: &Sharing| sharing.sentence(&settings);
        assert_eq!(
            sentence(&Sharing::default()),
            "Your screen and your voice stay on this Mac."
        );
        let updates = Sharing {
            updates: true,
            ..Sharing::default()
        };
        assert_eq!(sentence(&updates), sentence(&Sharing::default()));
        let agreed = Settings {
            agreed: Some(BTreeSet::new()),
            ..Settings::default()
        };
        assert_eq!(
            updates.sentence(&agreed),
            "Your screen and your voice stay on this Mac. Every two minutes Freefall asks GitHub for a newer version, \
             and takes only one that its author signed."
        );
        let sharing = Sharing::of(&claude(), false);
        assert_eq!(
            sentence(&sharing),
            "When you ask for something, Freefall sends your screen, the text in it and what you asked before to \
             Anthropic. Your voice stays on this Mac."
        );
        let private = Settings {
            only_app: Some("Notes".into()),
            memory: false,
            ..Settings::default()
        };
        let live = Sharing {
            to: vec!["Anthropic".into(), "OpenAI".into()],
            voice_stays: false,
            live: true,
            is_on_their_plan: false,
            updates: false,
        };
        assert_eq!(
            live.sentence(&private),
            "While Live is on, Freefall sends the windows of Notes, the text in them and your voice to Anthropic and \
             OpenAI."
        );
    }

    #[test]
    fn whoever_has_only_claude_reads_it_in_few_words() {
        let sentence = |config: &Config| Sharing::of(config, true).sentence(&Settings::default());
        let as_it_comes = Config {
            updates: true,
            ..claude()
        };
        assert_eq!(
            sentence(&as_it_comes),
            "Freefall listens until you mute it. It sends the words it hears and pictures of your screen to Claude, \
             on your plan. Your voice stays on this Mac."
        );
        let agreed = Settings {
            agreed: Some(["Anthropic".to_owned()].into()),
            ..Settings::default()
        };
        let later = Sharing::of(&as_it_comes, true).sentence(&agreed);
        assert_eq!(later, format!("{}{UPDATES}", sentence(&as_it_comes)));
        let pays = Config {
            decider: "anthropic:claude-haiku-5".into(),
            ..claude()
        };
        assert!(
            sentence(&pays).ends_with("to Anthropic. Your voice stays on this Mac."),
            "not on their plan"
        );
        let hears = Config {
            stt: "openai:gpt-4o-mini-transcribe".into(),
            ..claude()
        };
        assert!(sentence(&hears).ends_with("your voice and what you asked before to Anthropic and OpenAI."));
    }
}
