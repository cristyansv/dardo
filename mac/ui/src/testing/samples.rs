//! What there could be to see, made up.

use std::sync::Arc;
use std::time::Duration;

use freefall_app::{
    Claude, Download, Fix, Missing, Notice, Problem, Release, Settings, Sharing, Step, Talk, Task, Update, Version,
    View, Way,
};
use freefall_data::Lack;
use freefall_kernel::Config;
use freefall_protocol::brain::Tokens;
use freefall_protocol::{Label, Mode};
use freefall_voice::Input;
use serde_json::json;

use crate::own::Own;

/// Tuesday, 22 December 2026, 15:04 in Greenwich.
pub const NOW: f64 = 1_797_951_840.0;

/// `state`: as the brain says it.
pub fn task(title: &str, state: &str, started: f64, steps: Vec<Step>) -> Task {
    let ended = (state != "active").then_some(started + 12.4);
    let task = json!({
        "title": title,
        "state": state,
        "started": started,
        "ended": ended,
        "mode": "background",
        "notes": [],
        "steps": steps,
    });
    serde_json::from_value(task).expect("a task as the app keeps it")
}

pub fn step(text: &str, ok: bool) -> Step {
    Step {
        text: text.into(),
        ok,
        took: [40.0, 20.0, 700.0, 60.0, 90.0, 30.0],
        ..Step::default()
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

fn over() -> Vec<Task> {
    vec![
        task("Add a reminder to call the dentist", "done", NOW - 140.0, vec![]),
        task("Put the March invoices in one folder", "done", NOW - 1500.0, vec![]),
        task(
            "Find the cheapest train to Valencia on Friday morning",
            "stopped",
            NOW - 9000.0,
            vec![],
        ),
        task("Mute the notifications until six", "done", NOW - 90_000.0, vec![]),
        task("Rename the holiday photos", "done", NOW - 700_000.0, vec![]),
    ]
}

/// So many tasks, and the last one with all there is to say of it.
pub fn busy(tasks: usize) -> View {
    let took = |took, asked| Step {
        took,
        asked,
        ..Step::default()
    };
    let steps = [
        (
            "Opened Calendar",
            true,
            took([42.0, 21.0, 830.0, 64.0, 210.0, 38.0], 0.0),
        ),
        (
            "Clicked \"New Event\"",
            true,
            took([39.0, 18.0, 540.0, 71.0, 95.0, 30.0], 0.0),
        ),
        (
            "Typed \"Dentist, Dr. Alonso\"",
            true,
            took([40.0, 19.0, 610.0, 380.0, 60.0, 31.0], 0.0),
        ),
        (
            "Clicked \"9:30\"",
            false,
            took([44.0, 20.0, 720.0, 66.0, 90.0, 240.0], 0.0),
        ),
        (
            "Clicked \"Add\"",
            true,
            took([41.0, 22.0, 480.0, 1900.0, 88.0, 33.0], 1800.0),
        ),
    ];
    let steps = steps.map(|(text, ok, step)| Step {
        text: text.into(),
        line: text.to_lowercase(),
        ok,
        ..step
    });
    let titles = [
        "Put the March invoices in one folder",
        "Find the cheapest train to Valencia on Friday morning",
        "Mute the notifications until six",
        "Rename the holiday photos",
        "Add a reminder to call the dentist",
    ];
    let mut all = vec![task(
        "Book the dentist for Monday at 9:30",
        "done",
        NOW - 60.0,
        steps.into(),
    )];
    let more = titles.into_iter().cycle().enumerate().take(tasks.saturating_sub(1));
    all.extend(more.map(|(place, title)| {
        let state = if place % 7 == 1 { "stopped" } else { "done" };
        task(title, state, NOW - 9000.0 * (place + 1) as f64, vec![])
    }));
    View {
        tasks: Arc::new(all),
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
        tasks: Arc::new(over()),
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
    let steps = [
        ("Opened Calendar", true, 910.0),
        ("Clicked \"New Event\"", true, 640.0),
        ("Typed \"Dentist, Dr. Alonso\"", true, 480.0),
        ("Clicked \"9:30\"", false, 1170.0),
        ("Scrolled", true, 560.0),
    ];
    let steps = steps.map(|(text, ok, thought)| Step {
        took: [40.0, 20.0, thought, 60.0, 90.0, 30.0],
        ..step(text, ok)
    });
    let mut tasks = over();
    tasks.insert(
        0,
        task("Book the dentist for Monday at 9:30", "active", NOW - 8.0, steps.into()),
    );
    View {
        doing: Some(Label::Working),
        tasks: Arc::new(tasks),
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
