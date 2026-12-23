//! What a longer request begins with: "abre Safari" of "abre Safari y busca
//! vuelos a Roma". That can run while a model still reads all of it.
//!
//! Only to open an app, or to go somewhere: twice is the same as once. The rest
//! must not take it back, put it off, or be about what is in front until then. An
//! app that opens too early is much worse than one that waits for the model, as
//! all does here that is not known, and all that could also be about whether or
//! when to open it.

use crate::Intent;
use crate::phrase::{Situation, recognize};
use crate::said::{Ends, Word, begins, has, is, is_whole, parts, words};
use crate::words::as_order;

const AND: &str = "y|e|and|then";
/// Before the verb of the next step, or alone: "y luego ahí", "y, eh,", ", please".
const THEN: &str = "y|e|and|then|luego|despues|entonces|ahora|now|ahi|alli|there|tambien|also|just|please|porfa|por|\
                    favor|eh|em|mmm|um|uh|er|erm|like|pues";

/// Verbs of a next step.
const VERBS: [(Kind, &str); 9] = [
    (
        Kind::Tells,
        "di|decir|cuenta|apunta|anota|escribe|teclea|pregunta|contesta|responde|comenta|avisa|mira|comprueba|revisa",
    ),
    (
        Kind::Tells,
        "tell|ask|let|note|jot|write|type|enter|text|message|reply|answer|check|see|work",
    ),
    (Kind::Reminds, "recuerda|remind"),
    (
        Kind::Does,
        "busca|encuentra|crea|haz|anade|agrega|redacta|abre|lee|ensena|muestra|da|saca|calcula|suma|multiplica|divide|\
         convierte|programa|agenda|reserva|compra|pide|elige|escoge|compara|dibuja|disena",
    ),
    (
        Kind::Does,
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
    /// "Dile a Ana que…".
    Tells,
    /// At a time of its own.
    Reminds,
    Does,
    /// It may be about what is in front until then: "manda el documento". Not
    /// so with one of these words, for something new.
    Moves(&'static str),
}

/// These have a time of their own, too: "pon una alarma a las siete".
const ALARMS: &str = "alarma|despertador|alarm";
/// So have these when they are new: "crea un evento a las cinco", and not "entra
/// en la reunión a las cinco".
const TIMED: &str = "temporizador|recordatorio|reunion|cita|evento|timer|reminder|meeting|appointment|event|call";
const NEW: &str = "un|una|otro|otra|nuevo|nueva|a|an|another|new";

const CONDITIONS: [&str; 12] = [
    "cuando|si|hasta|mientras|antes|luego|despues|salvo|excepto|suponiendo|when|whenever|if|until|till|unless|while|\
     before|after|later|except|provided|assuming",
    "mas tarde",
    "en cuanto|caso",
    "in case",
    "una vez",
    "siempre que",
    "a no ser",
    "a menos|partir",
    "as soon|long as",
    "al acabar|terminar|salir|llegar|volver",
    "only|just then",
    "solo entonces",
];
const NOT: &str = "no|not|don't|dont|never|nunca|ni|nor|tampoco";
/// In front, or in what is not open yet.
const THERE: &str = "ahi|alli|there";
const TIMES: [&str; 8] = [
    "manana|tomorrow|tonight|cada|every",
    "esta|este|this noche|tarde|manana|finde|semana|afternoon|evening|morning|week|weekend",
    "por la manana|tarde|noche",
    "in the morning|afternoon|evening",
    "at night|dawn|dusk|lunchtime|bedtime",
    "a mediodia|medianoche",
    "el|este|on|this|next lunes|martes|miercoles|jueves|viernes|sabado|domingo|monday|tuesday|wednesday|thursday|friday|\
     saturday|sunday",
    "la|el semana|mes|ano que viene",
];
const HOURS: &str = "una|dos|tres|cuatro|cinco|seis|siete|ocho|nueve|diez|once|doce|mediodia|medianoche|one|two|three|four|\
                     five|six|seven|eight|nine|ten|eleven|twelve|half|quarter|noon|midnight";
/// "Vuelos para mañana", "the mail from Monday": a time of the thing.
const OF_IT: &str = "de|del|para|desde|of|for|from|since";
/// "En cinco minutos", "in half an hour".
const PUTS_OFF: &str = "en|dentro|in";
const SPANS: &str = "segundo|segundos|minuto|minutos|min|mins|hora|horas|rato|ratito|momento|momentito|dias|semanas|second|\
                     seconds|minute|minutes|hour|hours|while|moment|bit|sec|secs|days|weeks";

/// Here begins what they want to know: "busca cómo", "find out where".
const ASKED: &str = "qué|quién|quienes|cuál|cuales|cuándo|cuánto|cuánta|cuántos|cuántas|dónde|cómo|what|who|whose|which|\
                     where|how|why|whether";
/// Between the verb and that: "find out which", "search for how".
const TO_LOOK_UP: [&str; 1] = ["out|up|for|on|me"];
/// A clause about the thing can put it off, too: "the standup which I hear has
/// been pushed to three".
const CLAUSE: &str = "que|that|which|who|whose|where|donde";
/// And here what somebody is told: "dile que", "an email saying".
const SAID: &str = "que|diciendo|that|saying";
const OF_US: &str = "i|i'm|i'll|i've|i'd|we|we're|we'll|we've";
const IF: &str = "si|if|cuando|when";
/// After these it is no condition: "mira si", "tell me when".
const WHETHER: [&str; 6] = [
    "dime|avisame|mira|mirame|comprueba|revisa|pregunta|preguntale|check|see|ask",
    "mira a ver",
    "tell me",
    "let me know",
    "find|work out",
    "look up",
];

/// They want something else, or something else before it, or not to open it.
const TAKES_BACK: [&str; 22] = [
    "pero|but|aunque|although|though|instead|rather|perdon|perdona|sorry|digo|espera|wait|actually|nada|olvida|olvidalo|\
     olvidate|dejalo|cancela|cancelalo|cancel|corrijo|rectifico|correction|nvm|nevermind|kidding|joking|jk|broma|\
     otherwise|usa|utiliza|use",
    "quiero|queria decir",
    "en vez|lugar",
    "i mean|meant",
    "never mind",
    "scratch|scrap|forget|strike|skip that|it|this",
    "make that",
    "second|other|better thought|thoughts",
    "thinking about|of it",
    "come to think",
    "now i think",
    "pensandolo",
    "lo pienso",
    "hold|hang on",
    "changed my mind",
    "change of plan|plans|heart|mind",
    "cambio|cambie|cambiado de idea|opinion|planes|plan",
    "si|if no|not",
    "de hecho",
    "en realidad",
    "no|not|todavia|aun|ahora no|not|antes|hasta|before|until|yet|now|ahora|need|hace|open|opening|abras|abrir|abrirlo|\
     abrirla|don't|dont",
    "sin|without tener|que|abrir|abrirlo|abrirla|abrirlos|abrirlas|having|actually|even|ever|really|opening|launching|\
     starting|it",
];
/// "O mejor", "or just", "or can you", and not "o algo así".
const OR_ELSE: &str = "no|not|just|maybe|perhaps|can|could|you|i|we|if|better|even|instead|else|let|leave|mejor|puedes|\
                       podrias|si|bien|solo|simplemente|directamente|casi|igual|quiza|quizas|sea";
/// "Mejor en Chrome", and not "el mejor hotel".
const BETTER: &str = "mejor|better";
const BEFORE: &str = "primero|first";

/// What is in front, or is marked there.
const IN_FRONT: [&str; 6] = [
    "esto|eso|aquello|these|those|actual|current|shown|seleccion|seleccionado|seleccionada|seleccionados|\
     seleccionadas|selection|selected|abierto|abierta|abiertos|abiertas",
    "have|had|got open",
    "que estoy|estaba|sale|aparece",
    "estoy|estaba leyendo|viendo|mirando|escribiendo|editando",
    "i'm|am|was reading|watching|writing|editing|looking|seeing",
    "page|tab|site|website|article|document|file|folder|chat|channel i'm on|in",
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
const THINGS: &str = "texto|parrafo|frase|direccion|codigo|numero|mensaje|foto|captura|error|tabla|documento|archivo|\
                      archivos|fichero|articulo|imagen|enlace|url|pagina|pestana|pestanas|ventana|ventanas|text|\
                      paragraph|sentence|address|code|number|message|photo|screenshot|table|document|file|files|\
                      article|image|picture|link|page|tab|tabs|window|windows";
const THE: &str = "el|la|los|las|the";
const OF: &str = "de|del|que|sobre|para|con|web|llamado|llamada|of|from|about|for|that|with|called|named";
/// After "that" they begin a sentence: "write that the rent is due".
const TELLS_THAT: &str = "i|i'm|i'll|i've|i'd|we|we're|we'll|we've|you|you're|he|he's|she|she's|they|they're|it|it's|the|a|an|\
                          my|our|your|his|her|there|there's|nobody|everybody|everything";

/// The app that can open at once, or the tab that can come to the front, for a
/// request that a model has to read. Whether there is one of that name, only the
/// Mac knows.
pub fn first_step(text: &str, situation: &Situation) -> Option<Intent> {
    let words = words(text);
    let opens = |at: usize| {
        let first = text[..words[at].at].trim_end_matches(|c: char| !c.is_alphanumeric());
        match recognize(first, situation)? {
            goes @ (Intent::Open(_) | Intent::Tab(_)) => Some((at, goes)),
            _ => None,
        }
    };
    let next = (1..words.len()).filter(|&at| is_next(&words, at) && Step::read(&words[at..]).is_some());
    let (at, step) = next.filter_map(opens).next()?;
    stands(&words[at..]).then_some(step)
}

/// Something new can begin there.
fn is_next(words: &[Word], at: usize) -> bool {
    at == 0 || words[at - 1].ends != Ends::Nothing || is(&words[at], AND)
}

/// Whether the step before these words is right whatever they come to.
fn stands(rest: &[Word]) -> bool {
    let is_step = |at: usize| Step::read(&rest[at..]).is_some();
    let begins: Vec<usize> = (0..rest.len()).filter(|&at| is_next(rest, at) && is_step(at)).collect();
    let ends = begins.iter().skip(1).copied().chain([rest.len()]);
    let mut steps = begins
        .iter()
        .zip(ends)
        .filter_map(|(&at, end)| Step::read(&rest[at..end]));
    let is_first_now = steps.next().is_some_and(|step| !step.is_about_it && step.is_for_now());
    let is_more_now = |step: Step| !(step.is_about_it && matches!(step.kind, Kind::Moves(_))) && step.is_for_now();
    // "…, on second thought", "…, not before four", "…, just kidding".
    let mut part_at = 0;
    let is_known = parts(rest).into_iter().all(|part| {
        let at = part_at;
        part_at += part.len();
        is_step(at) || part.iter().all(|word| is(word, THEN))
    });
    is_first_now && steps.all(is_more_now) && is_known && !takes_back(rest) && !is_about_the_front(rest)
}

/// One thing to do, up to the next one.
struct Step<'w, 'a> {
    kind: Kind,
    /// "Pégalo", "find it": what that is was said before, or is in front.
    is_about_it: bool,
    /// From the verb on, and how many words the verb takes.
    words: &'w [Word<'a>],
    taken: usize,
}

impl<'w, 'a> Step<'w, 'a> {
    /// "Y luego búscame…", "and then find…". `None`: no verb that is known here.
    fn read(words: &'w [Word<'a>]) -> Option<Step<'w, 'a>> {
        let words = &words[words.iter().position(|word| !is(word, THEN))?..];
        let keys: Vec<&str> = words.iter().take(2).map(|word| word.key.as_str()).collect();
        let (verb, taken) = as_order(&keys);
        let (kind, is_with_it) = kind_of(verb)?;
        let is_about_it = is_with_it || words.get(taken).is_some_and(|word| is(word, "it|them"));
        Some(Step {
            kind,
            is_about_it,
            words,
            taken,
        })
    }

    /// A time, a condition or a "no" may be about whether and when to do it. In
    /// what somebody is told or asked, a time and a "no" are not.
    fn is_for_now(&self) -> bool {
        let (order, said) = self.words.split_at(self.said_from());
        let about = &order[self.taken.min(order.len())..];
        // "Que si llueve no vamos": all of it is said.
        let begins_with = 1 + usize::from(said.get(1).is_some_and(|word| is(word, IF)));
        // "A las once" is at eleven.
        let is_free = |words: &[Word]| !has(words, &CONDITIONS) && !has_but_after("las", words, "once");
        // "Lo que tengo para hoy" is the thing itself.
        !(self.kind == Kind::Does && has_but_after("lo", about, CLAUSE))
            && self.is_about_something_new(about)
            && is_free(about)
            && is_free(said.get(begins_with..).unwrap_or_default())
            && !has(about, &[NOT, THERE])
            && (self.kind == Kind::Reminds || is_timed(about) || !is_at_a_time(about) && !is_put_off(about))
    }

    fn is_about_something_new(&self, about: &[Word]) -> bool {
        let Kind::Moves(new) = self.kind else { return true };
        let mut articles = about.iter().filter(|word| is(word, new) || is(word, THE));
        articles.next().is_some_and(|word| is(word, new))
    }

    /// Where that begins which they want to know, or which somebody is told.
    fn said_from(&self) -> usize {
        /// "Ask the team in Leeds if…".
        const NEAR_ENOUGH: usize = 6;
        let asks = |at: usize| at < NEAR_ENOUGH && is(&self.words[0], "pregunta|preguntale|ask");
        let is_if = |at: usize| is(&self.words[at], IF) && (is_whole(&self.words[..at], &WHETHER) || asks(at));
        let is_said = |at: usize| {
            let (word, before) = (&self.words[at], &self.words[self.taken..at]);
            match self.kind {
                Kind::Does => is(word, ASKED) && (before.is_empty() || is_whole(before, &TO_LOOK_UP)),
                Kind::Tells => is(word, ASKED) || is(word, SAID) || is(word, OF_US),
                Kind::Reminds | Kind::Moves(_) => is(word, ASKED) || is(word, SAID),
            }
        };
        (self.taken..self.words.len())
            .find(|&at| is_if(at) || is_said(at))
            .unwrap_or(self.words.len())
    }
}

/// One of these words, where the one before it is another than `before`.
fn has_but_after(before: &str, words: &[Word], one_of: &str) -> bool {
    let is_after = |at: usize| at > 0 && is(&words[at - 1], before);
    (0..words.len()).any(|at| is(&words[at], one_of) && !is_after(at))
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

fn is_timed(words: &[Word]) -> bool {
    let is_new = |at: usize| at == 0 || is(&words[at - 1], NEW);
    let is_one = |(at, word): (usize, &Word)| is(word, ALARMS) || is(word, TIMED) && is_new(at);
    words.iter().enumerate().any(is_one)
}

fn is_at_a_time(words: &[Word]) -> bool {
    let is_before = |at: usize, by: usize, one_of: &str| at >= by && is(&words[at - by], one_of);
    let is_an_hour = |word: &Word| is(word, HOURS) || word.key.starts_with(|c: char| c.is_ascii_digit());
    words.iter().enumerate().any(|(at, word)| {
        let is_at_it = is_before(at, 1, "at|al") || is_before(at, 1, "la|las") && is_before(at, 2, "a|para|sobre");
        is_an_hour(word) && is_at_it || begins(&words[at..], &TIMES).is_some() && !is_before(at, 1, OF_IT)
    })
}

fn is_put_off(words: &[Word]) -> bool {
    /// "In the next half an hour".
    const FAR: usize = 5;
    let is_a_span = |from: usize| words[from..].iter().take(FAR).any(|word| is(word, SPANS));
    (0..words.len()).any(|at| is(&words[at], PUTS_OFF) && is_a_span(at))
}

/// "…, no, mejor abre Chrome", "… but first save it", "… or just add it".
fn takes_back(rest: &[Word]) -> bool {
    let is_after = |at: usize, one_of: &str| at > 0 && is(&rest[at - 1], one_of);
    let is_set_apart = |at: usize| at > 0 && (rest[at - 1].ends != Ends::Nothing || is_after(at, AND));
    let is_later = |word: &Word| is(word, "luego|despues") && word.ends != Ends::Nothing;
    has(rest, &TAKES_BACK)
        || is_later(&rest[0])
        || rest.iter().enumerate().any(|(at, word)| {
            is(word, BETTER) && !is_after(at, "el|la|los|las|lo|un|una|the|a|any")
                || is(word, BEFORE) && is_set_apart(at)
                // "Busca vuelos no abre Chrome": nobody says no to an order so.
                || is_after(at, "no|o|or") && kind_of(&word.key).is_some()
                || is_after(at, "o|or") && is(word, OR_ELSE)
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
