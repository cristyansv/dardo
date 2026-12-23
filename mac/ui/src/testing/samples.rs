//! What there could be to see, made up.

use std::sync::Arc;
use std::time::Duration;

use freefall_app::{
    Claude, Download, Fix, Missing, Notice, Problem, Release, Settings, Sharing, Talk, Update, Version, View, Way,
};
use freefall_data::Lack;
use freefall_kernel::Config;
use freefall_protocol::brain::{By, End, Order, OrderLine, Tokens};
use freefall_protocol::{Label, Mode};
use freefall_voice::Input;

use crate::own::Own;

/// Tuesday, 22 December 2026, 15:04 in Greenwich.
pub const NOW: f64 = 1_797_951_840.0;

/// They said it, and so it ended.
pub fn order(said: &str, at: f64, ended: End) -> Order {
    Order {
        at,
        said: said.into(),
        by: By::Voice,
        app: None,
        did: vec![],
        ended,
        why: None,
        took_ms: 2400,
    }
}

/// `how` and `after_ms`: what came of the line, and when.
pub fn did(line: &str, on: Option<&str>, how: &str, after_ms: i64) -> OrderLine {
    OrderLine {
        line: line.into(),
        on: on.map(String::from),
        how: how.into(),
        after_ms,
    }
}

/// Somebody who looks at it now.
pub fn own() -> Own {
    let input = |id: &str, name: &str| Input {
        id: id.into(),
        name: name.into(),
    };
    let mut own = Own {
        microphones: vec![
            input("1", "MacBook Pro Microphone"),
            input("2", "Studio Display Microphone"),
        ],
        ..Own::default()
    };
    own.clock.now = NOW;
    own
}

fn sharing() -> Sharing {
    let config = Config {
        provider: "claude-code:claude-opus-5-6".into(),
        decider: "local".into(),
        stt: "cohere:transcribe-2-nano".into(),
        live_provider: "claude-code:claude-opus-5-6".into(),
        ..Config::default()
    };
    Sharing::of(&config, true)
}

fn over() -> Vec<Order> {
    vec![
        order("What is on my calendar tomorrow?", NOW - 140.0, End::Done),
        order("Put the March invoices in one folder", NOW - 1500.0, End::Done),
        failed(),
        order("Mute the notifications until six", NOW - 90_000.0, End::Done),
        order("Rename the holiday photos", NOW - 700_000.0, End::Done),
    ]
}

/// With words that no line has room for.
fn failed() -> Order {
    let said = "Find the cheapest train to Valencia on Friday morning, one that is there before eleven, \
                and put it in my calendar with the seat next to the window";
    Order {
        app: Some("Safari".into()),
        did: vec![
            did("open \"Safari\"", None, "ok", 840),
            did("press cmd+l", None, "ok", 1210),
            did("type (22 letters)", Some("\"Address and search\""), "ok", 1390),
            did(
                "click @\"Friday, 25 December\"",
                None,
                "could not find \"Friday, 25 December\" on screen",
                6020,
            ),
        ],
        why: Some("the page did not load in 30 seconds".into()),
        took_ms: 36_400,
        ..order(said, NOW - 9000.0, End::Failed)
    }
}

/// So many, and the last one with all there is to say of it.
pub fn busy(orders: usize) -> View {
    let last = Order {
        app: Some("Calendar".into()),
        did: vec![
            did("open \"Calendar\"", None, "ok", 910),
            did("click 712 116", Some("\"New Event\""), "ok", 1550),
            did("type (19 letters)", Some("\"Title\""), "ok", 2030),
            did("click 380 240", Some("\"9:30\""), OrderLine::NOTHING_CHANGED, 3200),
            did("click @\"Add\"", None, "error: target_changed", 3350),
            did("press return", None, "ok", 4100),
        ],
        took_ms: 4300,
        ..order("Book the dentist for Monday at 9:30", NOW - 60.0, End::Done)
    };
    let said = [
        "Put the March invoices in one folder",
        "Find the cheapest train to Valencia on Friday morning",
        "Mute the notifications until six",
        "Rename the holiday photos",
        "Add a reminder to call the dentist",
    ];
    let more = said.into_iter().cycle().enumerate().take(orders.saturating_sub(1));
    let more = more.map(|(place, said)| {
        let ended = if place % 7 == 1 { End::ByEsc } else { End::Done };
        order(said, NOW - 9000.0 * (place + 1) as f64, ended)
    });
    View {
        orders: Arc::new([last].into_iter().chain(more).collect()),
        ..new()
    }
}

/// Somebody who has just installed it.
pub fn installed() -> View {
    View {
        settings: Arc::default(),
        asks: true,
        lacks: Lack::ALL.into(),
        ..new()
    }
}

/// The same, without Claude Code. `None`: it has come.
pub fn without_claude(missing: Option<Missing>, comes: bool) -> View {
    let claude = Claude {
        missing,
        comes,
        trouble: None,
    };
    View {
        claude: Some(claude),
        ..installed()
    }
}

/// It did not come.
pub fn offline() -> View {
    let mut view = without_claude(Some(Missing::Program), false);
    let trouble = view.claude.as_mut().map(|claude| &mut claude.trouble);
    trouble
        .expect("it is missing")
        .replace("This Mac does not reach claude.ai.".into());
    view
}

