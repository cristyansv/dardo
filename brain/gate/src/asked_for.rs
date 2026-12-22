//! What the user asked for, in their own words.
//!
//! A line that sends, deletes or closes something runs when they said so, and
//! asks when nobody did. What pays asks whatever they said.
//!
//! Only what they said or wrote themselves may be read here: never what a
//! page, a model or another program says.

use std::sync::LazyLock;

use freefall_text::unicode::without_marks;
use regex::Regex;

use crate::effect::{Effect, Effects};
use crate::reading::normalize;
use crate::word_tables as tables;

/// What stands for a name in braces.
const NAMES: [(&str, &str); 6] = [
    // "envíaselo", "bórralas"
    ("{it}", "(?:me|te|se|nos|os)?(?:l[aoe]s?)?"),
    // The same, but not for who talks: "respóndele", no "respóndeme".
    ("{them}", "(?:se|nos|os)?(?:l[aoe]s?)?"),
    ("{to_them}", "(?:les?|sel[oa]s?)"),
    ("{me}", "(?:me|te|se|nos|os)?"),
    ("{someone}", r"\w+"),
    (
        "{first}",
        "(?:^|(?:and|then|please|to|you|just|now|y|luego|entonces|favor|oye|freefall) )",
    ),
];

static REQUESTS: LazyLock<Vec<(Effect, Regex)>> = LazyLock::new(|| {
    let read = |(effect, words): &(Effect, &[&str])| (*effect, word(words));
    tables::REQUESTS.iter().map(read).collect()
});
static RETURN: LazyLock<Regex> = LazyLock::new(|| word(tables::RETURN));
static NOT_THAT: LazyLock<Regex> = LazyLock::new(|| word(tables::NOT_THAT));
static NOTHING_OF_IT: LazyLock<Regex> = LazyLock::new(|| word(tables::NOTHING_OF_IT));
static GIVES: LazyLock<Regex> = LazyLock::new(|| word(tables::GIVES));
static MONEY: LazyLock<Regex> = LazyLock::new(|| {
    let (signs, money) = (tables::CURRENCY_SIGNS, tables::MONEY.join("|"));
    pattern(&format!(r"[{signs}]|^(?:{money}|{})$", tables::CURRENCIES))
});
static NOT_MONEY: LazyLock<Regex> = LazyLock::new(|| word(&[tables::NOT_MONEY]));
static TAKES_BACK: LazyLock<Regex> = LazyLock::new(|| whole(&format!("(?:{})", tables::TAKES_BACK)));
static ONLY_WRITTEN: LazyLock<Regex> = LazyLock::new(|| word(&[tables::ONLY_WRITTEN]));
static WRITTEN_GOES_OUT: LazyLock<Regex> = LazyLock::new(|| word(&[tables::WRITTEN_GOES_OUT]));

fn pattern(pattern: &str) -> Regex {
    let named = |text: String, (name, stands_for): &(&str, &str)| text.replace(name, stands_for);
    Regex::new(&NAMES.iter().fold(pattern.to_owned(), named)).expect("the pattern is a constant")
}

/// Any of these, as words of their own.
fn word(words: &[&str]) -> Regex {
    pattern(&format!(r"\b(?:{})\b", words.join("|")))
}

fn whole(text: &str) -> Regex {
    pattern(&format!("^{text}$"))
}

/// What the lines of a task may do without a question.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AskedFor {
    /// `None`: nobody knows what the user said, or it was not the user.
    known: Option<Wants>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Wants {
    effects: Effects,
    /// The Return key, whatever it does there.
    by_return: bool,
}

impl AskedFor {
    /// In the user's own words, the last ones last, each time they spoke on a
    /// line of its own.
    pub fn in_words(words: &str) -> AskedFor {
        let said = plain(words);
        let mut wants = Wants::default();
        for line in said.lines() {
            wants.follow(line);
        }
        // "Yes" says it all, and what it is about is on the screen.
        if said.lines().last().is_some_and(|line| APPROVES.is(line)) {
            wants.extend(Wants::all());
        }
        AskedFor { known: Some(wants) }
    }

    /// The line itself is what they said: "close the tab".
    pub fn this_line() -> AskedFor {
        AskedFor {
            known: Some(Wants::all()),
        }
    }

    pub(crate) fn effects(&self) -> Option<&Effects> {
        self.known.as_ref().map(|wants| &wants.effects)
    }

    /// They spoke of money that has to go out.
    pub(crate) fn pays(&self) -> bool {
        self.effects().is_some_and(|wants| wants.contains(&Effect::Pays))
    }

