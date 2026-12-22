//! What tells a text from what to write about, where and for whom.

use freefall_text::text::lower;

use super::said::{Ends, Word, parts};
use super::vocabulary::*;
use crate::pattern::fits;

fn is(word: &Word, one_of: &str) -> bool {
    one_of.split('|').any(|one| one == word.key)
}

fn is_any(word: &Word, lists: &[&str]) -> bool {
    lists.iter().any(|one_of| is(word, one_of))
}

/// How many of the first words are one of these ways to say it.
fn begins(words: &[Word], ways: &[&str]) -> Option<usize> {
    const LONGEST: usize = 4;
    let keys: Vec<&str> = words.iter().take(LONGEST).map(|word| word.key.as_str()).collect();
    let is_one = |count: &usize| ways.iter().any(|way| fits(way, &keys[..*count]));
    (1..=keys.len()).rev().find(is_one)
}

fn is_whole(words: &[Word], ways: &[&str]) -> bool {
    begins(words, ways) == Some(words.len())
}

fn ends_with(words: &[Word], ways: &[&str]) -> bool {
    (1..=2.min(words.len())).any(|count| is_whole(&words[words.len() - count..], ways))
}

fn has(words: &[Word], ways: &[&str]) -> bool {
    (0..words.len()).any(|from| begins(&words[from..], ways).is_some())
}

/// "Llegaré", "terminó", "acabaron", "cerramos": hardly any noun ends so.
fn ends_as_a_verb(word: &Word) -> bool {
    const ENDINGS: [&str; 10] = ["ré", "rá", "rás", "rán", "ó", "aron", "ieron", "aban", "amos", "emos"];
    let word = lower(word.bare);
    ENDINGS.iter().any(|end| word.ends_with(end))
}

/// "Preguntando", "disculpándote", "perfectamente". "Fernando" has a capital.
fn is_a_way_to_write(word: &Word) -> bool {
    const PRONOUNS: [&str; 10] = ["me", "te", "se", "nos", "os", "le", "les", "lo", "la", "selo"];
    let ends = |word: &str| ["ando", "iendo", "yendo"].iter().any(|end| word.ends_with(end));
    let mut without_one = PRONOUNS.iter().filter_map(|pronoun| word.key.strip_suffix(pronoun));
    let is_a_way = ends(&word.key) || without_one.any(ends) || word.key.ends_with("mente");
    is_a_way && word.bare.starts_with(char::is_lowercase)
}

fn tells(word: &Word) -> bool {
    is_any(word, &TELLS) || ends_as_a_verb(word)
}

/// "Lo miro", "la llamamos", and neither "lo mismo" nor "la prueba".
fn tells_of_it(words: &[Word]) -> bool {
    let [it, verb, ..] = words else { return false };
    // Several things end with an "s".
    let of_several = is(it, "los|las") && verb.key.ends_with('o') && !is(verb, NUMBERS_IN_O);
    is(it, IT) && (of_several || is_any(verb, &[TELLS[1], DONE_WITH_IT]) || ends_as_a_verb(verb))
}

/// "Te dejo las llaves", "se me ha olvidado", "lo tengo": and neither "te esto",
/// of "escríbete esto", nor "lo como un poema".
pub fn tells_with_a_pronoun(words: &[Word]) -> bool {
    let [pronoun, next, ..] = words else { return false };
    let is_next = |ways: &[&str]| is_any(next, ways);
    // "Te lo explico", "se la mando".
    let goes_on = || is_next(&[IT]) && tells_with_a_pronoun(&words[1..]);
    match pronoun.key.as_str() {
        _ if pronoun.ends != Ends::Nothing => false,
        "te" => is_next(&[I_DO_TO_YOU, IT_DOES_TO_US]) || ends_as_a_verb(next) || goes_on(),
        "nos" => is_next(&[WE_DO_TO_US, IT_DOES_TO_US]) || goes_on(),
        "se" => is_next(&[WHOM, IT_DOES_TO_US]) || goes_on(),
        "lo" | "la" | "los" | "las" => is_next(&[I_DO_IT, DONE_WITH_IT]) && is_about_it(&words[1..]),
        _ => false,
    }
}

/// "Necesito para mañana" needs its "lo". "Necesito enviarlo" does not: that is
/// why they want it written.
fn is_about_it(words: &[Word]) -> bool {
    let has_done = is(&words[0], HAVE);
    let Some((verb, rest)) = words[usize::from(has_done)..].split_first() else {
        return false;
    };
    let is_done = |word: &Word| is(word, DONE_TO_IT) || ends_as_done(word) && !is(word, NOT_DONE_TO_IT);
    let is_all = rest.is_empty() || verb.ends != Ends::Nothing;
    let goes_on = || [&WHEN[..], &WITH_IT].iter().any(|ways| begins(rest, ways).is_some());
    (!has_done || is_done(verb)) && (is_all || goes_on() || is_done(&rest[0]))
}

