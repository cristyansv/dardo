//! What is in the data folder, and whether anybody else can read it. Looking
//! changes nothing.

use std::fs::{self, Metadata};
use std::path::Path;

use freefall_kernel::private::reason;
use serde_json::Value;

use crate::{Notes, Record};

struct Store {
    name: &'static str,
    bytes: u64,
    /// What it holds, or why it is of no use.
    holds: String,
}

/// In lines for the user.
pub fn report(folder: &Path) -> Vec<String> {
    let Ok(info) = fs::metadata(folder) else {
        return vec![format!("Data folder: {} (not created yet)", folder.display())];
    };
    let (privacy, why) = privacy(&info);
    let state = format!("{privacy}, {}; {why}", writable(folder));
    let mut lines = vec![format!("Data folder: {} ({state})", folder.display())];
    let stores = [
        notes(folder),
        catalog(folder),
        logs(folder),
        record(folder),
        tokens(folder),
    ];
    lines.extend(stores.into_iter().flatten().map(|store| {
        let size = size(store.bytes);
        format!("  {:<14}  {size:>8}  {}", store.name, store.holds)
    }));
    if lines.len() == 1 {
        lines.push("  nothing stored yet".into());
    }
    lines
}

fn notes(folder: &Path) -> Option<Store> {
    let notes = Notes::in_folder(folder);
    let bytes = fs::metadata(notes.path()).ok()?.len();
    let holds = match notes.all() {
        Ok(_) => "per-app notes".into(),
        Err(why) => format!("{why} (fix or delete it, or run: freefall notes clear)"),
    };
    Some(Store {
        name: "app-notes.json",
        bytes,
        holds,
    })
}

fn catalog(folder: &Path) -> Option<Store> {
    let folder = folder.join("catalog");
    let (lists, bytes) = files(&folder, "json")?;
    let is_list = |name: &String| {
        let list = fs::read(folder.join(name)).ok();
        let list: Option<Value> = list.and_then(|text| serde_json::from_slice(&text).ok());
        list.is_some_and(|list| list["models"].is_array())
    };
    let holds = match lists.iter().find(|name| !is_list(name)) {
        Some(name) => format!("{name} cannot be read (it is fetched again on the next lookup)"),
        None => count(lists.len(), "saved model list"),
    };
    Some(Store {
        name: "catalog/",
        bytes,
        holds,
    })
}

fn logs(folder: &Path) -> Option<Store> {
    let (logs, bytes) = files(&folder.join("runs"), "jsonl")?;
    Some(Store {
        name: "runs/",
        bytes,
        holds: count(logs.len(), "timing log"),
    })
}

fn record(folder: &Path) -> Option<Store> {
    let record = Record::in_folder(folder);
    let bytes = fs::metadata(record.path()).ok()?.len();
    let holds = match record.all() {
        Ok(orders) => count(orders.len(), "order"),
        Err(why) => format!("cannot be read ({})", reason(&why)),
    };
    Some(Store {
        name: "record.jsonl",
        bytes,
        holds,
    })
}

fn tokens(folder: &Path) -> Option<Store> {
    let name = "tokens.json";
    let bytes = fs::metadata(folder.join(name)).ok()?.len();
    let holds = "how many tokens the models used today".into();
    Some(Store { name, bytes, holds })
}

/// The files of one kind, and how big they are together.
fn files(folder: &Path, extension: &str) -> Option<(Vec<String>, u64)> {
    let mut bytes = 0;
    let mut names = vec![];
    for file in fs::read_dir(folder).ok()?.flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        if Path::new(&name).extension().is_some_and(|e| e == extension) {
            bytes += file.metadata().map_or(0, |info| info.len());
            names.push(name);
        }
    }
    names.sort();
    Some((names, bytes))
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn size(bytes: u64) -> String {
    let kilobytes = bytes as f64 / 1024.0;
    if kilobytes < 1.0 {
        format!("{bytes} B")
    } else if kilobytes < 1024.0 {
        format!("{kilobytes:.0} KB")
    } else {
        format!("{:.1} MB", kilobytes / 1024.0)
    }
}

/// Tried, not read from the folder's rights: a disk can be full or read-only.
fn writable(folder: &Path) -> String {
    match tempfile::Builder::new().prefix(".doctor-").tempfile_in(folder) {
        Ok(_) => "writable".into(),
        Err(e) => format!("not writable ({})", reason(&e)),
    }
}

/// Whether only the user can read it, and how one knows.
#[cfg(unix)]
fn privacy(folder: &Metadata) -> (&'static str, String) {
    use std::os::unix::fs::MetadataExt;
    let mode = format!("mode {:04o}", folder.mode() & 0o7777);
    if folder.uid() != rustix::process::getuid().as_raw() {
        return ("shared", format!("owned by user {}, not you", folder.uid()));
    }
    if folder.mode() & 0o077 != 0 {
        return ("shared", format!("{mode}: other users can read it"));
    }
    ("private", mode)
}

