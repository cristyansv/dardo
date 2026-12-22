//! The programs that come with macOS, which know more of apps than this one
//! has to.

use std::process::{Command, Stdio};

/// What it says, or what it complains about.
pub fn run(tool: &mut Command) -> Result<String, String> {
    let done = tool.stdin(Stdio::null()).output().map_err(|why| why.to_string())?;
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_owned();
    match done.status.success() {
        true => Ok(text(&done.stdout)),
        false => Err(text(&done.stderr)),
    }
}
