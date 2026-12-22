//! The script that starts the AppImage, with a stand-in for the program.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

/// Opens an AppImage whose program is this shell script.
fn open(program: &str, given: &[&str]) -> Output {
    let image = tempfile::tempdir().unwrap();
    let start = image.path().join("AppRun");
    fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("packaging/AppRun"), &start).unwrap();
    let programs = image.path().join("usr/bin");
    fs::create_dir_all(&programs).unwrap();
    let freefall = programs.join("freefall");
    fs::write(&freefall, format!("#!/bin/sh\n{program}\n")).unwrap();
    fs::set_permissions(&freefall, fs::Permissions::from_mode(0o755)).unwrap();
    Command::new(start).args(given).output().unwrap()
}

#[test]
fn it_starts_the_program_or_says_what_is_missing() {
    let started = open(r#"echo "$#: $*"; exit 3"#, &["--text", "a b"]);
    assert_eq!(String::from_utf8_lossy(&started.stdout), "2: --text a b\n");
    assert_eq!(started.status.code(), Some(3));

    // As the loader of Linux says it.
    let loader = "error while loading shared libraries: libpipewire-0.3.so.0: cannot open shared object file";
    let missing = open(&format!("echo '{loader}' >&2; exit 127"), &["--text", "a b"]);
    let words = String::from_utf8_lossy(&missing.stderr);
    assert!(words.contains("sudo apt install libpipewire"), "{words}");
    assert!(!words.contains(loader), "{words}");
    assert_eq!(missing.status.code(), Some(1));
}
