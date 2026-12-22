//! The time a deny check takes grows no faster than the text, whatever is
//! repeated in it: a line waits for the check, and a page can choose the text.

use std::time::Instant;

use freefall_gate::deny::{deny_text, normalize_for_deny, windows_asks, windows_deny_text};
use serde::Deserialize;

/// Twice the text takes twice the time. When every place in it is tried with
/// every other, it takes four times as long.
const MAX_GROWTH: f64 = 3.0;
/// Under this a time is mostly noise, and its growth says nothing.
const NOISE_MS: f64 = 0.5;
/// For the longest text that a line may type.
const MAX_MS: f64 = 15.0;
/// When a short text takes this long, a longer one would not end.
const HOPELESS_MS: f64 = 500.0;
/// The best of so many runs counts. The next one is only tried when that was
/// too slow: the computer has other work too.
const RUNS: [usize; 3] = [5, 15, 31];

type Check = fn(&str) -> bool;

#[derive(Deserialize)]
struct Repeats {
    prefixes: Vec<String>,
    units: Vec<String>,
    sizes: Vec<usize>,
    cap: usize,
}

fn best_ms(check: Check, text: &str, runs: usize) -> f64 {
    let times = (0..runs).map(|_| {
        let start = Instant::now();
        check(text);
        start.elapsed().as_secs_f64() * 1000.0
    });
    times.fold(f64::INFINITY, f64::min)
}

fn grows_too_fast(check: Check, short: &str, long: &str) -> bool {
    RUNS.iter().all(|&runs| {
        let (short, long) = (best_ms(check, short, runs), best_ms(check, long, runs));
        long > NOISE_MS && long > MAX_GROWTH * short.max(NOISE_MS / 2.0)
    })
}

/// What is wrong with the time of a check on a repeat, if anything is.
fn too_slow(check: Check, prefix: &str, unit: &str, repeats: &Repeats) -> Option<&'static str> {
    let text = |times: usize| format!("{prefix}{}", unit.repeat(times));
    if repeats
        .sizes
        .iter()
        .any(|&times| best_ms(check, &text(times), 1) > HOPELESS_MS)
    {
        return Some("does not end");
    }
    let of_length = |length: usize| text(((length - prefix.chars().count()) / unit.chars().count()).max(1));
    let (half, longest) = (of_length(repeats.cap / 2), of_length(repeats.cap));
    let [.., short, long] = repeats.sizes[..] else {
        panic!("growth needs two sizes");
    };
    // A text that is denied is not searched to its end.
    let comparable = check(&half) == check(&longest);
    if grows_too_fast(check, &text(short), &text(long)) || (comparable && grows_too_fast(check, &half, &longest)) {
        return Some("grows faster than the text");
    }
    let slow = RUNS.iter().all(|&runs| best_ms(check, &longest, runs) > MAX_MS);
    slow.then_some("takes too long")
}

#[test]
#[ignore = "it measures time, so it runs alone: cargo test --release -p freefall-gate --test all -- --ignored"]
fn no_repeat_makes_a_check_slow() {
    let repeats: Repeats = serde_json::from_str(include_str!("../fixtures/backtracking.json")).unwrap();
    let checks: [(&str, Check); 3] = [
        ("shell", |text| deny_text(&normalize_for_deny(text))),
        ("windows", windows_deny_text),
        ("defender", windows_asks),
    ];
    let mut slow = vec![];
    for prefix in &repeats.prefixes {
        for unit in &repeats.units {
            for (name, check) in checks {
                if let Some(why) = too_slow(check, prefix, unit, &repeats) {
                    slow.push(format!("{name}, {prefix:?} and {unit:?}: {why}"));
                }
            }
        }
    }
    assert!(slow.is_empty(), "{}", slow.join("\n"));
}
