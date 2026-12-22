//! `freefall notes`: what the user wants the model to know in one app only.

use std::process::Command;

use freefall_data::{Notes as Store, NotesError, same_app};
use freefall_kernel::config::Env;
use serde_json::{Value, json};

use crate::args::{Change, Notes};
use crate::{Failure, tell};

pub fn run(args: Notes, env: Env) -> Result<(), Failure> {
    let config = args.settings.load(env);
    if args.json {
        let answer = match config {
            Ok(config) => answer(&Store::in_folder(&config.data_dir), args.change, config.app_notes),
            Err(why) => unknown(&why.to_string()),
        };
        tell(&answer);
        return match answer["ok"] == true {
            true => Ok(()),
            false => Err(Failure::Told),
        };
    }
    let config = config?;
    let notes = Store::in_folder(&config.data_dir);
    for line in lines(&notes, args.change, config.app_notes, running_apps)? {
        tell(line);
    }
    Ok(())
}

/// For whoever typed the command.
fn lines(notes: &Store, change: Change, sent: bool, running: fn() -> String) -> Result<Vec<String>, Failure> {
    let refused = |why: NotesError| Failure::Usage(why.to_string());
    Ok(match change {
        Change::None => list(notes, sent).map_err(refused)?,
        Change::Add { app, text } => {
            let kept = notes.add(&app, &text).map_err(refused)?;
            let count = format!("{}: {} of {} notes", kept.app, kept.lines.len(), Store::MAX_NOTES);
            let other_name = shown_as(&kept.app, &running()).map(|shown| {
                format!(
                    "note: macOS shows this app as \"{shown}\" here, and notes are matched by that name, so these will \
                     not be used. Add them under it: freefall notes add \"{shown}\" \"...\""
                )
            });
            [count].into_iter().chain(other_name).collect()
        }
        Change::Remove { app } => match notes.remove(&app).map_err(refused)? {
            Some(app) => vec![format!("removed the notes for {app}")],
            None => return Err(Failure::Other(none_for(&app))),
        },
        Change::Clear => {
            notes.clear().map_err(refused)?;
            vec!["removed all app notes".into()]
        }
    })
}

fn list(notes: &Store, sent: bool) -> Result<Vec<String>, NotesError> {
    let mut lines = vec![];
    for (app, its_notes) in notes.all()? {
        lines.push(format!("{app}:"));
        lines.extend(its_notes.iter().map(|note| format!("  - {note}")));
    }
    if lines.is_empty() {
        lines.push("no app notes yet: freefall notes add <App> \"<note>\"".into());
    }
    lines.push(format!(
        "(up to {} apps, {} notes each, {} characters per note; stored in {})",
        Store::MAX_APPS,
        Store::MAX_NOTES,
        Store::MAX_CHARS,
        notes.path().display()
    ));
    if !sent {
        lines.push("note: app_notes is off in the config, so these are not sent to the model".into());
    }
    Ok(lines)
}

/// For the app (`AppNotes.swift`): what became of the change, the name the
/// notes are kept under, and all that is kept now, also after a refusal.
fn answer(notes: &Store, change: Change, sent: bool) -> Value {
    let words = |why: NotesError| why.to_string();
    let done = match change {
        Change::None => Ok(None),
        Change::Add { app, text } => notes.add(&app, &text).map(|kept| Some(kept.app)).map_err(words),
        Change::Remove { app } => match notes.remove(&app) {
            Ok(None) => Err(none_for(&app)),
            done => done.map_err(words),
        },
        Change::Clear => notes.clear().map(|()| None).map_err(words),
    };
    let kept = notes.all().map_err(words);
    let error = done.as_ref().err().or(kept.as_ref().err()).cloned();
    json!({
        "ok": error.is_none(),
        "error": error,
        "app": done.ok().flatten(),
        "apps": kept.unwrap_or_default(),
        "enabled": sent,
    })
}

/// Where the notes are is in the settings, and those cannot be read.
fn unknown(why: &str) -> Value {
    let error =
        format!("The brain's config file has an error, so notes cannot be read or changed until it is fixed: {why}");
    json!({"ok": false, "error": error, "app": null, "apps": {}, "enabled": true})
}

fn none_for(app: &str) -> String {
    format!("no notes for {}", app.trim())
}

/// The name this Mac shows for a running app that `app` names by its bundle:
/// "Courrier" for Mail on a French Mac. The model gets the notes for the name
/// that is shown.
fn shown_as<'a>(app: &str, running: &'a str) -> Option<&'a str> {
    let mut shown = "";
    for line in running.lines() {
        if let Some((name, _)) = line.split_once("\" ASN:") {
            shown = name.split_once('"').map_or("", |(_, name)| name);
        } else if let Some(bundle) = line.trim().strip_prefix("bundle path=\"") {
            let bundle = bundle.trim_end_matches('"').rsplit('/').next().unwrap_or(bundle);
            if same_app(bundle, app) && !same_app(shown, app) {
                return Some(shown);
            }
        }
    }
    None
}

