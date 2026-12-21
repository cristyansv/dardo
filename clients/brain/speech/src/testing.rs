//! Sounds for the tests, made from numbers.

use std::f64::consts::TAU;

use freefall_http::testing::Received;

/// A steady tone whose level is `dbfs`.
pub fn tone(rate: u32, ms: u32, dbfs: f64, hz: f64) -> Vec<i16> {
    let loudest = 32_768.0 * 10f64.powf(dbfs / 20.0) * 2f64.sqrt();
    let at = |i| (loudest * (TAU * hz * f64::from(i) / f64::from(rate)).sin()) as i16;
    (0..rate * ms / 1000).map(at).collect()
}

/// A tone that rises and falls four times a second, like syllables.
pub fn syllables(rate: u32, ms: u32, dbfs: f64) -> Vec<i16> {
    let shape = |i: usize| 0.15 + 0.85 * (TAU * 2.0 * i as f64 / f64::from(rate)).sin().abs();
    tone(rate, ms, dbfs, 220.0)
        .into_iter()
        .enumerate()
        .map(|(i, x)| (f64::from(x) * shape(i)) as i16)
        .collect()
}

pub fn quiet(rate: u32, ms: u32) -> Vec<i16> {
    vec![0; (rate * ms / 1000) as usize]
}

/// A steady rumble at about `dbfs`.
pub fn fan(rate: u32, ms: u32, dbfs: f64) -> Vec<i16> {
    let mut low = 0.0;
    let rumble = hiss(rate * ms / 1000).map(|x| {
        low = 0.9 * low + 0.1 * x;
        low
    });
    // What the low pass leaves of a level of 1.
    let loudness = 32_768.0 * 10f64.powf(dbfs / 20.0) / (0.1f64 / 1.9).sqrt();
    rumble.map(|x| (x * loudness) as i16).collect()
}

/// `count` numbers around 0 with a deviation of 1, always the same.
pub fn hiss(count: u32) -> impl Iterator<Item = f64> {
    let mut seed: u32 = 3;
    let mut next = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(seed) / 2f64.powi(32)
    };
    (0..count).map(move |_| (0..12).map(|_| next()).sum::<f64>() - 6.0)
}

/// A clip of `tests/fixtures/voice`: a synthetic voice, mono at 16 kHz.
pub fn recorded(name: &str) -> Vec<i16> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../tests/fixtures/voice");
    let file = std::fs::read(format!("{folder}/{name}.wav")).expect("the clip is in the repository");
    let data = file
        .windows(4)
        .position(|chunk| chunk == b"data")
        .expect("a WAV file has samples");
    file[data + 8..]
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect()
}

/// A form that was sent, in words: `name=value` for each field, and of the
/// file its name, its type, its rate and its samples.
pub fn form(request: &Received) -> String {
    let kind = request.header("content-type").expect("a form has a type");
    let boundary = kind.strip_prefix("multipart/form-data; boundary=").expect("a form");
    // One character for each byte.
    let body: String = request.body.iter().copied().map(char::from).collect();
    let (line, end) = (format!("--{boundary}\r\n"), format!("--{boundary}--\r\n"));
    let parts = body.strip_suffix(&end).expect("the form ends").split(&line);
    let parts = parts.filter(|part| !part.is_empty()).map(|part| {
        let (head, value) = part.split_once("\r\n\r\n").expect("a part has a head");
        let value = value.strip_suffix("\r\n").expect("a part ends its line");
        let name = head
            .strip_prefix("Content-Disposition: form-data; name=\"")
            .expect("a name");
        match name.strip_suffix('"') {
            Some(name) => format!("{name}={value}"),
            None => {
                let file = name
                    .replace("\"; filename=\"", "=")
                    .replace("\"\r\nContent-Type: ", ":");
                let wav: Vec<u8> = value.chars().map(|c| c as u8).collect();
                let rate = u32::from_le_bytes(wav[24..28].try_into().expect("four bytes"));
                let samples: Vec<i16> = wav[44..]
                    .chunks_exact(2)
                    .map(|b| i16::from_le_bytes([b[0], b[1]]))
                    .collect();
                format!("{file}:{rate} Hz:{samples:?}")
            }
        }
    });
    parts.collect::<Vec<_>>().join(" ")
}
