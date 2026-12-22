//! What a longer request begins with: "abre Safari" of "abre Safari y busca
//! vuelos a Roma". That can run while a model still reads all of it.
//!
//! Only to open an app: that is right whatever the rest comes to, and twice is
//! the same as once. The rest must not take it back, put both off, or be about
//! what is in front until then. An app that opens too early is much worse than
//! one that waits for the model, as all does here that is not known.

use crate::Intent;
use crate::phrase::{Situation, recognize};
use crate::said::{Ends, Word, begins, has, is, is_whole, parts, words};
use crate::words::as_order;

const AND: &str = "y|e|and|then";
/// Before the verb of the next step: "y luego ahí", "and then please", "y, eh,".
const THEN: &str = "y|e|and|then|luego|despues|entonces|ahora|now|ahi|alli|there|tambien|also|just|please|porfa|por|\
                    favor|eh|em|mmm|um|uh|er|erm|like|pues";

/// Verbs of a next step, by what the words after them can be about.
const VERBS: [(Kind, &str); 8] = [
    (
        Kind::Tells,
        "di|decir|cuenta|apunta|anota|escribe|teclea|pregunta|contesta|responde|comenta|avisa|recuerda|mira|comprueba|\
         revisa",
    ),
    (
        Kind::Tells,
        "tell|ask|let|note|jot|write|type|enter|text|message|reply|answer|remind|check|see|work",
    ),
    (
        Kind::Seeks,
        "busca|encuentra|crea|haz|anade|agrega|redacta|abre|lee|ensena|muestra|da|saca|calcula|suma|multiplica|divide|\
         convierte|programa|agenda|reserva|compra|pide|elige|escoge|compara|dibuja|disena",
    ),
    (
        Kind::Seeks,
        "search|find|look|google|create|make|add|draft|file|open|read|show|give|get|calculate|multiply|divide|convert|\
         schedule|book|buy|order|pick|choose|compare|draw|design",
    ),
    (
        Kind::Does,
        "pon|mete|reproduce|ve|entra|vuelve|inicia|empieza|comienza|sigue|continua|une|llama|ejecuta|compila|instala|\
         carga|descarga|graba|activa|desactiva|conecta|desconecta|enciende|apaga|silencia|quita|cambia|renombra|ajusta|\
         sube|baja|marca|acepta|rechaza|invita|publica|ordena|filtra|recorta|gira|rota|archiva|vacia|borra|mueve|cierra|\
         pulsa|selecciona",
    ),
    (
        Kind::Does,
        "play|shuffle|go|join|sign|log|start|carry|continue|resume|call|run|build|put|set|install|load|download|upload|\
         record|turn|switch|connect|disconnect|mute|change|rename|mark|accept|decline|invite|post|sort|filter|trim|crop|\
         rotate|archive|empty|delete|move|close|click|press|select",
    ),
    (
        Kind::Moves("un|una|otro|otra|algo"),
        "manda|envia|reenvia|comparte|adjunta|copia|pega|guarda|deja|traduce|resume|imprime",
    ),
    (
        Kind::Moves("a|an|another|something"),
        "send|forward|email|share|attach|copy|paste|save|leave|translate|summarize|summarise|print",
    ),
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    /// All that follows is what somebody is to be told, or what they ask.
    Tells,
    /// A time is about the thing: "busca vuelos para mañana". A condition is
    /// about when to do it.
    Seeks,
    /// So is a time: "pon jazz a las ocho".
    Does,
    /// It may be about what is in front until then: "manda el documento". Not
    /// so with one of these words, for something new.
    Moves(&'static str),
}

/// These have a time of their own: "pon una alarma a las siete".
const TIMED: &str = "alarma|despertador|temporizador|recordatorio|reunion|cita|evento|alarm|timer|reminder|meeting|\
                     appointment|event|call";
const CONDITIONS: [&str; 4] = [
    "cuando|si|hasta|mientras|luego|despues|when|if|once|until|unless|while|after|later",
    "en cuanto",
    "una vez que",
    "as soon as",
];
const TIMES: [&str; 5] = [
    "manana|tomorrow|tonight|cada|every",
    "esta|this noche|tarde|afternoon|evening|morning",
    "el|este|on|this|next lunes|martes|miercoles|jueves|viernes|sabado|domingo|monday|tuesday|wednesday|thursday|friday|\
     saturday|sunday",
    "a|para|sobre la|las una|dos|tres|cuatro|cinco|seis|siete|ocho|nueve|diez|once|doce",
    "at one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|noon|midnight",
];
/// "En cinco minutos", "in half an hour".
const PUTS_OFF: &str = "en|dentro|in";
const SPANS: &str = "segundo|segundos|minuto|minutos|min|hora|horas|rato|momento|second|seconds|minute|minutes|hour|hours|\
                     while|moment";

/// They want something else, or something else before it.
const TAKES_BACK: [&str; 6] = [
    "pero|but|instead|rather|perdon|perdona|sorry|digo|espera|wait|actually|nada|olvida|olvidalo|dejalo|cancela|cancel",
    "quiero|queria decir",
    "en vez|lugar",
    "i mean|meant",
    "never mind",
    "scratch|forget|strike that|it",
];
/// Between two marks: "…, no, abre Chrome".
const TAKES_BACK_ALONE: &str = "no|bueno";
/// "Mejor en Chrome", and not "el mejor hotel".
const BETTER: &str = "mejor|better";
const BEFORE: &str = "antes|primero|before|first";

/// What is in front, or is marked there.
const IN_FRONT: [&str; 4] = [
    "esto|eso|aquello|these|those|seleccion|seleccionado|seleccionada|seleccionados|seleccionadas|selection|selected|\
     abierto|abierta|abiertos|abiertas",
    "have|had open",
    "estoy|estaba leyendo|viendo|mirando|escribiendo|editando",
    "i'm|am|was reading|watching|writing|editing|looking",
];
const THIS: &str = "este|esta|estos|estas|ese|esa|esos|esas|this";
/// "Esta tarde", "this week".
const OF_TIME: &str = "tarde|noche|manana|semana|mes|ano|finde|fin|lunes|martes|miercoles|jueves|viernes|sabado|domingo|\
                       afternoon|evening|morning|week|weekend|month|year|monday|tuesday|wednesday|thursday|friday|\
                       saturday|sunday";
/// "Lo que pone" is there, and "lo que tengo hoy" is not.
const WHAT_THERE_IS: [&str; 1] = ["lo que"];
const TO_DO: [&str; 1] = ["lo que tengo|tenemos|hay|queda hoy|manana|para|pendiente|por|este|esta|el"];
/// "Cerca de aquí" is on no screen.
const NEAR: &str = "de|por|desde|near|around|from";
/// "The text" is in front, and "the text of the song" is somewhere else.
const THINGS: &str = "texto|parrafo|documento|archivo|archivos|fichero|articulo|imagen|enlace|url|pagina|pestana|pestanas|\
                      ventana|ventanas|text|paragraph|document|file|files|article|image|picture|link|page|tab|tabs|\
                      window|windows";
const THE: &str = "el|la|los|las|the";
const OF: &str = "de|del|que|sobre|para|con|web|llamado|llamada|of|from|about|for|that|with|called|named";
/// After "that" they begin a sentence: "write that the rent is due".
const TELLS_THAT: &str = "i|i'm|i'll|i've|i'd|we|we're|we'll|we've|you|you're|he|he's|she|she's|they|they're|it|it's|the|a|an|\
                          my|our|your|his|her|there|there's|nobody|everybody|everything";

/// The name of an app that can open at once, for a request that a model has to
/// read. Whether there is one of that name, only the Mac knows.
pub fn first_app(text: &str, situation: &Situation) -> Option<String> {
    let words = words(text);
    let opens = |at: usize| {
        let first = text[..words[at].at].trim_end_matches(|c: char| !c.is_alphanumeric());
        match recognize(first, situation)? {
            Intent::Open(name) => Some((at, name)),
            _ => None,
        }
    };
    let next = (1..words.len()).filter(|&at| is_next(&words, at) && Step::read(&words[at..]).is_some());
    let (at, name) = next.filter_map(opens).next()?;
    stands(&words[at..]).then_some(name)
}

/// Something new can begin there.
fn is_next(words: &[Word], at: usize) -> bool {
    at == 0 || words[at - 1].ends != Ends::Nothing || is(&words[at], AND)
}

/// Whether the step before these words is right whatever they come to.
fn stands(rest: &[Word]) -> bool {
    let begins: Vec<usize> = (0..rest.len())
        .filter(|&at| is_next(rest, at) && Step::read(&rest[at..]).is_some())
        .collect();
    let ends = begins.iter().skip(1).copied().chain([rest.len()]);
    let mut steps = begins
        .iter()
        .zip(ends)
        .filter_map(|(&at, end)| Step::read(&rest[at..end]));
    let is_first_now = steps.next().is_some_and(|step| !step.is_about_it && step.is_for_now());
    let is_more_now = |step: Step| !(step.is_about_it && matches!(step.kind, Kind::Moves(_))) && step.is_for_now();
    is_first_now && steps.all(is_more_now) && !takes_back(rest) && !is_about_the_front(rest)
}

/// One thing to do, up to the next one.
struct Step<'w, 'a> {
    kind: Kind,
    /// "Pégalo", "find it": what that is was said before, or is in front.
    is_about_it: bool,
    /// After the verb.
    about: &'w [Word<'a>],
}

