//! The brain of Freefall, put together: the only place that picks adapters.
//! And the command line over it.

mod adapters;
mod args;
mod doctor;
mod given;
mod live;
mod mcp;
mod models;
mod notes;
pub mod runtime;
mod serve;
mod speech_model;
mod start;

use std::env::args_os;
use std::fmt;
use std::io::{self, Write};

use freefall_kernel::config::{ConfigError, Env};

use crate::args::Command;
pub use crate::given::{Given, Settings};
pub use crate::start::start;

/// Why a command did not do what it was asked: a sentence for the user.
#[derive(Debug, PartialEq)]
enum Failure {
    /// What they typed or set is wrong.
    Usage(String),
    Other(String),
    /// Whoever reads the output of the command has it already.
    Told,
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Failure {
        Failure::Other(error.to_string())
    }
}

impl From<ConfigError> for Failure {
    fn from(error: ConfigError) -> Failure {
        Failure::Usage(error.to_string())
    }
}

/// A line for whoever started the program. They may be gone, and what it does
/// goes on without them.
fn tell(line: impl fmt::Display) {
    let _ = writeln!(io::stdout(), "{line}");
}

/// The `freefall` program.
pub fn main() -> ! {
    let code = match run() {
        Ok(()) => 0,
        Err(Failure::Told) => 1,
        Err(Failure::Other(why)) => {
            complain(&why);
            1
        }
        Err(Failure::Usage(why)) => {
            complain(&why);
            2
        }
    };
    leave(code)
}

fn complain(why: &str) {
    let _ = writeln!(io::stderr(), "error: {why}");
}

fn run() -> Result<(), Failure> {
    let args: Result<Vec<String>, _> = args_os().skip(1).map(|arg| arg.into_string()).collect();
    let args = args.map_err(|arg| Failure::Usage(format!("{arg:?} is not text")))?;
    let command = args::parse(&args).map_err(Failure::Usage)?;
    let env = Env::from_process();
    match command {
        Command::Help => tell(args::HELP),
        Command::Version => tell(concat!("freefall ", env!("CARGO_PKG_VERSION"))),
        Command::Serve(serve) => serve::run(serve, env)?,
        Command::SpeechModel(action) => speech_model::run(action, env)?,
        Command::Notes(notes) => notes::run(notes, env)?,
        Command::Models(models) => models::run(models, env)?,
        Command::Doctor(doctor) => doctor::run(doctor, env)?,
        Command::Mcp => mcp::run(env)?,
    }
    Ok(())
}

/// Ends the program. The C++ of the speech models would take itself apart
/// while a model still runs on its thread, and crash. By now all that has to
/// end has ended.
pub fn leave(code: i32) -> ! {
    // SAFETY: it takes a number and does not return.
    unsafe { libc::_exit(code) }
}