    /// Whether a line that does all this is what they asked for.
    pub(crate) fn covers(&self, does: &Effects, is_return: bool) -> bool {
        let Some(wants) = &self.known else { return false };
        // What goes out may be the money.
        let may_pay = does.contains(&Effect::Pays) || (self.pays() && does.contains(&Effect::Sends));
        !may_pay && (is_return && wants.by_return || does.is_subset(&wants.effects))
    }
}

impl Wants {
    fn all() -> Wants {
        use Effect::{Closes, Deletes, Leaves, Sends, SignsIn};
        Wants {
            effects: [Sends, Deletes, SignsIn, Leaves, Closes].into(),
            by_return: true,
        }
    }

    fn extend(&mut self, more: Wants) {
        self.effects.extend(more.effects);
        self.by_return |= more.by_return;
    }

    /// What they said next. A "no" in it is for all of it: "answer her, but
    /// don't send it".
    fn follow(&mut self, line: &str) {
        static CLAUSE: LazyLock<Regex> =
            LazyLock::new(|| pattern(r"[.,;:!?¡¿()…]+|\b(?:pero|but|sino|mejor|instead)\b"));
        // A comma in an amount ends no clause.
        static DECIMAL: LazyLock<Regex> = LazyLock::new(|| pattern(r"(\d)[.,](\d)"));
        let line = &*DECIMAL.replace_all(line, "$1$2");
        let (mut wanted, mut unwanted) = (Wants::default(), Wants::default());
        for clause in CLAUSE.split(line) {
            let clause = NOTHING_OF_IT.replace_all(clause.trim(), " ");
            if TAKES_BACK.is_match(&clause) {
                (*self, wanted) = Default::default();
            }
            let no = NOT_THAT.find(&clause).map_or(usize::MAX, |no| no.start());
            for (effect, asks) in &*REQUESTS {
                for found in asks.find_iter(&clause) {
                    let side = if no < found.start() { &mut unwanted } else { &mut wanted };
                    side.effects.insert(*effect);
                }
            }
            if let Some(gives) = gives_money(&clause) {
                let side = if no < gives { &mut unwanted } else { &mut wanted };
                side.effects.insert(Effect::Pays);
            }
            for found in RETURN.find_iter(&clause) {
                let side = if no < found.start() { &mut unwanted } else { &mut wanted };
                side.by_return = true;
            }
        }
        if ONLY_WRITTEN.is_match(line) && !WRITTEN_GOES_OUT.is_match(line) {
            unwanted.effects.insert(Effect::Sends);
        }
        self.extend(wanted);
        self.effects.retain(|effect| !unwanted.effects.contains(effect));
        self.by_return &= !unwanted.by_return;
    }
}

/// Where they say that money has to go out: "send Marta 20 euros", and not
/// "send Marta the bill of 20 euros".
fn gives_money(clause: &str) -> Option<usize> {
    const NEAR: usize = 8;
    let is_money = |gives: &regex::Match| {
        let next = clause[gives.end()..].split_whitespace().take(NEAR);
        let mut next = next.take_while(|word| !NOT_MONEY.is_match(word));
        next.any(|word| MONEY.is_match(word))
    };
    GIVES.find_iter(clause).find(is_money).map(|gives| gives.start())
}

/// All that they said is a yes: "sí", "vale, envíalo", "go ahead".
pub fn is_yes(words: &str) -> bool {
    static YES: LazyLock<Answer> = LazyLock::new(|| Answer::of(tables::YES.iter().chain(requests()), []));
    YES.is(&plain(words))
}

/// All that they said is a no: "no", "espera", "don't send it yet".
pub fn is_no(words: &str) -> bool {
    static NO: LazyLock<Answer> = LazyLock::new(|| {
        let also = tables::YES.iter().chain(requests()).chain([&tables::WITH_A_NO]);
        Answer::of([&tables::TAKES_BACK, &tables::NO], also)
    });
    // "No, send it"
    let wants_nothing = AskedFor::in_words(words) == AskedFor::in_words("");
    wants_nothing && NO.is(&plain(words))
}

/// Whatever can be asked for, in a sentence about what is there.
fn requests() -> impl Iterator<Item = &'static &'static str> {
    let requests = tables::REQUESTS.iter().flat_map(|(_, words)| words.iter());
    requests.chain(tables::RETURN)
}

