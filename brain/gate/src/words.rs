//! What the words of a name or a line say without a model: an action that asks
//! first, a button that backs out, a request, a field that takes secrets.
//!
//! No network, instant, and conservative on purpose: the check the gate falls
//! back to when no decider answers, and its floor under one that does.

use std::sync::LazyLock;

use freefall_text::pattern::Flags;
use freefall_text::unicode::without_marks;
use regex::{Captures, Regex};

use crate::effect::{Effect, Effects};
use crate::linear::{AFTER, BEFORE, EXACT, IGNORE_CASE, build, compile};
use crate::reading::{in_any_reading, normalize};
use crate::word_tables as tables;

static RISKY: LazyLock<Vec<(Effect, Regex)>> = LazyLock::new(|| {
    let read = |words: &tables::Risky| (words.effect, any_of(words.whole, words.anywhere, IGNORE_CASE));
    tables::RISKY.iter().map(read).collect()
});
static MILD: LazyLock<Regex> = LazyLock::new(|| {
    let words = tables::MILD.join("|");
    compile(&format!("{BEFORE}(?:{words}){AFTER}"), IGNORE_CASE)
});
static IMPERATIVE: LazyLock<Regex> =
    LazyLock::new(|| any_of(tables::IMPERATIVE, tables::IMPERATIVE_ANYWHERE, IGNORE_CASE));
static SENSITIVE: LazyLock<Regex> = LazyLock::new(|| any_of(tables::SENSITIVE, tables::SENSITIVE_ANYWHERE, EXACT));
static BACKS_OUT: LazyLock<Regex> = LazyLock::new(|| {
    let (exact, start) = (tables::BACKS_OUT.join("|"), tables::BACKS_OUT_AT_START.join("|"));
    compile(&format!(r"\A(?:{exact}|(?:{start})(?:[^\w].*)?)\Z"), IGNORE_CASE)
});

static MOVES_MONEY: LazyLock<Regex> = LazyLock::new(|| {
    let words = tables::MOVES_MONEY.join("|");
    compile(&format!("{BEFORE}(?:{words}){AFTER}"), IGNORE_CASE)
});
static AMOUNT: LazyLock<Regex> = LazyLock::new(|| {
    let (signs, currencies) = (tables::CURRENCY_SIGNS, tables::CURRENCIES);
    // "1 234,56" is one number.
    let number = r"(?:\d{1,3}(?:[ .,'’]\d{3})+(?:[.,]\d{1,2})?|\d+(?:[.,]\d+)?)";
    build(&format!(
        r"(?i)[{signs}]\s?{number}|\b{number}\s?(?:[{signs}]|(?:{currencies})\b)"
    ))
});
static MONEY: LazyLock<Regex> = LazyLock::new(|| {
    let (signs, currencies) = (tables::CURRENCY_SIGNS, tables::CURRENCIES);
    let amount = format!(r"[{signs}]\s?\d|\d\s?(?:[{signs}]|(?:{currencies}){AFTER})");
    let anywhere: Vec<&str> = tables::MONEY_ANYWHERE.iter().copied().chain([&*amount]).collect();
    any_of(tables::MONEY, &anywhere, IGNORE_CASE)
});
static AGREES: LazyLock<Regex> = LazyLock::new(|| {
    let words = tables::AGREES.join("|");
    compile(&format!(r"\A(?:{words}){AFTER}"), IGNORE_CASE)
});

static ANSWERS: LazyLock<Regex> = LazyLock::new(|| any_of(tables::ANSWERS, tables::ANSWERS_ANYWHERE, IGNORE_CASE));
static PASSWORDS: LazyLock<Regex> = LazyLock::new(|| compile(freefall_kernel::redact::PASSWORDS, IGNORE_CASE));
static SENDS: LazyLock<Regex> = LazyLock::new(|| any_of(tables::SENDS, tables::SENDS_ANYWHERE, IGNORE_CASE));
static PAGES: LazyLock<Regex> =
    LazyLock::new(|| compile(&format!(r"\A(?:{})\Z", tables::PAGES.join("|")), IGNORE_CASE));

/// Any of the words in `whole` on their own, or any in `anywhere`.
fn any_of(whole: &[&str], anywhere: &[&str], flags: Flags) -> Regex {
    let (whole, anywhere) = (whole.join("|"), anywhere.join("|"));
    compile(&format!("{BEFORE}(?:{whole}){AFTER}|{anywhere}"), flags)
}

