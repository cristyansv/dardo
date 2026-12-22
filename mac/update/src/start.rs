//! The newer version starts. If it does not, the old one comes back.

use std::io;
use std::path::Path;
use std::time::Duration;

use freefall_system::Reopen;

/// The app takes the note when it starts, or this does when it never did:
/// whoever moves it has the last word. The names are those of `folder.rs`.
const OR_ELSE: &str = r#"
sleep "$2"
cd "$(dirname "$1")" && mv "$1" skipped.json || exit 0
mkdir -p failed && mv "$app" failed && { mv other/*.app "$app" || mv failed/*.app "$app"; }
"$open" -g "$app"
"#;

/// `note`: what was left for it, in the folder of the updates. `patience`: how
/// long it may take to start, in whole seconds.
pub fn start(reopen: &Reopen, app: &Path, note: &Path, patience: Duration) -> io::Result<()> {
    let patience = patience.as_secs().to_string();
    reopen.open(app, OR_ELSE, &[note.as_ref(), patience.as_ref()])
}