/// Each with the name it is shown under and where its bundle is.
fn running_apps() -> String {
    if !cfg!(target_os = "macos") {
        return String::new();
    }
    let list = Command::new("/usr/bin/lsappinfo").arg("list").output();
    let list = list.map(|list| list.stdout).unwrap_or_default();
    String::from_utf8_lossy(&list).into_owned()
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::args::{Command, parse};

    const SIGN: &str = "Sign emails with 'Best, Sam'";

    fn store() -> (TempDir, Store) {
        let home = tempfile::tempdir().unwrap();
        let store = Store::in_folder(home.path());
        (home, store)
    }

    fn change(words: &[&str]) -> Change {
        let args: Vec<String> = ["notes"].iter().chain(words).map(ToString::to_string).collect();
        match parse(&args) {
            Ok(Command::Notes(notes)) => notes.change,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_terminal_reads_what_became_of_them() {
        let (home, store) = store();
        let told = |words: &[&str]| lines(&store, change(words), true, String::new).map(|lines| lines.join("\n"));
        let limits = format!(
            "(up to 10 apps, 5 notes each, 200 characters per note; stored in {})",
            home.path().join("app-notes.json").display()
        );
        let none = format!("no app notes yet: freefall notes add <App> \"<note>\"\n{limits}");
        assert_eq!(told(&[]), Ok(none));
        assert_eq!(told(&["add", "Mail", SIGN]), Ok("Mail: 1 of 5 notes".into()));
        // The name it is kept under, not the one that was typed.
        assert_eq!(
            told(&["add", "mail.app", "Never send"]),
            Ok("Mail: 2 of 5 notes".into())
        );
        told(&["add", "Slack", "Reply in the thread"]).unwrap();
        let all = format!("Mail:\n  - {SIGN}\n  - Never send\nSlack:\n  - Reply in the thread\n{limits}");
        assert_eq!(told(&["list"]), Ok(all));
        assert_eq!(told(&["remove", "MAIL"]), Ok("removed the notes for Mail".into()));
        let none = Failure::Other("no notes for Mail".into());
        assert_eq!(told(&["remove", " Mail "]), Err(none));
        let refused = Failure::Usage("note is empty".into());
        assert_eq!(told(&["add", "Mail", " "]), Err(refused));
        assert_eq!(told(&["clear"]), Ok("removed all app notes".into()));
        assert!(!home.path().join("app-notes.json").exists());
    }

    #[test]
    fn notes_that_are_not_sent_are_said_to_be() {
        let (_home, store) = store();
        let lines = lines(&store, Change::None, false, String::new).unwrap();
        let note = "note: app_notes is off in the config, so these are not sent to the model";
        assert_eq!(lines.last().unwrap(), note);
    }

    #[test]
    fn the_app_reads_one_object() {
        let (_home, store) = store();
        let told = |words: &[&str]| answer(&store, change(words), true);
        let kept = json!({"courrier": [SIGN]});
        let added = json!({"ok": true, "error": null, "app": "courrier", "apps": kept, "enabled": true});
        assert_eq!(told(&["add", "courrier", SIGN]), added);
        let long = "x".repeat(201);
        assert_eq!(
            told(&["add", "Courrier.app", &long]),
            json!({
                "ok": false, "error": "a note is at most 200 characters", "app": null, "apps": kept, "enabled": true,
            })
        );
        assert_eq!(told(&["list"])["apps"], kept);
        let removed = told(&["remove", "Courrier"]);
        assert_eq!((&removed["app"], &removed["apps"]), (&json!("courrier"), &json!({})));
        let missing = told(&["remove", " Courrier "]);
        assert_eq!(
            (&missing["ok"], &missing["error"]),
            (&json!(false), &json!("no notes for Courrier"))
        );
        // A name and a note may look like options.
        let odd = told(&["add", "--", "-Mail", "--config=/tmp/elsewhere"]);
        assert_eq!(odd["apps"], json!({"-Mail": ["--config=/tmp/elsewhere"]}));
        assert_eq!(told(&["clear"])["apps"], json!({}));
        assert_eq!(answer(&store, Change::None, false)["enabled"], false);
    }

    #[test]
    fn the_app_is_told_why_there_are_none() {
        let (home, store) = store();
        std::fs::write(home.path().join("app-notes.json"), "{").unwrap();
        for words in [&["list"][..], &["add", "Mail", SIGN]] {
            let told = answer(&store, change(words), true);
            assert_eq!((&told["ok"], &told["apps"]), (&json!(false), &json!({})));
            assert!(told["error"].as_str().unwrap().starts_with("cannot read "), "{told}");
        }
        let told = unknown("cannot read config x: no");
        assert_eq!(
            told,
            json!({
                "ok": false,
                "error": "The brain's config file has an error, so notes cannot be read or changed until it is fixed: \
                          cannot read config x: no",
                "app": null, "apps": {}, "enabled": true,
            })
        );
    }

    /// Part of what `lsappinfo list` writes on a French Mac.
    const RUNNING: &str = r#" 1) "loginwindow" ASN:0x0-0x2002:
    bundleID="com.apple.loginwindow"
    bundle path="/System/Library/CoreServices/loginwindow.app"
 2) "Courrier" ASN:0x0-0x5005: (in front)
    bundleID="com.apple.mail"
    bundle path="/System/Applications/Mail.app"
    executable path="/System/Applications/Mail.app/Contents/MacOS/Mail"
 3) "universalaccessd" ASN:0x0-0xc00c:
    bundle path="/usr/sbin/universalaccessd"
 4) "Notes" ASN:0x0-0x7007:
    bundle path="/System/Applications/Notes.app"
 5) "A window"
    bundle path=[ NULL ]
"#;

    #[test]
    fn an_app_may_have_another_name_on_this_mac() {
        assert_eq!(shown_as("mail", RUNNING), Some("Courrier"));
        for app in ["Courrier", "Notes", "Mailspring", "universalaccessd"] {
            assert_eq!(shown_as(app, RUNNING), None, "{app}");
        }
        let (_home, store) = store();
        let told = lines(&store, change(&["add", "Mail", SIGN]), true, || RUNNING.into()).unwrap();
        assert_eq!(
            told,
            [
                "Mail: 1 of 5 notes",
                "note: macOS shows this app as \"Courrier\" here, and notes are matched by that name, so these will not \
                 be used. Add them under it: freefall notes add \"Courrier\" \"...\"",
            ]
        );
    }
}