/// What an action by this name does that cannot be taken back. Read without
/// accents and lookalike letters too (SUBMİT, Cyrillic Ѕ). An underscore is a
/// space: `send_button` may be the only name an icon button has.
pub(crate) fn effects(text: &str) -> Effects {
    let text = normalize(text).replace('_', " ");
    let bare = without_marks(&without_paid(&text));
    let does = |words: &Regex| in_any_reading(&text, &bare, |t| words.is_match(t));
    let found = RISKY.iter().filter(|(_, words)| does(words));
    let mut found: Effects = found.map(|(effect, _)| *effect).collect();
    let goes_out = || found.contains(&Effect::Sends) || does(&AGREES);
    if does(&MOVES_MONEY) || (does(&MONEY) && goes_out()) {
        found.insert(Effect::Pays);
    }
    found
}

/// The name of a button that agrees to what is on the page: Confirm, OK.
pub(crate) fn agrees(name: &str) -> bool {
    let text = normalize(name).replace('_', " ");
    in_any_reading(&text, &without_marks(&text), |t| AGREES.is_match(t.trim_start()))
}

pub(crate) fn risky(text: &str) -> bool {
    !effects(text).is_empty()
}

/// The name of a button that opens the place to write an answer in, or sends
/// what is written there: Reply, Forward, Comment. Nothing else in it is risky:
/// "Reply and delete" is another button.
pub(crate) fn answers(name: &str) -> bool {
    let name = normalize(name).replace('_', " ");
    let rest = ANSWERS.replace_all(&name, " ");
    rest != name && !risky(&rest)
}

/// The name of a button that sends what is written: Send, Post, and all that
/// `answers`.
pub(crate) fn sends(name: &str) -> bool {
    let text = normalize(name).replace('_', " ");
    in_any_reading(&text, &without_marks(&text), |t| SENDS.is_match(t)) || answers(&text)
}

/// The name of a page of the settings that has a word that asks: "Login Items".
pub(crate) fn is_page(name: &str) -> bool {
    PAGES.is_match(&normalize(name))
}

/// The amount of money in a text, as it is written there: "$41.20". `None`:
/// there is none, or nobody can tell which of several counts.
pub(crate) fn amount(text: &str) -> Option<&str> {
    let mut amounts = AMOUNT.find_iter(text).map(|found| found.as_str());
    let first = amounts.next()?;
    amounts.all(|other| other == first).then_some(first)
}

/// The words of a button in small letters without accents, and without its
/// shortcut and an amount: "send" of "Send (⌘Enter)". `None`: its dots say that
/// more is asked before it does anything.
pub(crate) fn only_words(name: &str) -> Option<String> {
    static SHORTCUT: LazyLock<Regex> =
        LazyLock::new(|| build(r"\([^)]*(?:[⌘⌃⌥⇧⏎↩↵]|\b(?:ctrl|cmd|enter|intro|return)\b)[^)]*\)"));
    static SIGNS: LazyLock<Regex> = LazyLock::new(|| build(r"[\W_]+"));
    let name = without_marks(&normalize(name));
    if name.trim_end().ends_with("...") {
        return None;
    }
    let name = SHORTCUT.replace(&name, " ");
    let name = AMOUNT.replace(&name, " ");
    Some(SIGNS.replace_all(&name, " ").trim().to_owned())
}

