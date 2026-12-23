//! The program: from what the user typed to the end of what they asked for.

use std::env;
use std::mem;
use std::time::Duration;

use freefall_kernel::config::Env;
use freefall_kernel::recipient::recipients;
use freefall_protocol::brain::Platform;
use freefall_protocol::{BrainEvent, ErrorEvent, Mode, Origin};

use crate::args::{Args, HELP};
use crate::backend::Backends;
use crate::consent::Sharing;
use crate::fakes;
use crate::link::Link;
use crate::privacy::{CaptureScope, TargetBinding, private_display};
use crate::session::{Client, Terms, UserMonitor};
use crate::terminal::{Console, Terminal};

/// How long it can take until Esc is noticed.
const LOOK_EVERY: Duration = Duration::from_millis(20);

/// Every system gives the main display this number.
const MAIN_DISPLAY: u32 = 1;

/// What the program of one system adds.
pub struct System {
    /// As the brain is told of it, with its version.
    pub name: &'static str,
    pub platform: Platform,
    /// For the user, in a sentence.
    pub how_to_stop: &'static str,
    /// Its screen, elements and hands, for the app the user picked.
    pub open: fn(&Args) -> Result<Opened, String>,
}

pub struct Opened {
    pub backends: Backends,
    /// The app instance `--private` names.
    pub target: Option<TargetBinding>,
    pub user: UserMonitor,
}

pub fn main(system: &System) -> ! {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            Console.tell(HELP.trim_end());
            freefall::leave(0)
        }
        // What the brain can do besides, such as `freefall doctor`.
        Some(command) if command == "--version" || !command.starts_with('-') => freefall::main(),
        _ => {}
    }
    let args = match Args::read(&args) {
        Ok(args) => args,
        Err(why) => {
            eprintln!("error: {why}");
            freefall::leave(2)
        }
    };
    let stays = args.text.is_none();
    let Err(why) = run(system, args, &Env::from_process(), &mut Console) else {
        freefall::leave(0)
    };
    eprintln!("error: {why}");
    if stays {
        // Its window closes with it, and nobody could read this.
        Console.ask("Press Enter to close.");
    }
    freefall::leave(1)
}

/// An error is a sentence for the user.
pub fn run(system: &System, mut args: Args, env: &Env, terminal: &mut dyn Terminal) -> Result<(), String> {
    // Nobody listens or talks here.
    let settings = mem::take(&mut args.settings)
        .with("stt", "off")
        .with("live_provider", "off");
    let config = settings
        .settle_on_what_works(env.clone())
        .map_err(|why| why.to_string())?;
    for note in &config.notes {
        terminal.tell(&format!("note: {note}"));
    }
    if args.fake {
        terminal.tell("This is a screen that is none: nothing here is seen or touched.");
    } else {
        let sharing = Sharing {
            what: shared(&args),
            whom: recipients([config.provider.as_str(), &config.decider], &config),
        };
        terminal.tell(&sharing.sentence());
        sharing.settle(env, args.yes, terminal)?;
    }
    let opened = match args.fake {
        true => fake(&args),
        false => (system.open)(&args)?,
    };
    let terms = Terms {
        client: system.name.into(),
        platform: system.platform,
        mode: args.mode,
        scope: scope(&args, &opened)?,
        max_width: args.max_width,
    };
    terminal.tell(system.how_to_stop);
    if args.mode == Mode::DryRun {
        terminal.tell("This is a dry run: it tells what it would do, and does not click or type.");
    }
    let link = Link::start(config).map_err(|why| format!("the brain did not start: {why}"))?;
    let mut client = Client::new(terms, link, opened.backends, opened.user);
    match args.text {
        Some(text) => finish(&mut client, &text, terminal)?,
        None => converse(&mut client, terminal),
    }
}

fn converse(client: &mut Client, terminal: &mut dyn Terminal) -> Result<(), String> {
    let mut is_there = false;
    while let Some(text) = terminal.ask("\nWhat should Freefall do?") {
        is_there = true;
        if text.is_empty() {
            continue;
        }
        if let Err(why) = finish(client, &text, terminal)? {
            terminal.tell(&why);
        }
    }
    match is_there {
        true => Ok(()),
        false => Err("nobody is here to ask: say what to do with --text \"...\"".into()),
    }
}

/// One task, to its end. What went wrong with it is the inner error; the
/// outer one ends the session.
fn finish(client: &mut Client, text: &str, terminal: &mut dyn Terminal) -> Result<Result<(), String>, String> {
    client.ask(text)?;
    let mut began = false;
    let mut trouble = None;
    loop {
        let event = client.pump(LOOK_EVERY);
        for words in client.words() {
            terminal.tell(&words);
        }
        match event? {
            // Refused before it was a task.
            Some(BrainEvent::Error(error)) if !began => return Ok(Err(error.message)),
            Some(BrainEvent::Error(error)) => trouble = Some(error),
            Some(BrainEvent::TaskUpdated(task)) if task.origin == Some(Origin::User) => match task.state.as_str() {
                "done" => {
                    terminal.tell(&last_note(task.notes).unwrap_or("Done".into()));
                    return Ok(Ok(()));
                }
                "stopped" => {
                    let why = trouble.map(|error| what_went_wrong(error, last_note(task.notes)));
                    return Ok(Err(why.unwrap_or("Stopped".into())));
                }
                _ => began = true,
            },
            _ => {}
        }
    }
}

fn last_note(notes: Option<Vec<String>>) -> Option<String> {
    notes?.pop()
}

/// With all that was tried, each on a line. `note`: tells also what the agent
/// claimed.
fn what_went_wrong(error: ErrorEvent, note: Option<String>) -> String {
    let tried = error.tried.unwrap_or_default();
    let tried = tried.iter().map(|tried| format!("\n  x {tried}"));
    let what = note.unwrap_or(error.message);
    [what].into_iter().chain(tried).collect()
}

/// The part of the screen others see.
fn shared(args: &Args) -> String {
    match &args.private {
        Some(app) => format!("the windows of {app} and nothing else of your screen"),
        None => "your whole screen".into(),
    }
}

fn scope(args: &Args, opened: &Opened) -> Result<CaptureScope, String> {
    let (Some(binding), Some(name)) = (opened.target, args.private.clone()) else {
        return Ok(CaptureScope::FullScreen { display: MAIN_DISPLAY });
    };
    let capture = &opened.backends.capture;
    let display = match &capture.displays()[..] {
        // It may come to have a window.
        [_] => Some(MAIN_DISPLAY),
        displays => private_display(binding, displays, &capture.windows()),
    };
    let display = display.ok_or_else(|| format!("no display shows a window of {name}"))?;
    Ok(CaptureScope::Private { display, binding, name })
}

fn fake(args: &Args) -> Opened {
    let app = TargetBinding {
        pid: 4242,
        start_time: 1,
    };
    let target = args.private.as_ref().map(|_| app);
    let (backends, _) = fakes::backends(target);
    Opened {
        backends,
        target,
        user: Box::new(|| Ok(vec![])),
    }
}

#[cfg(test)]
mod tests;
