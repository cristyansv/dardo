//! The program as whoever starts it meets it.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use tempfile::TempDir;

/// The program in a home of its own, with no settings and no keys.
fn freefall(home: &TempDir, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_freefall"));
    command
        .args(args)
        .env_clear()
        .env("HOME", home.path())
        .current_dir(home.path());
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn ran(args: &[&str]) -> (i32, String, String) {
    let home = tempfile::tempdir().unwrap();
    let Output { status, stdout, stderr } = freefall(&home, args).output().unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (status.code().unwrap(), text(stdout), text(stderr))
}

/// It listens; also what it said first.
fn started(command: &mut Command) -> (Child, String) {
    let mut brain = command.spawn().unwrap();
    let mut output = BufReader::new(brain.stdout.take().unwrap());
    let mut said = String::new();
    while !said.contains("brain listening on ws://127.0.0.1:") {
        assert_ne!(output.read_line(&mut said).unwrap(), 0, "it ended: {said}");
    }
    (brain, said)
}

fn ended(brain: &mut Child) -> Option<i32> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        if let Some(status) = brain.try_wait().unwrap() {
            return status.code();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    brain.kill().unwrap();
    panic!("it goes on");
}

#[test]
fn a_mistake_in_the_command_is_not_a_failure_of_the_program() {
    assert_eq!(
        ran(&["--version"]).1,
        format!("freefall {}\n", env!("CARGO_PKG_VERSION"))
    );
    let (code, _, why) = ran(&["serve", "--pointer", "x"]);
    assert_eq!(
        (code, &why[..]),
        (2, "error: there is no option --pointer: see freefall --help\n")
    );
    let (code, _, why) = ran(&["serve", "--port", "0", "--stt-language", "klingon"]);
    assert_eq!(code, 2);
    assert!(why.starts_with("error: unknown language \"klingon\""), "{why}");
}

#[test]
fn it_says_which_speech_models_are_here() {
    let (code, models, _) = ran(&["speech-model"]);
    assert_eq!(code, 0);
    let first = "cohere:transcribe-2-nano   481 MB  not here  understands best, in 14 languages\n";
    assert!(models.starts_with(first), "{models}");
    assert!(
        models.lines().count() > 1 && models.lines().all(|line| line.contains("  not here  ")),
        "{models}"
    );
}

#[test]
fn a_taken_port_is_said() {
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port().to_string();
    let (code, _, why) = ran(&["serve", "--port", &port, "--provider", "openai:m"]);
    assert_eq!(code, 2);
    assert!(why.contains("is already in use"), "{why}");
}

#[test]
fn a_brain_goes_on_until_it_is_told_to_end() {
    let home = tempfile::tempdir().unwrap();
    let (mut brain, said) = started(&mut freefall(
        &home,
        &["serve", "--port", "0", "--provider", "openai:m"],
    ));
    assert!(said.contains("(provider=openai:m decider=local)"), "{said}");
    std::thread::sleep(Duration::from_millis(50));
    assert!(brain.try_wait().unwrap().is_none());
    let pid = brain.id().to_string();
    assert!(Command::new("kill").args(["-TERM", &pid]).status().unwrap().success());
    assert_eq!(ended(&mut brain), Some(0));
    let mut why = String::new();
    brain.stderr.take().unwrap().read_to_string(&mut why).unwrap();
    assert_eq!(why, "");
    let left = home.path().join(".freefall").read_dir().unwrap();
    assert_eq!(left.count(), 0, "nothing says that a brain is there");
}

#[test]
fn another_agent_gets_its_answers_over_stdio() {
    let home = tempfile::tempdir().unwrap();
    let mut mcp = freefall(&home, &["mcp"]).stdin(Stdio::piped()).spawn().unwrap();
    let mut input = mcp.stdin.take().unwrap();
    writeln!(input, r#"{{"jsonrpc": "2.0", "id": 1, "method": "ping"}}"#).unwrap();
    let mut answer = String::new();
    BufReader::new(mcp.stdout.take().unwrap())
        .read_line(&mut answer)
        .unwrap();
    assert_eq!(answer, "{\"id\":1,\"jsonrpc\":\"2.0\",\"result\":{}}\n");
    drop(input);
    assert_eq!(ended(&mut mcp), Some(0));
}
