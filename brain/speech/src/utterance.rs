//! What a recording asks for, before anything is planned.

use std::collections::HashSet;
use std::sync::LazyLock;

use freefall_text::unicode::without_marks;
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
type Words = LazyLock<HashSet<String>>;

#[rustfmt::skip]
static STOP_WORDS: Words = LazyLock::new(|| {
    [
        // English
        "stop", "stop it", "stop now", "stop that", "stop stop", "abort", "halt", "never mind", "nevermind", "freeze",
        // French
        "arrête", "arrêtez", "arrête-toi", "arrête toi", "arrête ça", "stoppe",
        // Spanish, Portuguese
        "para", "pare", "detente", "alto", "basta", "basta ya", "parar",
        // German
        "stopp", "aufhören", "hör auf",
        // Arabic, with and without the hamza
        "توقف", "وقف", "قف", "أوقف", "اوقف", "كفى",
        // Hindi, Chinese, Japanese, Korean, Russian
        "रुको", "बंद करो", "रुक जाओ", "停", "停止", "停下", "别动", "止めて", "やめて", "ストップ", "止まれ",
        "멈춰", "그만", "정지", "стоп", "остановись", "хватит",
    ]
    .map(bare)
    .into()
});

/// They stop, too. A button that closes a question has these names, so they are
/// also for one that is open.
#[rustfmt::skip]
static CANCEL_WORDS: Words = LazyLock::new(|| {
    [
        // English
        "cancel", "cancel that", "cancel it",
        // French
        "annule", "annuler",
        // Spanish, Portuguese
        "cancela", "cancelar", "cancélalo", "cancélala", "cancela eso", "cancela esto",
        // German
        "abbrechen",
        // Arabic, with and without the article and the hamza
        "إلغاء", "الغاء", "ألغ", "الغ",
        // Chinese, Russian
        "取消", "отмена",
    ]
    .map(bare)
    .into()
});

/// "Mute the sound" is about the Mac.
#[rustfmt::skip]
static MUTE_WORDS: Words = LazyLock::new(|| {
    [
        // English
        "mute", "mute yourself", "mute the mic", "mute the microphone", "turn off the mic", "turn off the microphone",
        "stop listening", "stop listening to me", "don't listen", "don't listen to me",
        // Spanish
        "silencio", "silencia el micro", "silencia el micrófono", "apaga el micro", "apaga el micrófono",
        "deja de escuchar", "deja de escucharme", "para de escuchar", "para de escucharme", "no escuches",
        "no me escuches",
        // "Mute" as a Spanish voice says it, and the model writes it
        "mude",
    ]
    .map(bare)
    .into()
});

/// Said around these words.
const POLITE: [&str; 11] = [
    "hey",
    "ok",
    "okay",
    "please",
    "freefall",
    "s'il te plait",
    "por favor",
    "vale",
    "oye",
    "bitte",
    "من فضلك",
];

/// The whole utterance is a stop word: it stops the running task instead of
/// starting one.
pub fn is_stop(text: &str) -> bool {
    is_one_of(&STOP_WORDS, text) || is_cancel(text)
}

/// It stops, and is for the question that an app has open as well.
pub fn is_cancel(text: &str) -> bool {
    is_one_of(&CANCEL_WORDS, text)
}

/// The whole utterance is for a microphone that is always open: nobody is to
/// listen any more.
pub fn is_mute(text: &str) -> bool {
    is_one_of(&MUTE_WORDS, text)
}

fn is_one_of(all: &HashSet<String>, text: &str) -> bool {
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
    all.contains(if repeated { words[0] } else { said })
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
            "Vale, para.",
            "Oye, basta ya, por favor",
        ] {
            assert!(is_stop(stop) && !is_mute(stop), "{stop}");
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

    #[test]
    fn what_means_cancel_stops_and_is_told_from_the_others() {
        for cancel in [
            "Cancel.",
            "cancel that",
            "Freefall, cancel it, please!",
            "Cancel, cancel.",
            "Annule.",
            "annuler",
            "Cancela.",
            "¡Cancela, cancela!",
            "Vale, cancela, por favor.",
            "Cancelar",
            "Cancélalo.",
            "cancelala",
            "Cancela eso.",
            "cancela esto",
            "Abbrechen!",
            "إلغاء",
            "الغ",
            "取消。",
            "Отмена.",
        ] {
            assert!(is_cancel(cancel) && is_stop(cancel) && !is_mute(cancel), "{cancel}");
        }
        for stop in [
            "Stop.",
            "para",
            "alto",
            "basta",
            "never mind",
            "abort",
            "arrête",
            "停止",
            "стоп",
        ] {
            assert!(is_stop(stop) && !is_cancel(stop), "{stop}");
        }
        for request in [
            "cancel my subscription",
            "cancela la reunión",
            "cancela eso de ayer",
            "stop cancel",
            "",
        ] {
            assert!(!is_cancel(request) && !is_stop(request), "{request}");
        }
    }

    #[test]
    fn whoever_says_so_wants_nobody_to_listen() {
        for mute in [
            "Mute.",
            "Freefall, mute!",
            "Mute yourself, please.",
            "Mute the mic.",
            "Mude.",
            "Turn off the microphone.",
            "Stop listening.",
            "Stop listening to me!",
            "Don’t listen.",
            "Silencio.",
            "Silencio, por favor.",
            "Silencia el micrófono.",
            "Vale, silencia el micro.",
            "Apaga el micro",
            "Deja de escuchar.",
            "Oye, deja de escucharme.",
            "Para de escuchar",
            "No escuches.",
            "¡No me escuches!",
        ] {
            assert!(is_mute(mute) && !is_stop(mute), "{mute}");
        }
        for other in [
            "Mute the sound.",
            "Silencia el sonido.",
            "Pon el Mac en silencio.",
            "Mute the channel.",
            "Silencia la conversación.",
            "You're on mute.",
            "Estás en silencio.",
            "Can you mute?",
            "Unmute.",
            "Stop listening to that album.",
            "Deja de escuchar esa lista y pon otra.",
            "No escuches lo que dice.",
            "Escucha.",
            "",
        ] {
            assert!(!is_mute(other), "{other}");
        }
    }
}
