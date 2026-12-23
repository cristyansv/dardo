//! What people say when the last thing went wrong, or when they want it once more:
//! in English and in Spanish, and as they were understood.

use std::sync::LazyLock;

use freefall_text::pattern::Pattern;
use freefall_text::text::lower;
use freefall_text::unicode::without_marks;

use crate::kept;

/// Who says these wants one more of something, or a bit more of it. "Up" and
/// "sube" are not here: who says them twice can mean to tidy up, or a file.
const MORE: &[&str] = &[
    "next|previous|more|another|again|undo|redo|go (?:back|forward)",
    "siguiente|proxim[oa]|anterior|mas|otr[oa]s?|atras|adelante|deshaz|rehaz",
];

/// All that they say is that they want it once more.
const AGAIN: &[&str] = &[
    "(?:do )?(?:(?:it|that) )?(?:again|once more|one more time)",
    "(?:(?:hazlo|dale) )?(?:otra vez|de nuevo|una vez mas)|vuelve a hacerlo|repitelo",
];

/// Before what they mean.
const OPENERS: &[&str] = &[
    "no|nope|nah|but|well|wait|stop|hey|oh|uh|ok|okay|please|sorry",
    "que(?= no )|pero si|pero|bueno|pues|nada|espera|para|oye|vale|mira|a ver",
    "hombre|eh|ay|uy|uf|vaya|por favor|perdona|freefall",
];
/// And in the middle of it.
const FILLERS: &str = "again|once more|please|otra vez|de nuevo|una vez mas|por favor";

/// They begin so when the last thing went wrong. A comma is where a part of what
/// they say ends, and a space where it goes on.
const WRONG: &[&str] = &[
    // No.
    "(?:no|nope|nah) ,$",
    "(?:no|nope|nah) , (?!(?:no , )*(?:gracias|nada|espera|ya|esta bien|thank|nothing|wait|its (?:fine|ok)))",
    r"not (?!(?:yet|now|bad|today|really|sure|at all|needed|necessary)\b)\w+|still (?:not|nothing)",
    r"no (?:es|era) (?!(?:urgente|importante|necesari[oa]|nada)\b)|(?:asi|ahi|aqui) no|(?:es[oae]|est[oae]) no ,",
    r"no (?:(?:me|te|se|lo|la|los|las) )*(?:ha|has|han) \w+|no se (?!(?:si|que|como|cual|donde|quien|nada)\b)\w+",
    r"no (?:me |se )?(?:funcion|sirve|deja|gusta|entiend|escuchas|oyes|haces)\w*|no (?:me |se )?va ,",
    "no (?:hace|hizo|hiciste|paso|cambia|cambio|sale) nada|no (?:lo|la|los|las) (?:veo|encuentro|oigo)",
    "no (?:te )?(?:queria|quiero|pedi|dije) es[oae]|no esta (?:bien|ahi|(?:abiert|cerrad|enviad|guardad)[oa])",
    // It did something else, or nothing.
    r"(?:it|(?:this|that|the)(?: \w+)?) (?:still )?(?:didnt|doesnt|hasnt|(?:did|does|has) not) ",
    r"(?:its|thats|(?:it|(?:this|that|the)(?: \w+)?) (?:is|was)) not (?!(?:bad|urgent|important|necessary)\b)",
    r"(?:it|(?:this|that|the)(?: \w+)?) (?:isnt|wasnt) (?!(?:bad|urgent|important|necessary)\b)",
    "(?:its|thats|(?:it|this|that) (?:is|was)) (?:still|gone|incorrect|the (?:old|other|same))",
    r"(?:it|that) (?!(?:worked|helped|looked|seemed)\b)\w+ed|it (?:keeps|went|broke)|(?:it|that) (?:did|does) nothing",
    r"(?:you|youre|it|this|that|its|thats) (?:\w+ )*wrong|(?:the )?wrong (?:\w+ )?,$",
    "(?:did not|didnt|does not|doesnt) work|nothing (?:happened|changed|works)",
    "what happened ,|que (?:ha pasado|paso) ,|sigue (?:sin|igual|ahi|(?:abiert|cerrad)[oa]s?)",
    "(?:es[oae] |est[oae] )?esta (?:todo )?mal|mal ,|fatal ,|al reves|es[oae] (?:no (?:es|era)|(?:es|era) (?:lo de|otr[oa]))",
    r"(?:el|la|los|las) \w+ no (?:se |me )?(?:ha|han|funciona|esta|va|sale)",
    // That was me, and I should not have.
    r"you (?:did not|didnt|keep|sent|wrote|put|went|took|left|\w+ed)|(?:did|have) you",
    "why (?:did|didnt|are|arent|have|havent) you",
    "why (?:doesnt|didnt|isnt|wont|is) (?:it|this|that) (?:still|not|open|close|work)",
    "what (?:did you do|are you doing|have you done) ,|que (?:(?:me )?has (?:hecho|puesto)|haces|estas haciendo) ,",
    r"te (?:has|equivocas|confundes|equivocaste)|(?:(?:me|lo|la|los|las|se) )*has \w+",
    r"por que (?:no )?(?:has|haces|estas|(?:me|lo|la|los|las) \w+)|por que no (?:se )?(?:ha|abre|cierra|funciona)",
    // I said something else.
    "i (?:said|meant|(?:told|asked) you|asked for the)|i (?:do not|dont|did not|didnt) (?:want|mean|say)",
    "i (?:do not|dont|cannot|cant) (?:see|hear|find) (?:it|that|them|any)",
    "(?:te )?he dicho|te (?:he pedido|dije|pedi)|queria decir|me referia",
    // Away with it, or once more.
    "(?:undo|cancel|revert) (?:it|this|that) ,|(?:put|take|bring) (?:it|that) back ,",
    "never mind|forget it|(?:ill|i will) do it|dejalo ,|da igual|olvidalo|(?:ya )?lo hago yo",
    "(?:deshaz|cancela) (?:eso|esto) ,|deshazlo|try (?:(?:it|that) )?(?:again|once more)",
    "(?:intentalo|prueba) (?:otra vez|de nuevo)|vuelve a intentarlo|otra vez (?:no|igual|mal)",
];