/// "And to Juan, too": it is about what they asked for before.
pub fn refers_back(words: &str) -> bool {
    static BACK: LazyLock<Regex> = LazyLock::new(|| word(&[tables::REFERS_BACK]));
    BACK.is_match(&plain(words))
}

/// "Yes", whatever it is about.
static APPROVES: LazyLock<Answer> = LazyLock::new(|| Answer::of(tables::YES, []));

/// What answers a question when nothing else is said with it.
struct Answer {
    only: Regex,
    any: Regex,
}

impl Answer {
    /// One of the `words` makes it one, whichever of the `others` is with it.
    fn of<'a>(words: impl IntoIterator<Item = &'a &'a str>, others: impl IntoIterator<Item = &'a &'a str>) -> Answer {
        // To send it to somebody by name is a request of its own.
        let nobody = r"[^\w\W]";
        let either = |words: Vec<&str>| words.join("|").replace("{first}", "").replace("{someone}", nobody);
        let words = either(words.into_iter().copied().collect());
        let others = either(others.into_iter().copied().chain([tables::FILLERS]).collect());
        Answer {
            only: whole(&format!("(?:(?:{words}|{others})(?: |$))+")),
            any: word(&[&words]),
        }
    }

    fn is(&self, line: &str) -> bool {
        static MARKS: LazyLock<Regex> = LazyLock::new(|| pattern(r"[^\w'-]+"));
        let line = MARKS.replace_all(line, " ");
        let line = line.trim();
        self.only.is_match(line) && self.any.is_match(line)
    }
}

/// Small letters without accents.
fn plain(words: &str) -> String {
    without_marks(&normalize(words)).replace('’', "'")
}

#[cfg(test)]
mod tests {
    use Effect::{Closes, Deletes, Leaves, Pays, Sends, SignsIn};

    use super::*;

    fn wants(words: &str) -> Vec<Effect> {
        let asked = AskedFor::in_words(words);
        asked.effects().unwrap().iter().copied().collect()
    }

    #[test]
    fn who_asks_for_it_wants_it() {
        for (words, want) in [
            ("envíalo", Sends),
            ("Envíaselo a Ana.", Sends),
            ("vuelve a enviarlo", Sends),
            ("mándale un correo a Juan diciendo que llego tarde", Sends),
            ("puedes mandarle a Ana el enlace?", Sends),
            ("dile a Claude que siga con los tests", Sends),
            ("díselo", Sends),
            ("respóndele que sí", Sends),
            ("contesta al correo de Marc que me parece bien", Sends),
            ("escríbele a mi madre que llego tarde", Sends),
            ("escribe a mi madre que llego tarde", Sends),
            ("avisa a Juan de que salgo", Sends),
            ("pregúntale si viene", Sends),
            ("pídele que lo revise", Sends),
            ("recuérdale a Ana la reunión", Sends),
            ("publica esto en LinkedIn", Sends),
            ("no, envíalo", Sends),
            ("no te olvides de enviarlo", Sends),
            ("no lo guardes, envíalo", Sends),
            ("envía el borrador", Sends),
            ("tell Ana I'm late", Sends),
            ("let Ana know that I'm late", Sends),
            ("reply to Marc that I agree", Sends),
            ("write back to Marc that it's fine", Sends),
            ("text Ana the address", Sends),
            ("please email Ana the report", Sends),
            ("can you post this on X", Sends),
            ("don't forget to send it", Sends),
            ("send the draft", Sends),
            ("borra el último correo de Zalando", Deletes),
            ("bórralo", Deletes),
            ("elimínalos todos", Deletes),
            ("quita a Juan del grupo", Deletes),
            ("mueve esto a la papelera", Deletes),
            ("vacía la papelera", Deletes),
            ("delete the old reports", Deletes),
            ("get rid of it", Deletes),
            ("throw that thing away", Deletes),
            ("cierra la ventana", Closes),
            ("ciérralo todo", Closes),
            ("sal de Chrome", Closes),
            ("quit Slack", Closes),
            ("date de baja de esta newsletter", Leaves),
            ("dame de baja", Leaves),
            ("unsubscribe from this", Leaves),
            ("cancela mi suscripción", Leaves),
            ("cancel my plan", Leaves),
            ("inicia sesión en Netflix", SignsIn),
            ("entra en mi cuenta del banco", SignsIn),
            ("log me in to GitHub", SignsIn),
            ("la contraseña es hunter2", SignsIn),
            ("paga la factura", Pays),
            ("cómpralo", Pays),
            ("order two of them", Pays),
        ] {
            assert_eq!(wants(words), [want], "{words}");
        }
        assert_eq!(
            wants("escríbele a Ana que llego tarde y bórralo de la lista"),
            [Sends, Deletes]
        );
    }