impl<'w, 'a> Step<'w, 'a> {
    /// "Y luego búscame…", "and then find…". `None`: no verb that is known here.
    fn read(words: &'w [Word<'a>]) -> Option<Step<'w, 'a>> {
        let words = &words[words.iter().position(|word| !is(word, THEN))?..];
        let keys: Vec<&str> = words.iter().take(2).map(|word| word.key.as_str()).collect();
        let (verb, taken) = as_order(&keys);
        let (kind, is_with_it) = kind_of(verb)?;
        let about = &words[taken..];
        let is_about_it = is_with_it || about.first().is_some_and(|word| is(word, "it|them"));
        Some(Step {
            kind,
            is_about_it,
            about,
        })
    }

    fn is_for_now(&self) -> bool {
        let is_new = |new: &str| {
            let mut articles = self.about.iter().filter(|word| is(word, new) || is(word, THE));
            articles.next().is_some_and(|word| is(word, new))
        };
        match self.kind {
            Kind::Tells => return true,
            Kind::Moves(new) if !is_new(new) => return false,
            _ if has(self.about, &[TIMED]) => return true,
            Kind::Does if is_at_a_time(self.about) => return false,
            _ => {}
        }
        !has(self.about, &CONDITIONS) && !is_put_off(self.about)
    }
}