#[cfg(not(unix))]
fn privacy(_: &Metadata) -> (&'static str, String) {
    ("private", "your user profile's access rules apply".into())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use freefall_planner::Journal;
    use serde_json::json;
    use tempfile::TempDir;

    use super::*;
    use crate::{Notes, RunLog};

    fn folder() -> TempDir {
        tempfile::tempdir().unwrap()
    }

    fn on(folder: &TempDir) -> Vec<String> {
        report(folder.path())
    }

    #[test]
    fn an_empty_folder_says_so() {
        let folder = folder();
        assert_eq!(on(&folder)[1..], ["  nothing stored yet"]);
        let missing = folder.path().join("data");
        assert_eq!(
            report(&missing),
            [format!("Data folder: {} (not created yet)", missing.display())]
        );
        assert!(!missing.exists(), "nor is it made");
    }

    #[test]
    fn every_store_has_its_size() {
        let folder = folder();
        Notes::in_folder(folder.path())
            .add("Mail", "sign with Best, Sam")
            .unwrap();
        let runs = folder.path().join("runs");
        RunLog::start(&runs, "s_1").note("turn", json!({"text": "x".repeat(2000)}));
        RunLog::start(&runs, "s_2");
        fs::write(runs.join("notes.txt"), "of somebody else").unwrap();
        fs::create_dir(folder.path().join("catalog")).unwrap();
        let list = json!({"fetched_at": 1, "models": [], "more": "x".repeat(3 << 20)});
        fs::write(folder.path().join("catalog/openrouter.json"), list.to_string()).unwrap();
        let order =
            r#"{"at":"2026-12-23T00:41:07.123+01:00","said":"hi","by":"typed","did":[],"ended":"done","ms":{"end":7}}"#;
        fs::write(folder.path().join("record.jsonl"), format!("{order}\n{order}\n")).unwrap();
        fs::write(folder.path().join("tokens.json"), "{}").unwrap();
        assert_eq!(
            on(&folder)[1..],
            [
                "  app-notes.json      83 B  per-app notes",
                "  catalog/          3.0 MB  1 saved model list",
                "  runs/               2 KB  2 timing logs",
                "  record.jsonl       206 B  2 orders",
                "  tokens.json          2 B  how many tokens the models used today",
            ]
        );
    }

    #[test]
    fn a_store_nobody_can_read_is_named() {
        let folder = folder();
        let notes = folder.path().join("app-notes.json");
        fs::write(&notes, "[]").unwrap();
        let catalog = folder.path().join("catalog");
        fs::create_dir(&catalog).unwrap();
        fs::write(catalog.join("openrouter.json"), r#"{"models": []}"#).unwrap();
        fs::write(catalog.join("vercel.json"), "<html>proxy</html>").unwrap();
        assert_eq!(
            on(&folder)[1..],
            [
                format!(
                    "  app-notes.json       2 B  cannot read {}: no apps table (fix or delete it, or run: freefall notes \
                     clear)",
                    notes.display()
                ),
                "  catalog/            32 B  vercel.json cannot be read (it is fetched again on the next lookup)"
                    .into(),
            ]
        );
        fs::write(catalog.join("vercel.json"), r#"{"error": "none"}"#).unwrap();
        assert!(on(&folder)[2].contains("vercel.json cannot be read"));
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_others_can_read_or_nobody_can_write_is_said() {
        use std::os::unix::fs::PermissionsExt;
        let state = |path: &Path| {
            let line = report(path).remove(0);
            let start = format!("Data folder: {} ", path.display());
            line.strip_prefix(&start).expect("it names the folder").to_owned()
        };
        let folder = folder();
        let with = |mode| {
            fs::set_permissions(folder.path(), fs::Permissions::from_mode(mode)).unwrap();
            state(folder.path())
        };
        assert_eq!(with(0o755), "(shared, writable; mode 0755: other users can read it)");
        // The system's own user writes wherever it wants.
        if rustix::process::getuid().is_root() {
            return;
        }
        assert_eq!(with(0o500), "(private, not writable (Permission denied); mode 0500)");
        assert_eq!(with(0o700), "(private, writable; mode 0700)");
        assert!(state(Path::new("/")).ends_with("; owned by user 0, not you)"));
    }

    #[test]
    fn looking_changes_nothing() {
        let folder = folder();
        Notes::in_folder(folder.path())
            .add("Mail", "sign with Best, Sam")
            .unwrap();
        let files = || {
            let mut files: Vec<_> = fs::read_dir(folder.path())
                .unwrap()
                .map(|file| file.unwrap())
                .map(|file| (file.file_name(), file.metadata().unwrap().modified().unwrap()))
                .collect();
            files.sort();
            files
        };
        let before = files();
        on(&folder);
        assert_eq!(files(), before);
    }
}