/// "A ti te toca", "a mí me va bien".
fn tells_of_whom(words: &[Word]) -> bool {
    matches!(words, [to, whom, again, ..] if is(to, "a") && is(whom, TO_WHOM) && is(again, WHOM))
}

/// "Recibida la transferencia", and not "traducido al inglés".
fn tells_what_is_done(words: &[Word]) -> bool {
    matches!(words, [done, thing, ..] if ends_as_done(done) && is(thing, THE_THING_DONE))
}

fn ends_as_done(word: &Word) -> bool {
    const ENDINGS: [&str; 8] = ["ado", "ada", "ados", "adas", "ido", "ida", "idos", "idas"];
    ENDINGS.iter().any(|end| word.key.ends_with(end))
}

/// "Revisa el informe", "apúntame para el jueves", "check the logs".
fn asks_others(words: &[Word]) -> bool {
    let first = &words[0];
    let is_stressed = lower(first.bare).contains(['á', 'é', 'í', 'ó', 'ú']);
    is(first, ASKS_OTHERS) || first.key.ends_with("me") && is_stressed || asks_in_english(words)
}

/// "Comprar", "llamar". Most of those with "-er" are English nouns.
fn is_to_do(word: &Word) -> bool {
    let ends = |end| word.key.len() > 3 && word.key.ends_with(end);
    (ends("ar")
        || ends("ir")
        || is(
            word,
            "hacer|ver|volver|devolver|poner|leer|coger|recoger|responder|traer",
        ))
        && !is(word, NOT_TO_DO)
}

/// "Check the logs", and not "check failed".
fn asks_in_english(words: &[Word]) -> bool {
    matches!(words, [verb, thing, ..] if is(verb, ASKS_OTHERS_IN_ENGLISH) && is(thing, THE_THING))
}

/// Whether these words are the text. `is_unsure`: only when people say them to
/// each other. `asks`: they were asked for with a question. `mark`: between
/// the verb and them.
pub fn is_a_text(words: &[Word], is_unsure: bool, asks: bool, mark: Option<char>) -> bool {
    let parts = parts(words);
    // "Type 🙂": nothing in it says anything else.
    let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
        return !is_unsure;
    };
    let is_likely = is_a_message(words).unwrap_or(!is_unsure && !hides_an_a(&words[0], mark));
    if is_whole(words, &APPROVES) {
        return true;
    }
    let is_aimed = is_aimed(first, true)
        || parts.len() > 1 && is_aimed(last, false)
        || [first, last]
            .iter()
            .any(|part| ends_the_order(part, asks_others(words)));
    is_likely && !is_aimed && !is_unclear(words, &parts, asks) && !does_more(words, mark)
}

/// Whether somebody tells something, and asks nobody for anything.
pub fn is_told(words: &[Word]) -> bool {
    is_a_message(words) == Some(true) && !asks_others(words)
}

/// Whether it begins as people do when they write to each other, or as what is
/// to be written. `None`: as neither, like a name or a search.
fn is_a_message(words: &[Word]) -> Option<bool> {
    let first = words.first()?;
    let next = words.get(1).filter(|_| first.ends == Ends::Nothing);
    let is_next = |one_of| next.is_some_and(|next| is(next, one_of));
    let is_an_address = first.bare.contains('@');
    if first.opens || is_an_address || is(first, COMMANDS) || begins(words, &SAYS).is_some() {
        return Some(true);
    }
    if begins(words, &AGAIN).is_some() {
        return Some(false);
    }
    if is(first, QUESTIONS) {
        let end = words.iter().find(|word| word.ends == Ends::Sentence);
        return Some(end.is_some_and(|word| word.asks) || is(first, ASKS_AT_ONCE) && is_next(ASKING));
    }
    if let Some(count) = begins(words, &WHEN) {
        let (_, verbs) = THINGS[0];
        let rest = &words[count..];
        return Some(rest.first().is_some_and(|word| is(word, verbs)) || is_a_message(rest) == Some(true));
    }
    if tells_of_it(words) || tells_of_whom(words) || tells_what_is_done(words) {
        return Some(true);
    }
    if let Some(says) = says_how_it_is(parts(words)[0]) {
        return Some(says);
    }
    let tells = tells(first) || asks_others(words) || is(first, ASKING) && is_next(ASKED);
    if !tells
        && [Some(first), next]
            .into_iter()
            .flatten()
            .any(|word| is_any(word, &WRITINGS))
    {
        return Some(false);
    }
    if tells || is(first, GREETS) {
        return Some(true);
    }
    (is_any(first, &TO_BE_WRITTEN) || is_a_way_to_write(first)).then_some(false)
}