    #[test]
    fn who_does_not_ask_for_it_does_not_want_it() {
        for words in [
            "",
            "abre el informe de marzo",
            "dime qué pone aquí",
            "avísame cuando termine",
            "respóndeme",
            "escribe hola en la nota",
            "escribe un correo a Ana sobre el viernes",
            "abre la última publicación",
            "mira el envío de Amazon",
            "abre el borrador",
            "abre la papelera",
            "busca el pago de Endesa",
            "abre la lista de la compra",
            "tell me what this says",
            "let me know when it is done",
            "read me his reply",
            "write a reply to Ana",
            "select the text",
            "open the last post",
            "thank you",
        ] {
            assert_eq!(wants(words), [], "{words}");
        }
    }

    #[test]
    fn a_no_counts() {
        for words in [
            "no lo envíes",
            "no lo envíes todavía",
            "escríbele a Ana pero no lo envíes",
            "no lo envíes, escríbele y ya está",
            "escríbele a Ana un borrador",
            "déjalo listo para enviar",
            "antes de enviarlo enséñamelo",
            "contesta sin enviarlo",
            "envíalo. No, espera.",
            "envíalo\nno",
            "envíalo a Ana\nespera, déjalo",
            "don't send it yet",
            "write to Ana without sending it",
            "draft an email to Ana and ask her about Friday",
            "send it. Stop.",
            "no borres nada",
            "never delete anything",
        ] {
            assert_eq!(wants(words), [], "{words}");
        }
        assert_eq!(wants("envía el de Ana y no borres el de Juan"), [Sends]);
        // They changed their mind.
        assert_eq!(wants("no lo envíes\nahora sí, envíalo"), [Sends]);
        assert_eq!(wants("no\nenvíalo"), [Sends]);
    }

    #[test]
    fn the_return_key_can_be_what_they_ask_for() {
        let return_key = |words: &str| AskedFor::in_words(words).covers(&[Deletes].into(), true);
        for words in [
            "pulsa enter",
            "Pulsa Enter.",
            "dale a intro",
            "dale al enter",
            "escribe hola y pulsa la tecla intro",
            "press return",
            "hit enter",
            "press the enter key",
            "type ls and press enter",
            "enter",
            "ejecuta los tests",
            "run the tests",
            "haz un commit y push",
            "haz git pull",
        ] {
            assert!(return_key(words), "{words}");
        }
        for words in ["no pulses enter", "enter the room", "escribe hola", "don't run it"] {
            assert!(!return_key(words), "{words}");
        }
        assert!(!AskedFor::in_words("pulsa enter").covers(&[Deletes].into(), false));
    }

    #[test]
    fn what_pays_is_never_covered() {
        for asked in [
            AskedFor::in_words("paga la factura y pulsa enter"),
            AskedFor::in_words("sí"),
            AskedFor::this_line(),
        ] {
            assert!(!asked.covers(&[Pays].into(), true) && !asked.covers(&[Sends, Pays].into(), false));
        }
    }

    #[test]
    fn who_gives_money_pays() {
        for words in [
            "envíale veinte euros a Marta",
            "Envíale 20,50 € a Marta.",
            "envía a mi hermana Marta 20 euros",
            "mándale a Juan Pérez García 20€",
            "manda dinero a Marta",
            "hazle un bizum de diez euros a Luis",
            "haz una transferencia a Marta",
            "pásale cien pavos a Luis",
            "devuélvele los 20 euros a Ana",
            "dona cinco euros a Cruz Roja",
            "send Tom 30 dollars",
            "send $20 to Tom",
            "can you send my sister's friend Tom 30 bucks",
            "give Tom some cash",
            "top up my card",
        ] {
            let asked = AskedFor::in_words(words);
            assert!(asked.pays(), "{words}");
            assert!(!asked.covers(&[Sends].into(), false), "{words}");
            // A yes to the model is no yes to the payment.
            let asked = AskedFor::in_words(&format!("{words}\nsí"));
            assert!(asked.pays() && !asked.covers(&[Sends].into(), true), "{words}");
        }
        for words in [
            "mándale a Ana la factura de veinte euros",
            "envíale el precio en euros",
            "envíale un mensaje a Ana: te debo 20 euros",
            "envíale que son 20 euros",
            "dile a Ana que son 20 euros",
            "send Tom the receipt of 30 dollars",
            "send Tom a message about the money",
            "haz clic en dinero",
            "envíaselo a Marta",
            "put them in order and send them",
        ] {
            let asked = AskedFor::in_words(words);
            assert!(!asked.pays(), "{words}");
            let sends = asked.covers(&[Sends].into(), false);
            assert_eq!(sends, !words.starts_with("haz"), "{words}");
        }
        assert!(!AskedFor::in_words("no le mandes dinero a Marta").pays());
        assert!(!AskedFor::in_words("envíale 20 euros a Marta\nno, espera").pays());
    }

