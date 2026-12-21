//! `unicode.rs` against Python on every assigned code point and on random mixes
//! (`fixtures/unicode.py` writes the fixture).

use freefall_pycompat::pyclass::UNIDATA;
use freefall_pycompat::unicode::{casefold, is_letter, is_mark, nfc, nfd, nfkc, without_marks};
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/unicode.json")).unwrap()
}

/// FNV-1a, 64 bits.
fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xCBF2_9CE4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01B3)
    })
}

/// Python's `str(bool)`.
fn python_bool(b: bool) -> String {
    if b { "True".into() } else { "False".into() }
}

fn one(f: fn(&str) -> String) -> impl Fn(char) -> String {
    move |c| f(c.encode_utf8(&mut [0; 4]))
}

#[test]
fn every_code_point_reads_as_in_python() {
    let f = fixture();
    assert_eq!(f["unidata"], UNIDATA);
    let block = f["block"].as_u64().unwrap() as u32;
    let readings: [(&str, Box<dyn Fn(char) -> String>); 7] = [
        ("nfc", Box::new(one(nfc))),
        ("nfd", Box::new(one(nfd))),
        ("nfkc", Box::new(one(nfkc))),
        ("casefold", Box::new(one(casefold))),
        ("without_marks", Box::new(one(without_marks))),
        ("is_mark", Box::new(|c| python_bool(is_mark(c)))),
        ("is_letter", Box::new(|c| python_bool(is_letter(c)))),
    ];
    for (name, read) in readings {
        let want = f["sweeps"][name].as_object().unwrap();
        assert!(want.len() > 45, "{name}: only {} blocks", want.len());
        for (b, hash) in want {
            let first = b.parse::<u32>().unwrap() * block;
            let lines: String = (first..first + block)
                .filter_map(char::from_u32)
                .map(|c| read(c) + "\n")
                .collect();
            assert_eq!(format!("{:016x}", fnv(&lines)), *hash, "{name}, U+{first:04X} and up");
        }
    }
}

#[test]
fn random_mixes_read_as_in_python() {
    let f = fixture();
    let texts = f["texts"].as_array().unwrap();
    assert!(texts.len() >= 400);
    for row in texts {
        let row: Vec<&str> = row.as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        let got = [nfc, nfd, nfkc, casefold, without_marks].map(|f| f(row[0]));
        assert_eq!(got.as_slice(), &row[1..], "{:?}", row[0]);
    }
}
