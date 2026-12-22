//! An app opens again once a program is gone. The shell is a real one, and
//! what opens the app only writes that down.
#![cfg(target_os = "macos")]

use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};

use freefall_system::Reopen;
use tempfile::TempDir;

struct World {
    home: TempDir,
    /// It runs until the test ends it.
    program: Child,
}

impl World {
    /// `fails`: so many times it does not open.
    fn new(fails: usize) -> World {
        let home = tempfile::tempdir().unwrap();
        let open = home.path().join("open");
        let script = format!("#!/bin/sh\necho \"$@\" >> \"$0ed\"\n[ $(wc -l < \"$0ed\") -gt {fails} ]\n");
        fs::write(&open, script).unwrap();
        fs::set_permissions(&open, fs::Permissions::from_mode(0o700)).unwrap();
        let program = Command::new("/bin/sleep").arg("60").spawn().unwrap();
        World { home, program }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.home.path().join(name)
    }

    fn reopen(&self, then: &str, with: &[&OsStr]) {
        let reopen = Reopen {
            after: self.program.id(),
            with: self.at("open"),
        };
        reopen.open(&self.at("My App.app"), then, with).unwrap();
    }

    fn end(&mut self) {
        self.program.kill().unwrap();
        self.program.wait().unwrap();
    }

    /// The lines of what opened it.
    fn opened(&self) -> usize {
        read(&self.at("opened")).lines().count()
    }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn wait_for(mut what: impl FnMut() -> bool) {
    let start = Instant::now();
    while !what() {
        assert!(start.elapsed() < Duration::from_secs(20), "in time");
        sleep(Duration::from_millis(10));
    }
}

#[test]
fn it_opens_when_the_program_is_gone_and_not_before() {
    let mut world = World::new(0);
    world.reopen(
        "echo \"$1 $app\" > \"$2\"",
        &["then".as_ref(), world.at("after").as_ref()],
    );
    sleep(Duration::from_millis(300));
    assert_eq!(world.opened(), 0, "the program still runs");
    world.end();
    let app = world.at("My App.app").display().to_string();
    wait_for(|| read(&world.at("after")) == format!("then {app}\n"));
    assert_eq!(
        read(&world.at("opened")),
        format!("-g {app}\n"),
        "behind the others, and once"
    );
}

#[test]
fn it_tries_again_while_macos_thinks_that_the_app_still_runs() {
    let mut world = World::new(2);
    world.reopen("touch \"$1\"", &[world.at("after").as_ref()]);
    world.end();
    wait_for(|| world.at("after").exists());
    assert_eq!(world.opened(), 3);
}