    #[test]
    fn nobody_asked_when_nobody_knows() {
        let nobody = AskedFor::default();
        assert!(!nobody.covers(&[Sends].into(), true) && nobody.effects().is_none());
        let asked = AskedFor::in_words("envíalo");
        assert!(asked.covers(&[Sends].into(), false) && !asked.covers(&[Sends, Deletes].into(), false));
    }

    #[test]
    fn words_can_be_about_what_was_said_before() {
        for words in [
            "y a Juan también",
            "Lo mismo con Marta",
            "otra vez",
            "do it again",
            "Ana too",
        ] {
            assert!(refers_back(words), "{words}");
        }
        for words in ["abre el correo", "open the mail", "mándaselo a Ana"] {
            assert!(!refers_back(words), "{words}");
        }
    }

    #[test]
    fn a_yes_is_all_of_it() {
        // These say yes to anything.
        for words in [
            "sí",
            "Sí.",
            "Sí, sí.",
            "vale",
            "OK",
            "venga, dale",
            "claro que sí",
            "sí, por favor",
            "hazlo",
            "confirma",
            "yes",
            "yeah, go ahead",
            "do it",
        ] {
            assert!(is_yes(words), "{words}");
            assert!(
                AskedFor::in_words(words).covers(&[Sends, Deletes, Closes].into(), false),
                "{words}"
            );
        }
        for words in [
            "sí, envíalo",
            "envíalo",
            "envía el mensaje",
            "que lo envíes",
            "mándalo ya",
            "bórralo",
            "págalo",
            "sí, paga",
            "pulsa enter",
            "send it",
            "OK, send it please",
        ] {
            assert!(is_yes(words), "{words}");
            assert!(
                !AskedFor::in_words(words).covers(&[Sends, Deletes].into(), false),
                "{words}"
            );
        }
        for words in [
            "",
            "no",
            "no, espera",
            "claro que no",
            "si quieres",
            "ya",
            "y ahora",
            "sí, pero cambia la fecha",
            "sí, y luego abre el calendario",
            "envíalo a Juan",
            "escribe a Juan",
            "tell Juan",
            "no lo envíes",
            "vale, abre el correo",
            "sí o no",
            "it",
        ] {
            assert!(!is_yes(words), "{words}");
        }
    }

    #[test]
    fn a_no_is_all_of_it() {
        for words in [
            "no",
            "No.",
            "no, no",
            "nooo",
            "no, gracias",
            "claro que no",
            "mejor no",
            "todavía no",
            "ahora no",
            "espera",
            "no, espera",
            "vale, espera un momento",
            "un segundo",
            "déjalo",
            "olvídalo",
            "cancela",
            "cancélalo",
            "no lo hagas",
            "no quiero",
            "no lo envíes",
            "no se lo mandes todavía",
            "no, no lo borres",
            "no quiero enviarlo",
            "no pulses enter",
            "no le des a enviar",
            "ni hablar",
            "no hace falta",
            "nope",
            "no thanks",
            "no way",
            "not yet",
            "of course not",
            "wait",
            "wait a second",
            "hold on",
            "don't",
            "please don't",
            "don't do it",
            "do not send it",
            "don't press enter",
            "OK, don't send it yet",
            "I don't want to send that",
            "never mind",
            "cancel it",
        ] {
            assert!(is_no(words) && !is_yes(words), "{words}");
        }
        for words in [
            "",
            "sí",
            "envíalo",
            "gracias",
            "un",
            "todavía",
            "i want to",
            "no, envíalo",
            "espera, envíalo",
            "no lo borres, envíalo",
            "no, abre el calendario",
            "no, mejor el viernes",
            "no sé",
            "no lo sé",
            "no veo nada",
            "no a Juan, a Ana",
            "espera a que termine",
            "cancel my plan",
            "don't forget to send it",
            "stop the music",
            "note",
        ] {
            assert!(!is_no(words), "{words}");
        }
    }
}