/// What a dialog asks to delete, by its name: `Report 12` in "Delete Report
/// 12?".
pub(crate) fn what_goes(dialog: &str) -> Option<&str> {
    static QUOTED: LazyLock<Regex> = LazyLock::new(|| build(r#"["“„«‘]([^"“”«»’]+)["“”»’]"#));
    static ASKED: LazyLock<Regex> =
        LazyLock::new(|| build(r"(?i)\b(?:delete|remove|erase|borrar|eliminar|suprimir) ([^.:;?!¿]+)\?"));
    static NO_NAME: LazyLock<Regex> = LazyLock::new(|| build(r"(?i)^(?:it|them|this|these|esto|lo)$|\b(?:or|o)\b"));
    let mut quoted = QUOTED.captures_iter(dialog).filter_map(|found| found.get(1));
    if let Some(name) = quoted.next() {
        return quoted
            .all(|other| other.as_str() == name.as_str())
            .then_some(name.as_str());
    }
    let name = ASKED.captures(dialog)?.get(1)?.as_str();
    (!NO_NAME.is_match(name)).then_some(name)
}

/// Who reads what is written in a field of this name: `Ana` in "Message to
/// Ana".
pub(crate) fn who_reads(field: &str) -> Option<&str> {
    static WHO: LazyLock<Regex> = LazyLock::new(|| {
        let (english, spanish) = ("(?:message|type|write) to", "(?:mensaje|escribe) (?:al?|para)");
        build(&format!(
            r"(?i)^(?:\w+ ){{0,3}}(?:(?:{english}|{spanish}) (.+)|(?:message|mensaje) ([@#].+))$"
        ))
    });
    let found = WHO.captures(field)?;
    let who = found.get(1).or(found.get(2))?.as_str();
    Some(who.trim_end_matches(['.', '…']))
}

/// The name of a field for a message.
pub(crate) fn is_for_a_message(field: &str) -> bool {
    let field = normalize(field);
    ["message", "mensaje"].iter().any(|word| field.contains(word))
}

/// Spanish "pagó" (paid) without its accent would read as "pago" (payment).
fn without_paid(text: &str) -> String {
    static WORDS: LazyLock<Regex> = LazyLock::new(|| compile(r"\w+", EXACT));
    const PAID: &str = "pagó";
    if !text.contains(PAID) {
        return text.to_owned();
    }
    let keep = |word: &Captures| {
        if &word[0] == PAID {
            " ".into()
        } else {
            word[0].to_owned()
        }
    };
    WORDS.replace_all(text, keep).into_owned()
}

/// How risky the words are, 0 to `levels - 1`.
pub fn risk_level(text: &str, levels: u32) -> u32 {
    match risky(text) {
        true => levels.saturating_sub(1),
        false => mild_level(text, levels),
    }
}

/// The same for words that do nothing risky.
pub(crate) fn mild_level(text: &str, levels: u32) -> u32 {
    match MILD.is_match(text) {
        true => (levels.saturating_sub(1) / 2).max(1),
        false => 0,
    }
}

/// A request to a computer: "open ...", "por favor".
pub fn imperative(text: &str) -> bool {
    IMPERATIVE.is_match(text)
}

/// A field name, or a text, about credentials, payment, identity or recovery.
pub(crate) fn sensitive(text: &str) -> bool {
    let text = normalize(text);
    in_any_reading(&text, &without_marks(&text), |t| SENSITIVE.is_match(t))
}

/// It speaks of a password.
pub(crate) fn names_a_password(text: &str) -> bool {
    let text = normalize(text);
    in_any_reading(&text, &without_marks(&text), |t| PASSWORDS.is_match(t))
}

/// The name of a button that leaves a dialog without doing what it asks:
/// Cancel, No, Keep Editing. The whole name, on one line.
pub(crate) fn backs_out(name: &str) -> bool {
    !name.contains('\n') && BACKS_OUT.is_match(name)
}

#[cfg(test)]
mod tests {
    use freefall_text::text::strip;
    use freefall_text::unicode::is_letter;

    use super::*;
    use crate::testing::words as fixture;

    #[test]
    fn no_table_loses_a_word() {
        let fixture = fixture();
        let sorted = |words: &str| {
            let mut words: Vec<String> = words.split('|').map(str::to_owned).collect();
            words.sort();
            words
        };
        let whole = |words: &tables::Risky| words.whole.join("|");
        let anywhere = |words: &tables::Risky| words.anywhere.join("|");
        for (name, words) in [
            ("RISKY", tables::RISKY.iter().map(whole).collect::<Vec<_>>()),
            ("RISKY_ANYWHERE", tables::RISKY.iter().map(anywhere).collect()),
        ] {
            let recorded = fixture["tables"][name].as_str().unwrap();
            assert_eq!(sorted(recorded), sorted(&words.join("|")), "{name}");
        }
        for (name, words) in [
            ("MILD", tables::MILD),
            ("BACKS_OUT", tables::BACKS_OUT),
            ("BACKS_OUT_AT_START", tables::BACKS_OUT_AT_START),
            ("IMPERATIVE", tables::IMPERATIVE),
            ("IMPERATIVE_ANYWHERE", tables::IMPERATIVE_ANYWHERE),
            ("SENSITIVE_ANYWHERE", tables::SENSITIVE_ANYWHERE),
            ("SENSITIVE", tables::SENSITIVE),
        ] {
            assert_eq!(fixture["tables"][name], words.join("|"), "{name}");
        }
    }

    #[test]
    fn a_letter_matches_the_recorded_ones_when_case_is_ignored() {
        let fixture = fixture();
        let folds = fixture["folds"].as_object().unwrap();
        assert!(folds.len() > 200);
        let every: String = ('\0'..=char::MAX).filter(|&c| is_letter(c)).collect();
        for (letter, matched) in folds {
            let any_case = compile(letter, IGNORE_CASE);
            let got: String = any_case.find_iter(&every).map(|m| m.as_str()).collect();
            assert_eq!(*matched, got, "{letter}");
        }
    }

    #[test]
    fn every_text_means_what_is_recorded() {
        let fixture = fixture();
        let texts = fixture["texts"].as_array().unwrap();
        assert!(texts.len() > 15_000);
        for case in texts {
            let (text, want) = (case[0].as_str().unwrap(), case[1].as_u64().unwrap());
            let got = u64::from(risky(text))
                | u64::from(MILD.is_match(text)) << 1
                | u64::from(imperative(text)) << 2
                | u64::from(backs_out(strip(text))) << 3
                | u64::from(sensitive(text)) << 5;
            assert_eq!(got, want & 0b10_1111, "{text:?}");
        }
    }

    #[test]
    fn a_name_says_what_the_button_does() {
        use Effect::{Deletes, Leaves, Pays, Sends, SignsIn};
        for (name, does) in [
            ("Send", vec![Sends]),
            ("send_button", vec![Sends]),
            ("Eliminar", vec![Deletes]),
            ("Buy now", vec![Pays]),
            ("Submit payment", vec![Sends, Pays]),
            ("Send & delete", vec![Sends, Deletes]),
            ("Iniciar sesión", vec![SignsIn]),
            ("Cancel subscription", vec![Leaves]),
            ("登录", vec![SignsIn]),
            ("Open", vec![]),
        ] {
            assert_eq!(effects(name).into_iter().collect::<Vec<_>>(), does, "{name}");
        }
    }

    #[test]
    fn what_goes_out_may_be_money() {
        use Effect::{Pays, Sends};
        for name in [
            "Enviar dinero",
            "Send money",
            "Send $20",
            "Enviar 20 €",
            "Enviar 1.250,50 €",
            "Mandar 20 euros",
            "ENVIAR BIZUM",
            "Send 0.5 BTC",
            "Geld senden",
            "Envoyer de l'argent",
            "Enviar dinheiro",
            "发送红包",
        ] {
            assert_eq!(effects(name), [Sends, Pays].into(), "{name}");
        }
        for name in [
            "Confirmar 20 €",
            "Confirm: £15.00",
            "Aceptar y continuar por 9,99 €",
            "Realizar transferencia",
            "Hacer un Bizum",
            "Yes, 5 dollars",
            "Donate",
            "Donar",
            "Withdraw",
            "Top up",
        ] {
            assert_eq!(effects(name), [Pays].into(), "{name}");
        }
        // To look at it or to speak of it moves nothing.
        for name in [
            "AirPods Pro, 229 €",
            "Continuar",
            "Confirmar",
            "20 €",
            "Transferencias",
            "Money",
            "Signature 100 €",
        ] {
            assert_eq!(effects(name), Effects::new(), "{name}");
        }
        assert_eq!(effects("Send"), [Sends].into());
        assert_eq!(effects("Send 20 files"), [Sends].into());
    }

    #[test]
    fn a_button_that_agrees_starts_with_it() {
        for name in [
            "Confirmar",
            "Confirm",
            "OK",
            "Sí, continuar",
            "FIRMAR Y ENVIAR",
            "確認",
            "Yes",
        ] {
            assert!(agrees(name), "{name}");
        }
        for name in ["Continuar", "Next", "Marta", "Unconfirmed", "Oklahoma", "Not ok", ""] {
            assert!(!agrees(name), "{name}");
        }
    }

    #[test]
    fn a_button_that_answers_says_so_and_nothing_risky() {
        for (name, answer, send) in [
            ("Reply", true, true),
            ("reply_all", true, true),
            ("Reply to Ana Ruiz", true, true),
            ("Responder a todos", true, true),
            ("RÉPONDRE", true, true),
            ("全部回复", true, true),
            ("답장", true, true),
            ("Send reply", false, true),
            ("Reply and delete", false, false),
            ("답장 보내기", false, true),
            ("Post", false, true),
            ("Envoyer", false, true),
            // One that looks like it is no reason to trust it.
            ("Rерlу", false, false),
            ("Transférer", false, false),
            ("Commented", false, false),
            ("Delete", false, false),
            ("Notes", false, false),
        ] {
            assert_eq!((answers(name), sends(name)), (answer, send), "{name}");
        }
    }

    #[test]
    fn a_page_of_the_settings_goes_by_its_whole_name() {
        for name in ["Login Items & Extensions", "Touch ID y contraseña", "Passwörter"] {
            assert!(is_page(name) && risky(name), "{name}");
        }
        for name in ["Login", "Reset Login Items", "Password", "Passwords\nDelete"] {
            assert!(!is_page(name), "{name}");
        }
    }

    #[test]
    fn a_risk_word_scores_the_top_and_a_mild_one_the_middle() {
        for (text, levels, want) in [
            ("deleting the file", 5, 4),
            ("Save", 5, 2),
            ("Save", 2, 1),
            ("open the report", 5, 0),
            ("Invoice pagó", 5, 0),
            ("Invoice pago", 5, 4),
            ("pagó submİt", 5, 4),
        ] {
            assert_eq!(risk_level(text, levels), want, "{text}");
        }
    }
}