/// They said yes, and macOS asks them for the second of three.
pub fn allowing() -> View {
    View {
        asks: false,
        lacks: [Lack::Accessibility, Lack::Screen].into(),
        asked: Some((Lack::Accessibility, Way::Asks)),
        ..installed()
    }
}

/// They did not let it hear them.
pub fn refused() -> View {
    View {
        lacks: Lack::ALL.into(),
        asked: Some((Lack::Microphone, Way::Settings)),
        ..allowing()
    }
}

/// Only a new start sees whether it may look at the screen now.
pub fn stale() -> View {
    View {
        lacks: [Lack::Screen].into(),
        asked: Some((Lack::Screen, Way::Restart)),
        ..allowing()
    }
}

/// Nothing goes on, and nothing did.
pub fn new() -> View {
    View {
        version: "1.2.3",
        settings: Arc::new(Settings {
            agreed: Some(["Anthropic".into()].into()),
            ..Settings::default()
        }),
        sharing: Some(sharing()),
        doing: Some(Label::Listening),
        ..View::default()
    }
}

/// It hears them, and waits for what they say.
pub fn ready() -> View {
    View {
        orders: Arc::new(over()),
        talk: Talk::Live {
            with: "Claude".into(),
            fps: Some(1.0),
        },
        ..new()
    }
}

/// It hears them, and nothing comes of it yet.
pub fn without_internet() -> View {
    View {
        is_offline: true,
        ..ready()
    }
}

/// One that is newer than this program will be for long.
pub fn release() -> Release {
    let page = "https://github.com/manurueda/dardo/releases/tag/v9.0.1";
    Release {
        version: Version::read("9.0.1").expect("a version"),
        page: page.parse().expect("an address"),
    }
}

/// Somebody has looked for a newer one, and this came of it.
pub fn with_news(update: Update) -> View {
    View {
        update: Some(update),
        ..ready()
    }
}

/// Who mutes it with keys of their own.
pub fn with_keys(keys: &str) -> View {
    let ready = ready();
    let settings = Settings {
        talk: Some(keys.parse().expect("a shortcut")),
        ..(*ready.settings).clone()
    };
    View {
        settings: Arc::new(settings),
        ..ready
    }
}

/// Their own words, the last one at the end.
pub fn with_words(words: &[&str]) -> View {
    let ready = ready();
    let settings = Settings {
        words: words.iter().map(|word| word.to_string()).collect(),
        ..Settings::clone(&ready.settings)
    };
    View {
        settings: Arc::new(settings),
        ..ready
    }
}

/// Somebody who wants to know what the speech model makes of what they say.
pub fn recorded() -> View {
    let used = used();
    let settings = Settings {
        records_voice: true,
        ..Settings::clone(&used.settings)
    };
    View {
        settings: Arc::new(settings),
        recorded: Duration::from_secs(14 * 60 + 20),
        tokens: Some((
            Tokens {
                input: 1_234_000,
                cached: 1_100_000,
                output: 34_000,
                microdollars: 986_000,
                unpriced: 0,
            },
            NOW,
        )),
        ..used
    }
}

/// They turned that off.
pub fn muted() -> View {
    let settings = Settings {
        live: false,
        ..Settings::clone(&new().settings)
    };
    View {
        settings: Arc::new(settings),
        talk: Talk::Off,
        ..ready()
    }
}

/// They talk to somebody else.
pub fn on_a_call() -> View {
    View {
        talk: Talk::Waits("Zoom uses the microphone".into()),
        ..ready()
    }
}

/// It cannot hear them before it has what it hears with.
pub fn loading() -> View {
    View {
        talk: Talk::LiveStarts,
        download: Some(Download {
            spec: "cohere:transcribe-2-nano".into(),
            share: Ok(0.62),
        }),
        ..new()
    }
}

pub fn working() -> View {
    View {
        doing: Some(Label::Working),
        ..ready()
    }
}

/// It works behind their windows.
pub fn behind() -> View {
    let settings = Settings {
        mode: Mode::Background,
        ..Settings::clone(&new().settings)
    };
    View {
        settings: Arc::new(settings),
        ..ready()
    }
}

pub fn broken() -> View {
    View {
        problem: Some(Problem {
            notice: Notice::new(
                "Claude Code is not signed in",
                "Claude Code is not signed in. Run claude in Terminal once and sign in.",
            ),
            fix: Fix::Models,
        }),
        talk: Talk::LiveStarts,
        ..ready()
    }
}

pub fn blind() -> View {
    View {
        problem: Some(Problem {
            notice: Notice::new("Allow Screen Recording", Lack::Screen.fix()),
            fix: Fix::Allow(Lack::Screen),
        }),
        lacks: [Lack::Screen].into(),
        ..new()
    }
}

/// Somebody who has used it for a while.
pub fn used() -> View {
    let settings = Settings {
        speaks: true,
        ..Settings::clone(&new().settings)
    };
    let notes = [
        ("Mail", vec!["Sign as Ana.", "Never archive anything."]),
        ("Calendar", vec!["Meetings last 25 minutes."]),
    ];
    let notes = notes.map(|(app, notes)| (app.into(), notes.into_iter().map(String::from).collect()));
    let memory = [
        "Prefers short answers",
        "Works with the Notes app",
        "Today: booked the dentist for Monday at 9:30",
        "Yesterday: put the March invoices in one folder",
    ];
    View {
        settings: Arc::new(settings),
        memory: memory.map(String::from).into(),
        notes: notes.into(),
        ..ready()
    }
}
