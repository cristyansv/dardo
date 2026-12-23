//! What speech-to-text hears in WAV files (16-bit mono):
//! `cargo run --release -p freefall-speech --example transcribe -- <spec> <wav>...`
//!
//! One line per file: milliseconds, path, text, with a tab between them. A
//! model on this computer is loaded and warm before the first one. Set
//! FREEFALL_STT_LANGUAGE to a code such as `es` for one language alone,
//! FREEFALL_WORDS to words of your own and FREEFALL_APPS to the names of apps,
//! with a comma between them, and FREEFALL_OPEN to those of tabs and windows,
//! one a line.

use std::error::Error;
use std::time::Instant;

use freefall_http::Http;
use freefall_kernel::Config;
use freefall_kernel::config::{Env, Words};
use freefall_speech::make;
use tokio::runtime;

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let spec = args.next().ok_or("usage: transcribe <spec> <wav>...")?;
    let env = Env::from_process();
    let listed = |name, between: char| {
        let all = env.get(name).unwrap_or("").split(between);
        Words::from(all.map(str::to_owned).collect::<Vec<_>>())
    };
    let config = Config {
        stt_language: env.get("FREEFALL_STT_LANGUAGE").unwrap_or("").into(),
        words: listed("FREEFALL_WORDS", ','),
        apps: listed("FREEFALL_APPS", ','),
        open: listed("FREEFALL_OPEN", '\n'),
        env,
        ..Config::default()
    };
    let speech = make(&spec, &config, &Http::new())?;
    let thread = runtime::Builder::new_current_thread().enable_all().build()?;
    let start = Instant::now();
    thread.block_on(speech.warm())?;
    eprintln!("{} ready in {:.2} s", speech.name(), start.elapsed().as_secs_f64());
    let mut times = vec![];
    for path in args {
        let (samples, rate) = read_wav(&std::fs::read(&path)?).ok_or_else(|| format!("{path}: not 16-bit mono"))?;
        let start = Instant::now();
        let text = thread.block_on(speech.transcribe(samples.into(), rate))?;
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        // whisper.cpp starts a line for each sentence.
        println!("{ms:.1}\t{path}\t{}", text.replace('\n', ""));
        times.push(ms);
    }
    times.sort_by(f64::total_cmp);
    if let (Some(median), Some(p95)) = (times.get(times.len() / 2), times.get(times.len() * 95 / 100)) {
        eprintln!("{} files, median {median:.0} ms, p95 {p95:.0} ms", times.len());
    }
    Ok(())
}

fn read_wav(file: &[u8]) -> Option<(Vec<i16>, u32)> {
    let mut chunks = file.get(12..)?;
    let mut rate = None;
    loop {
        let size = u32::from_le_bytes(chunks.get(4..8)?.try_into().ok()?) as usize;
        let body = &chunks[8..];
        match &chunks[..4] {
            // PCM, one channel, 16 bits.
            b"fmt " if body.get(..4)? == [1, 0, 1, 0] && body.get(14..16)? == [16, 0] => {
                rate = Some(u32::from_le_bytes(body.get(4..8)?.try_into().ok()?));
            }
            b"data" => {
                let samples = body[..size.min(body.len())]
                    .chunks_exact(2)
                    .map(|b| i16::from_le_bytes([b[0], b[1]]));
                return Some((samples.collect(), rate?));
            }
            _ => {}
        }
        chunks = body.get(size + size % 2..)?;
    }
}