/// "La reunión es a las diez", and neither "la hora de la reunión" nor "la
/// hora que está arriba". `None`: it does not begin with a thing.
fn says_how_it_is(part: &[Word]) -> Option<bool> {
    let (_, verbs) = THINGS.iter().find(|(things, _)| is(&part[0], things))?;
    let may_be_a_verb = |at, word| at > 1 || is(word, IS) || is(&part[0], ALONE);
    let is_verb = |at: usize, word| {
        let is_one = is(word, verbs) || ends_as_a_verb(word);
        is_one && may_be_a_verb(at, word) && !is(&part[at - 1], OF)
    };
    let mut rest = part.iter().enumerate().skip(1);
    let is_which = |word| is_any(word, &[WHICH, QUESTIONS]);
    let says = rest.find(|&(at, word)| is_verb(at, word) || is_which(word));
    let introduces = part.get(1).is_some_and(|word| is(word, INTRODUCES));
    Some(!introduces && says.is_some_and(|(_, word)| !is_which(word)))
}

/// "Escribe a Ana" sounds like "escribe Ana".
fn hides_an_a(first: &Word, mark: Option<char>) -> bool {
    let mut letters = first.bare.chars();
    let begins_with_it = letters.next().is_some_and(|c| ['A', 'Á'].contains(&c));
    mark.is_none() && begins_with_it && letters.next().is_some_and(char::is_lowercase)
}

/// Whether a part says how the text should be, where it goes or who gets it.
/// `is_first`: the text begins with it.
fn is_aimed(part: &[Word], is_first: bool) -> bool {
    /// An order ends with it: "… en el canal de los de ventas".
    const LONGEST: usize = 8;
    let last = &part[part.len() - 1];
    // Its own marks hold it together: "¿tenéis mesa para Marta?"
    if part[0].opens && last.ends == Ends::Sentence || last.asks && is_any(&part[0], &[ASKING, QUESTIONS]) {
        return false;
    }
    let greets = is(&part[0], GREETS);
    let told = begins(part, &SAYS).unwrap_or(0);
    let mut has_verb = says_how_it_is(part) == Some(true) || asks_others(part);
    let is_to_do = is_to_do(&part[0]);
    for (at, word) in part.iter().enumerate() {
        let next = part.get(at + 1);
        let is_next = |one_of| next.is_some_and(|next| is(next, one_of));
        let is_to_one = greets && is(word, "a|al|to") && !is_next(READERS);
        let belongs = is(word, BELONGS) || is_first && (is(word, JOINS) || is_to_one);
        if is_to_do && is(word, OF_WHAT_TO_DO) || tells_of_whom(&part[at..]) {
            continue;
        }
        let is_loose = !has_verb && belongs && (at == 0) != is_first && at >= told;
        let is_there = is(word, TO_OR_IN) && names_a_place(&part[at + 1..], greets);
        let is_nobody = part.get(at + 2).is_some_and(|whom| is(whom, NOBODY));
        let is_theirs = is(word, "a|para|to|for") && is_next(OF_SOMEBODY) && !is_nobody && at >= told;
        let is_at_the_end = part.len() - at <= LONGEST;
        if is_loose || is_at_the_end && (is(word, STYLE) || is_there || is_theirs) {
            return true;
        }
        has_verb |= tells(word) || tells_of_it(&part[at..]) || THINGS.iter().any(|(_, verbs)| is(word, verbs));
    }
    false
}

/// `greets`: "hola a todos" says hello to all of them.
fn names_a_place(rest: &[Word], greets: bool) -> bool {
    let Some(place) = rest.iter().take(3).find(|word| !is(word, OF_A_PLACE)) else {
        return false;
    };
    let is_name = place.bare.starts_with(char::is_uppercase) && !is(place, NO_PLACE);
    let is_place = is_any(place, &PLACES) || is_any(place, &WRITINGS);
    (is_name || is_place) && !(greets && is(place, READERS))
}

/// Its last words are not of the text: "hola aquí", "hola tres veces".
/// `asks_others`: "run the tests again" is what they have to do.
fn ends_the_order(part: &[Word], asks_others: bool) -> bool {
    let is_there = part.len() > 1 && is(&part[part.len() - 2], IS_THERE);
    let happened = part.iter().any(|word| is(word, HAPPENED));
    ends_with(part, &[THERE]) && !is_there
        || ends_with(part, &AGAIN) && !happened && !asks_others
        || ends_with(part, &[TIMES])
}

