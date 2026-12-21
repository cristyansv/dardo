//! What a recording asks for, before anything is planned.

use std::collections::HashSet;
use std::sync::LazyLock;

use freefall_pycompat::unicode::without_marks;
use regex::Regex;

use crate::audio::{SILENCE_DB, WINDOW, level, samples_in};

/// False for silence: nothing is transcribed, or sent to a service, for a
/// recording without one loud enough moment. A noisy room passes and is left
/// to `clean_transcript`.
pub fn heard_speech(samples: &[i16], rate: u32) -> bool {
    samples
        .chunks(samples_in(WINDOW, rate).max(1))
        .any(|window| level(window) > SILENCE_DB)
}

/// [BLANK_AUDIO], (coughing), *laughs*, ♪
static NOISE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[[^\]]*\]|\([^)]*\)|\*[^*]*\*|[♪♫]+").expect("the pattern is valid"));

/// The spoken words, without the tags speech-to-text writes for noise. Empty
/// when there is nothing else.
pub fn clean_transcript(text: &str) -> String {
    let words = NOISE.replace_all(text, " ");
    if !words.contains(char::is_alphanumeric) {
        return String::new();
    }
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whole utterances only, so "stop the timer" stays a request.
#[rustfmt::skip]
static STOP_WORDS: LazyLock<HashSet<String>> = LazyLock::new(|| {
    [
        // English
        "stop", "stop it", "stop now", "stop that", "stop stop", "cancel", "cancel that", "cancel it", "abort", "halt",
        "never mind", "nevermind", "freeze",
        // French
        "arrête", "arrêtez", "arrête-toi", "arrête toi", "arrête ça", "stoppe", "annule", "annuler",
        // Spanish, Portuguese
        "para", "pare", "detente", "alto", "cancela", "basta", "parar",
        // German
        "stopp", "abbrechen", "aufhören", "hör auf",
        // Arabic, with and without the article and the hamza
        "توقف", "وقف", "قف", "أوقف", "اوقف", "كفى", "إلغاء", "الغاء", "ألغ", "الغ",
        // Hindi, Chinese, Japanese, Korean, Russian
        "रुको", "बंद करो", "रुक जाओ", "停", "停止", "停下", "别动", "取消", "止めて", "やめて", "ストップ", "止まれ",
        "멈춰", "그만", "정지", "стоп", "остановись", "хватит", "отмена",
    ]
    .map(bare)
    .into()
});

/// Said around a stop word.
const POLITE: [&str; 9] = [
    "hey",
    "ok",
    "okay",
    "please",
    "freefall",
    "s'il te plait",
    "por favor",
    "bitte",
    "من فضلك",
];

/// The whole utterance is a stop word: it stops the running task instead of
/// starting one.
pub fn is_stop(text: &str) -> bool {
    let said = bare(&clean_transcript(text));
    let mut said = said.as_str();
    while let Some(rest) = POLITE
        .iter()
        .find_map(|word| said.strip_prefix(word)?.strip_prefix(' '))
    {
        said = rest;
    }
    while let Some(rest) = POLITE
        .iter()
        .find_map(|word| said.strip_suffix(word)?.strip_suffix(' '))
    {
        said = rest;
    }
    // "stop, stop", "arrête arrête"
    let words: Vec<&str> = said.split(' ').collect();
    let repeated = matches!(words.len(), 2 | 3) && words.iter().all(|word| *word == words[0]);
    STOP_WORDS.contains(if repeated { words[0] } else { said })
}

/// Small letters without accents, short vowels or punctuation.
fn bare(text: &str) -> String {
    let letters = without_marks(&text.to_lowercase().replace('’', "'"));
    let kept = |c: char| {
        if c.is_alphanumeric() || "'-".contains(c) {
            c
        } else {
            ' '
        }
    };
    let words: String = letters.chars().map(kept).collect();
    words
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches([' ', '\'', '-'])
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{quiet, recorded, tone};

    #[test]
    fn silence_is_not_speech_but_a_cough_and_a_word_are() {
        for (name, heard) in [("silence", false), ("cough", true), ("en_stop", true)] {
            assert_eq!(heard_speech(&recorded(name), 16_000), heard, "{name}");
        }
        assert!(!heard_speech(&[], 24_000));
        // One loud enough moment, however short the recording around it.
        let sound = [quiet(24_000, 900), tone(24_000, 30, -50.0, 200.0), quiet(24_000, 25)].concat();
        assert!(heard_speech(&sound, 24_000));
        assert!(heard_speech(&tone(24_000, 10, -50.0, 200.0), 24_000));
        assert!(!heard_speech(&tone(24_000, 900, -60.0, 200.0), 24_000));
    }

    #[test]
    fn noise_tags_are_not_words() {
        for noise in [
            "[BLANK_AUDIO]",
            " [ Silence ] ",
            "(coughing)",
            "[gunshot]",
            "*cough*",
            "♪ ♪",
            "...",
            "",
        ] {
            assert_eq!(clean_transcript(noise), "", "{noise}");
        }
        for (text, words) in [
            (" Open the notes. [BLANK_AUDIO]", "Open the notes."),
            ("(music) open\nit ♪♪ now *laughs* ", "open it now"),
            ("افتح الملاحظات", "افتح الملاحظات"),
            ("打开备忘录", "打开备忘录"),
            ("an (open bracket", "an (open bracket"),
        ] {
            assert_eq!(clean_transcript(text), words);
        }
    }

    #[test]
    fn a_stop_word_alone_stops() {
        for stop in [
            "Stop.",
            "stop",
            "STOP!",
            "Stop, stop.",
            "stop stop stop",
            "please stop",
            "Freefall, stop.",
            "stop it",
            "Hey Freefall, stop please!",
            "Cancel.",
            "never mind",
            "Arrête.",
            "arrête !",
            "Arrêtez.",
            "arrête-toi",
            "ARRE\u{302}TE",
            "S’il te plaît, arrête",
            "annule",
            "para",
            "para, por favor",
            "Stopp!",
            "pare",
            "وقف.",
            "توقف",
            "توقّف",
            "قف!",
            "كفى",
            "أوقف",
            "停止。",
            "やめて",
            "멈춰",
            "Стоп!",
            "रुको",
            "बंद करो",
            "[noise] stop",
        ] {
            assert!(is_stop(stop), "{stop}");
        }
        for request in [
            "stop the timer",
            "open the stopwatch",
            "type stop",
            "cancel my subscription",
            "para el correo",
            "arrête la musique",
            "توقف عن التشغيل الآن واغلق النافذة",
            "stop stop stop stop",
            "stop cancel",
            "please",
            "[BLANK_AUDIO]",
            "",
            "Open the notes fixture",
        ] {
            assert!(!is_stop(request), "{request}");
        }
    }
}