/// Of a verb with its pronouns, and whether one of them is a thing: "búscame",
/// "mándaselo", "buscar", "buscas".
fn kind_of(verb: &str) -> Option<(Kind, bool)> {
    const THING: [&str; 5] = ["", "lo", "la", "los", "las"];
    const WHOM: [&str; 7] = ["", "me", "te", "se", "le", "les", "nos"];
    let is_one = |verb: &str| VERBS.iter().find(|(_, verbs)| verbs.split('|').any(|one| one == verb));
    let in_any_form = |verb: &str| {
        let to_do = verb.strip_suffix('r').map(|verb| match verb.strip_suffix('i') {
            Some(verb) => format!("{verb}e"),
            None => verb.to_owned(),
        });
        let asked = verb.strip_suffix('s').filter(|verb| verb.ends_with('a'));
        let found = is_one(verb).or_else(|| is_one(&to_do?)).or_else(|| is_one(asked?));
        found.map(|(kind, _)| *kind)
    };
    THING.iter().find_map(|thing| {
        let verb = verb.strip_suffix(thing)?;
        let kind = WHOM.iter().find_map(|whom| in_any_form(verb.strip_suffix(whom)?))?;
        Some((kind, !thing.is_empty()))
    })
}

fn is_at_a_time(words: &[Word]) -> bool {
    let is_a_number = |word: &Word| word.key.starts_with(|c: char| c.is_ascii_digit());
    let at_a_number = |pair: &[Word]| is(&pair[0], "at|las") && is_a_number(&pair[1]);
    has(words, &TIMES) || words.windows(2).any(at_a_number)
}

fn is_put_off(words: &[Word]) -> bool {
    /// "In the next half an hour".
    const FAR: usize = 5;
    let is_a_span = |from: usize| words[from..].iter().take(FAR).any(|word| is(word, SPANS));
    (0..words.len()).any(|at| is(&words[at], PUTS_OFF) && is_a_span(at))
}

/// "…, no, mejor abre Chrome", "… but first save it".
fn takes_back(rest: &[Word]) -> bool {
    let is_after = |at: usize, one_of: &str| at > 0 && is(&rest[at - 1], one_of);
    let is_set_apart = |at: usize| at > 0 && (rest[at - 1].ends != Ends::Nothing || is_after(at, AND));
    let is_later = |word: &Word| is(word, "luego|despues") && word.ends != Ends::Nothing;
    has(rest, &TAKES_BACK)
        || is_later(&rest[0])
        || parts(rest).iter().any(|part| is_whole(part, &[TAKES_BACK_ALONE]))
        || rest.iter().enumerate().any(|(at, word)| {
            is(word, BETTER) && !is_after(at, "el|la|los|las|lo|un|una|the|a|any")
                || is(word, BEFORE) && is_set_apart(at)
                // "Busca vuelos no abre Chrome": nobody says no to an order so.
                || is_after(at, "no|o|or") && kind_of(&word.key).is_some()
        })
}

/// The app that opens would cover it.
fn is_about_the_front(rest: &[Word]) -> bool {
    let is_there = |(at, word): (usize, &Word)| {
        let next = rest.get(at + 1).filter(|_| word.ends == Ends::Nothing);
        let is_next = |one_of| next.is_some_and(|next| is(next, one_of));
        let is_after = |one_of| at > 0 && is(&rest[at - 1], one_of);
        let begins_a_sentence = next.is_some_and(|next| next.bare.starts_with(char::is_uppercase));
        begins(&rest[at..], &WHAT_THERE_IS).is_some() && begins(&rest[at..], &TO_DO).is_none()
            || is(word, THIS) && !is_next(OF_TIME)
            || is(word, "aqui|here") && !is_after(NEAR)
            || is(word, "that") && !is_next(TELLS_THAT) && !begins_a_sentence
            || is(word, "pantalla|screen") && !is_next(OF)
            || is(word, THINGS) && is_after(THE) && !is_next(OF)
    };
    has(rest, &IN_FRONT) || rest.iter().enumerate().any(is_there)
}