/// The last thing went wrong, if they say this right after it.
pub fn says_it_failed(said: &str) -> bool {
    static ITS_WRONG: LazyLock<Pattern> = LazyLock::new(|| begins(WRONG, r"(?:(?!\w)|(?<= ))"));
    ITS_WRONG.is_in(&in_parts(said))
}

/// They say no more than that they want the last thing once more.
pub fn wants_it_again(said: &str) -> bool {
    static ONCE_MORE: LazyLock<Pattern> = LazyLock::new(|| begins(AGAIN, " (?:, )?(?:please |por favor )?,$"));
    ONCE_MORE.is_in(&in_parts(said))
}

/// They want one more of something, or a bit more of it.
pub fn wants_more(said: &str) -> bool {
    static MORE_OF_IT: LazyLock<Pattern> = LazyLock::new(|| Pattern::plain(&format!(r"\b(?:{})\b", MORE.join("|"))));
    MORE_OF_IT.is_in(&plain(said))
}

/// Only the words, without case, accents and punctuation. None are there when
/// they are only counted.
pub fn plain(said: &str) -> String {
    let words = if kept::is_count(said) {
        String::new()
    } else {
        in_parts(said)
    };
    let words = words.split_whitespace().filter(|word| *word != ",");
    words.collect::<Vec<_>>().join(" ")
}

/// And without what says nothing about what they want.
pub fn wanted(said: &str) -> String {
    static AROUND: LazyLock<Pattern> = LazyLock::new(|| {
        let openers = OPENERS.join("|");
        Pattern::plain(&format!(r"^(?:(?:{openers})(?: |$))+|\b(?:{FILLERS})\b"))
    });
    plain(&AROUND.replace(&plain(said), |_| String::new()))
}

/// The words with a comma for each punctuation between them, and one at the end.
fn in_parts(said: &str) -> String {
    static SIGNS: LazyLock<Pattern> = LazyLock::new(|| Pattern::plain(r"(?:\s*[^\w\s])+\s*"));
    let words = without_marks(&lower(said)).replace(['\'', '’'], "");
    let parts = SIGNS.replace(&words, |_| " , ".into());
    format!("{} ,", parts.trim_matches([' ', ',']))
}