/// They think aloud, change their mind, spell, go on, or talk to the agent.
fn is_unclear(words: &[Word], parts: &[&[Word]], asks: bool) -> bool {
    let last = parts[parts.len() - 1];
    let later = &parts[1..];
    let corrects =
        |part: &&[Word]| is_whole(part, &[HESITATES_ALONE]) || is_whole(part, &CORRECTS) && !part[part.len() - 1].asks;
    let is_digo = |pair: &[Word]| is(&pair[1], "digo") && !is(&pair[0], BEFORE_DIGO);
    // "Javier con b"
    let is_letter = |word: &Word| word.bare.chars().count() == 1 && word.bare.chars().all(char::is_alphabetic);
    let spells = |pair: &[Word]| is(&pair[0], "con|sin|with|without") && is_letter(&pair[1]) && !is(&pair[1], "a");
    let to_the_agent = !later.is_empty() && is_whole(last, &[RIGHT]) && words[words.len() - 1].asks
        || later.len() == 1 && is(&words[0], HELLO) && is_whole(last, &THANKS);
    has(words, &SPELLED)
        || words
            .iter()
            .any(|word| is(word, HESITATES) || asks && is(word, QUESTIONS))
        || later.iter().rev().skip(1).any(corrects)
        || later.iter().any(|part| begins(part, &TAKES_BACK).is_some())
        || words.windows(2).any(|pair| is_digo(pair) || spells(pair))
        || ends_with(last, &COURTESIES)
        || to_the_agent
        || words.iter().any(|word| word.ends == Ends::Part && is(word, GOES_ON[1]))
        || words
            .split_inclusive(|word| word.ends == Ends::Sentence)
            .any(is_unfinished)
}

/// They look for the next word: "mañana no puedo ir a la", "we need the, um".
/// Not so "a la una", "vale, para" and "what is it for?".
pub fn is_unfinished(words: &[Word]) -> bool {
    let Some((end, before)) = words.split_last() else {
        return false;
    };
    let is_after = |one_of: &str| before.last().is_some_and(|word| is(word, one_of));
    let is_alone = before.last().is_some_and(|word| word.ends != Ends::Nothing);
    let is_an_hour = is(end, "una") && is_after("la");
    let is_a_stop = is(end, "para") && (is_alone || before.is_empty());
    let needs_another = is_any(end, &GOES_ON) && !is_an_hour && !is_a_stop || is(end, "él") && !is_after(BEFORE_HIM);
    is(end, HESITATES) || is_alone && is(end, HESITATES_ALONE) || needs_another && !end.asks
}

/// "Apaga el", "mute me", "subráyalo": an order, unless somebody does it.
fn may_be_an_order(words: &[Word]) -> bool {
    let word = &words[0];
    let says_something = tells(word) || THINGS.iter().any(|(_, verbs)| is(word, verbs)) || is(word, GREETS);
    let is_known = says_something || is(word, NO_ORDER) || is_any(word, &TO_BE_WRITTEN);
    let is_about = |things| word.ends == Ends::Nothing && words.get(1).is_some_and(|thing| is(thing, things));
    // "Volved a probar"
    let is_spanish = words.get(1).is_some_and(|a| is(a, "a")) && words.get(2).is_some_and(is_to_do);
    let has_a_thing =
        word.key.ends_with(['a', 'e']) && is_about(A_THING) || is_about(A_THING_IN_ENGLISH) && !is_spanish;
    let with_it = ["lo", "la", "los", "las", "le", "les", "me"]
        .iter()
        .any(|it| word.key.ends_with(it));
    let is_stressed_before = lower(word.bare).contains(['á', 'é', 'í', 'ó', 'ú']);
    !is_known && (has_a_thing || with_it && is_stressed_before)
}

/// More follows than the text: "… y abre Slack", "… pero no lo envíes".
fn does_more(words: &[Word], mark: Option<char>) -> bool {
    let (asks_others, told) = (asks_others(words), begins(words, &SAYS).unwrap_or(0));
    let is_set_apart = mark.is_some_and(|mark| mark != ':');
    let is_next = |at: usize| match at {
        0 => is_set_apart,
        _ => words[at - 1].ends != Ends::Nothing || is(&words[at - 1], AND),
    };
    let may_do = |at: usize| is(&words[at], MAY_DO_NEXT) || at > 0 && may_be_an_order(&words[at..]);
    let does = |at: usize| begins(&words[at..], &DOES_NEXT).is_some() || !asks_others && may_do(at);
    is(&words[0], DOES_IT) || has(words, &NOT_SENT) || (told..words.len()).any(|at| is_next(at) && does(at))
}
