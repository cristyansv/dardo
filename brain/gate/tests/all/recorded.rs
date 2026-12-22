//! Every recorded text, line, key and character gets the answer that
//! `fixtures/gate_cases.json` holds. A change to a rule shows here in all the
//! places it reaches.

use std::collections::BTreeMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use freefall_gate::deny::{deny_text, normalize_for_deny, windows_asks, windows_deny_text};
use freefall_gate::keys::{Held, reported_name};
use freefall_gate::rules::Rules;
use freefall_gate::{Action, Verdict};
use freefall_kernel::Platform;
use freefall_kernel::config::RiskCheck;
use freefall_lines::testing::{element, line_on};
use serde::Deserialize;

static RECORDED: LazyLock<Recorded> =
    LazyLock::new(|| serde_json::from_str(include_str!("../fixtures/gate_cases.json")).unwrap());

/// What the letters of the file mean is in its `about`.
#[derive(Deserialize)]
struct Recorded {
    texts: Vec<Text>,
    probes: Vec<Text>,
    fuzz: Vec<Text>,
    lines: Vec<Line>,
    domain: Vec<(u32, u32)>,
    sweeps: Vec<Sweep>,
    reported: Reported,
}

/// A text, the rules that catch it, and how the shell rules read it.
#[derive(Deserialize)]
struct Text(String, u8, #[serde(default)] Option<String>);

#[derive(Deserialize)]
struct Line {
    line: String,
    on: Platform,
    #[serde(default)]
    held: Vec<String>,
    /// By the rules alone, if they say anything.
    verdict: Option<(String, String)>,
    /// It gets a risk score.
    #[serde(default)]
    scored: bool,
    /// Why it asks even with confirmations off.
    closes: Option<String>,
}

#[derive(Deserialize)]
struct Sweep {
    template: String,
    windows: bool,
    deny: Bits,
}

#[derive(Deserialize)]
struct Reported {
    names: Vec<Key>,
    chars: Vec<(u32, String)>,
    pad: Bits,
}

/// What a client calls a key, and what the gate calls it on a Mac and on
/// Windows.
#[derive(Deserialize)]
struct Key(String, String, #[serde(default)] Option<String>);

/// One for each character of `domain`.
#[derive(Deserialize)]
struct Bits(String);

impl Bits {
    fn get(&self, i: usize) -> bool {
        let digit = char::from(self.0.as_bytes()[i / 4]).to_digit(16).unwrap();
        digit >> (i % 4) & 1 == 1
    }
}

fn domain() -> Vec<char> {
    let ranges = RECORDED.domain.iter();
    ranges
        .flat_map(|&(first, last)| first..=last)
        .filter_map(char::from_u32)
        .collect()
}

/// Runs a check that says what is wrong with each item, on every core.
fn check<T: Sync, W: IntoIterator<Item = String>>(items: &[T], wrong: impl Fn(&T) -> W + Sync) {
    assert!(!items.is_empty(), "nothing is recorded");
    let next = AtomicUsize::new(0);
    let work = || {
        let mine = std::iter::from_fn(|| items.get(next.fetch_add(1, Ordering::Relaxed)));
        mine.flat_map(&wrong).collect::<Vec<_>>()
    };
    let cores = thread::available_parallelism().map_or(1, usize::from);
    let all: Vec<String> = thread::scope(|scope| {
        let workers: Vec<_> = (0..cores).map(|_| scope.spawn(work)).collect();
        workers.into_iter().flat_map(|worker| worker.join().unwrap()).collect()
    });
    let shown = all[..all.len().min(50)].join("\n");
    assert!(
        all.is_empty(),
        "{} answers are not the recorded ones:\n{shown}",
        all.len()
    );
}

#[test]
fn every_text_is_read_and_caught_as_recorded() {
    let Recorded {
        texts, probes, fuzz, ..
    } = &*RECORDED;
    let texts: Vec<&Text> = [texts, probes, fuzz].into_iter().flatten().collect();
    check(&texts, |Text(text, caught, read)| {
        let normalized = normalize_for_deny(text);
        let got = u8::from(deny_text(&normalized))
            | u8::from(windows_deny_text(text)) << 1
            | u8::from(windows_asks(text)) << 2;
        let same = got == *caught && normalized == *read.as_ref().unwrap_or(text);
        (!same).then(|| format!("{text:?}: {got}, read as {normalized:?}"))
    });
}

#[test]
fn every_line_gets_its_verdict() {
    let button = element("AXButton", "OK");
    check(&RECORDED.lines, |line| {
        let held: Held = line.held.iter().collect();
        let cmd = line_on(&line.line, &button);
        let rules = |risk_check| Rules {
            platform: line.on,
            risk_check,
        };
        let mutating = rules(RiskCheck::Mutating);
        let verdict = mutating
            .rule_check(&cmd, &held)
            .map(|v| (v.action.as_str().to_owned(), v.reason));
        let scored = [mutating, rules(RiskCheck::Off)].map(|rules| rules.needs_risk_check(&cmd, &held));
        let unasked = mutating.without_confirmations(&cmd, Verdict::confirm("risky"), &held);
        let still_asks = (unasked.action == Action::Confirm).then_some(unasked.reason);
        let same = verdict == line.verdict
            && scored == [line.scored, false]
            && still_asks == line.closes
            && mutating.closes(&cmd, &held) == line.closes;
        let show = || {
            format!(
                "{cmd} on {:?} with {held:?}: {verdict:?} {scored:?} {still_asks:?}",
                line.on
            )
        };
        (!same).then(show)
    });
}

#[test]
fn every_character_in_a_command_counts_as_recorded() {
    let domain = domain();
    check(&RECORDED.sweeps, |sweep| {
        let wrong = domain.iter().enumerate().filter(|&(i, c)| {
            let text = sweep.template.replace("{}", &c.to_string());
            let denied = if sweep.windows {
                windows_deny_text(&text)
            } else {
                deny_text(&normalize_for_deny(&text))
            };
            denied != sweep.deny.get(i)
        });
        wrong
            .map(|(_, c)| format!("{:?} with {c:?}", sweep.template))
            .collect::<Vec<_>>()
    });
}

#[test]
fn every_key_a_client_reports_gets_its_name() {
    let Reported { names, chars, pad } = &RECORDED.reported;
    check(names, |Key(sent, mac, windows)| {
        let got = [false, true].map(|windows| reported_name(sent, windows));
        let same = got == [mac, windows.as_ref().unwrap_or(mac)].map(String::clone);
        (!same).then(|| format!("{sent:?}: {got:?}"))
    });
    let renamed: BTreeMap<u32, &String> = chars.iter().map(|(c, name)| (*c, name)).collect();
    let domain: Vec<(usize, char)> = domain().into_iter().enumerate().collect();
    check(&domain, |&(i, c)| {
        let alone = c.to_string();
        let name = renamed.get(&u32::from(c)).copied().unwrap_or(&alone);
        let is_control = reported_name(&format!("{c}ctrl{c}"), false) == "control";
        let same = [false, true]
            .iter()
            .all(|&windows| reported_name(&alone, windows) == *name);
        (!same || is_control != pad.get(i)).then(|| format!("{c:?}"))
    });
}