/// What they say begins with one of these, whatever they say before that.
fn begins(words: &[&str], ends: &str) -> Pattern {
    let (openers, words) = (OPENERS.join("|"), words.join("|"));
    Pattern::plain(&format!("^(?:(?:{openers}) (?:, )?)*(?:{words}){ends}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_talks_so_has_seen_it_go_wrong() {
        for said in [
            "No.",
            "No, no, eso no.",
            "No ha funcionado.",
            "Pero no se ha abierto.",
            "No lo has enviado",
            "¿Pero qué haces?",
            "Eso no es lo que te he pedido.",
            "Ese no.",
            "Que no, que el de la derecha.",
            "Que no es ahí",
            "No, abajo del todo.",
            "Lo has hecho mal",
            "Te has confundido de ventana.",
            "Has borrado lo que no era.",
            "Sigue sin funcionar",
            "El botón no se ha movido",
            "No se enciende.",
            "¿Por qué has cerrado la ventana?",
            "¿Qué ha pasado?",
            "Está todo mal.",
            "No quería eso",
            "Te he dicho el último",
            "Deshaz eso, por favor.",
            "Inténtalo otra vez.",
            "Bueno, da igual",
            "That did not work.",
            "It didn’t work, do it again",
            "Didn't work",
            "It still doesn't work.",
            "Nothing happened.",
            "Nope, the other one.",
            "Not there",
            "Stop, that's not right.",
            "That was not the one.",
            "The window did not close",
            "It's still open.",
            "It opened something else",
            "You clicked the wrong button.",
            "Wrong one",
            "You missed the last sentence.",
            "Did you even click it?",
            "Why did you close it?",
            "What are you doing?",
            "I said the second one",
            "I don't see it.",
            "Oh no, undo that.",
            "Never mind, I'll do it myself.",
            "Try that again.",
        ] {
            assert!(says_it_failed(said), "{said}");
        }
    }

    #[test]
    fn another_order_or_a_thank_you_says_nothing_of_the_kind() {
        for said in [
            "",
            "No, gracias.",
            "No, no, espera",
            "No pasa nada",
            "No hace falta.",
            "No es urgente, para mañana",
            "No sé, ¿tú qué opinas?",
            "No guardes los cambios",
            "Esta no la borres.",
            "Eso es.",
            "Eso está bien",
            "¿Qué has hecho hoy?",
            "Escribe a Juan que el enlace no funciona.",
            "Busca por qué no funciona el wifi",
            "Deshaz el último cambio",
            "Vale, ahora cierra la ventana.",
            "Déjalo así.",
            "No, thank you",
            "No problem.",
            "Not now",
            "Nothing else",
            "That's right.",
            "It worked",
            "It is not urgent, mark it as low",
            "Wrong Turn, play it on Netflix",
            "I asked for a refund, write that to them",
            "Tell Ana that it did not work",
            "Undo the last change",
            "Cancel the meeting",
            "Put it back in the folder.",
            "Why is the sky blue?",
            "What time is it?",
        ] {
            assert!(!says_it_failed(said), "{said}");
        }
    }

    #[test]
    fn once_more_is_all_they_say_then() {
        for said in [
            "Again.",
            "do it again, please",
            "one more time",
            "¡Otra vez!",
            "Hazlo otra vez, por favor",
        ] {
            assert!(wants_it_again(said), "{said}");
        }
        for said in [
            "open it again",
            "abre la otra vez que puse",
            "again and again he says",
            "",
        ] {
            assert!(!wants_it_again(said), "{said}");
        }
    }

    #[test]
    fn an_order_is_the_same_whatever_they_say_around_it() {
        for (one, other) in [
            ("Abre la última factura.", "¡abre la ultima, factura!"),
            ("Open it", "No, open it again please"),
            ("Cierra la pestaña", "Oye, cierra otra vez la pestaña, por favor"),
            ("What’s on?", "whats on"),
        ] {
            assert_eq!(wanted(one), wanted(other));
        }
        assert_ne!(wanted("open the first one"), wanted("open the last one"));
        for said in ["", "¿?", "Again!", "Oye", "(22 letters)"] {
            assert_eq!(wanted(said), "", "{said}");
        }
    }

    #[test]
    fn some_words_ask_for_one_more_of_it() {
        for said in ["Next tab", "un poco más alto", "Go back.", "¡Atrás!"] {
            assert!(wants_more(said), "{said}");
        }
        for said in ["open the mail", "mastica", "tidy up", "sube el archivo", "call me back"] {
            assert!(!wants_more(said), "{said}");
        }
    }
}
