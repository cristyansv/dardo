//! What tells a text from what to write about, where and for whom. The words
//! are of both languages: people mix them.

use super::said::{Ends, Word, parts};
use crate::pattern::fits;

/// People begin a message with one.
const GREETS: &str = "hola|holi|buenas|buenos|buen|hey|ey|hello|hi|dear|querido|querida|estimado|estimada|estimados|\
                      gracias|muchas|muchisimas|mil|vale|ok|okay|okey|sí|yes|yeah|yep|nope|sure|perfecto|perfecta|\
                      genial|estupendo|guay|great|perfect|nice|cool|awesome|perdona|perdon|disculpa|enhorabuena|\
                      felicidades|feliz|felices|congrats|congratulations|happy|welcome|bienvenido|bienvenida|good|bye|\
                      adios|venga|bueno|tranquilo|tranquila|encantado|encantada|recibido|entendido";
/// After only one of these, thanks are for the agent.
const HELLO: &str = "hola|holi|buenas|hey|ey|hello|hi";
/// A sentence goes on after one: about oneself, to another, or about how
/// something is.
const TELLS: [&str; 4] = [
    "yo|me|te|nos|os|le|les|se|no|es|está|hay|era|son|fue|estan",
    "sé|llego|llegamos|voy|vamos|vas|vengo|venimos|vienes|estoy|estamos|estas|estaba|estare|estaremos|soy|somos|eres|\
     tengo|tenemos|tienes|tenia|quiero|queremos|quieres|queria|necesito|necesitamos|necesitas|creo|creemos|crees|\
     pienso|espero|esperamos|puedo|podemos|puedes|podrias|podriamos|podria|acabo|acabamos|he|hemos|has|salgo|salimos|\
     llevo|llevamos|veo|vemos|mando|envio|paso|quedo|quedamos|confirmo|confirmamos|acepto|prefiero|propongo|adjunto|\
     escribo|llamo|hago|hacemos|haces|hare|haremos|ire|iremos|llegare|llegaremos|hablamos|seguimos|sigo|sabes|\
     sabemos|entiendo|siento|lamento|recuerdo|deberiamos|deberias|deberia|gustaria|busco|trabajo|pregunto|digo",
    "i|i'm|i'll|i've|i'd|we|we're|we'll|we've|you|you're|you'll|he's|she|she's|they|they're|it's|it'll|that's|there's|\
     here's|what's|let's|don't|can't|won't|didn't|doesn't|isn't|thanks|thank|sorry|see|have|take|let|please|got|\
     looking|coming|going|running|almost|just|maybe|not|hope|wish|sounds|looks|works|lgtm|btw|fyi",
    ASKS_OTHERS,
];
/// What people ask of each other, and of another agent. With an ending such
/// as "y envíalo" it is one more thing to do.
const ASKS_OTHERS: &str = "mira|revisa|arregla|anade|haz|quita|cambia|corre|ejecuta|prueba|borra|crea|abre|cierra|busca|\
                           explica|resume|traduce|comprueba|actualiza|implementa|despliega|instala|sube|baja|usa|\
                           sigue|continua|espera|recuerda|deja|prepara|dime|dame|mandame|enviame|pasame|llamame|\
                           avisame|cuentame|explicame|confirmame|hazme|dejame|hazlo|ven";
/// Only after "escribe": "type check" is a noun.
const ASKS_OTHERS_IN_ENGLISH: &str = "fix|check|run|update|explain|show|create|remove|make|call|tell|send|give|be";
/// "Can you…", "is it…".
const ASKING: &str = "can|could|would|will|do|did|does|are|is|was|have|has|should|shall";
const ASKED: &str = "you|we|i|it|he|she|they|the|this|that|there|your|my|anyone|somebody";
/// What takes more than one word to tell.
const SAYS: [&str; 15] = [
    "de acuerdo|nada",
    "por supuesto",
    "en camino|ello",
    "sin problema|problemas",
    "hasta luego|manana|pronto|ahora",
    "lo siento|tengo|tenemos|miro|miramos|vemos|veo|hablamos|dejamos|hago|hacemos|mando|envio|reviso|confirmo|hare|sé",
    "qué tal|bien|guay|pena|va|bueno|fuerte|lastima|alegria|ganas",
    "claro que sí|no",
    "todo bien|listo|perfecto|correcto|claro",
    "un momento|segundo|minuto|abrazo|beso",
    "on my way",
    "on it",
    "of course",
    "all good|set|right",
    "it looks|works|is|was|seems|needs|does|doesn't|isn't|should|will|can|has",
];
/// Before a sentence: "mañana no puedo", "pues no lo sé".
const WHEN: [&str; 3] = [
    "manana|hoy|ahora|luego|despues|ayer|anoche|ya|tambien|tampoco|aun|todavia|entonces|pues|pero|ademas|igual|quiza|\
     quizas|seguro|siempre|nunca|casi|tomorrow|today|now|later|yesterday|so|but",
    "esta tarde|noche|manana|semana",
    "el|este lunes|martes|miercoles|jueves|viernes|sabado|domingo|finde",
];
/// What names a thing begins with, and the verbs that say something of it:
/// "la reunión es a las diez".
const THINGS: [(&str, &str); 2] = [
    (
        "el|la|los|las|un|una|unos|unas|mi|mis|tu|tus|su|sus|nuestro|nuestra|nuestros|nuestras|este|esta|estos|estas|\
         ese|esa|esos|esas|aquel|aquella|esto|eso|aquello|algo|todo|toda|todos|todas|otro|otra|otros|otras|cada",
        "es|son|está|estan|fue|fueron|va|van|hay|tiene|tienen|sale|salen|llega|llegan|empieza|empiezan|termina|\
         funciona|funcionan|falta|faltan|queda|quedan|parece|viene|vienen|puede|pueden|debe|necesita|necesitan|quiere|\
         quieren|ha|han|sigue|siguen|tengo|tenemos|puedo|podemos|quiero|voy|vamos|estoy|estamos|llego|creo|necesito",
    ),
    (
        "the|an|my|your|his|her|our|their|this|that|these|those|some|every|all|another|each|something|everything",
        "is|are|was|were|has|have|will|would|can|can't|won't|isn't|aren't|doesn't|didn't|should|must|needs|works|looks",
    ),
];
/// It may follow "esto" at once. After "el" the same word is a noun.
const IS: &str = "es|son|está|estan|is|are|was|were|has|have|will|can|can't|isn't|aren't|won't";
/// Says which thing: "el precio que está arriba".
const WHICH: &str = "que|quien|donde|cuando|como|si|cuyo|cuya|that|which|who|where|when|how|what|if|whose";
/// With a question mark they begin a text, and else they say what to write.
const QUESTIONS: &str =
    "qué|cómo|cuándo|dónde|quién|cuál|cuánto|cuánta|cuántos|cuántas|what|how|when|where|who|why|which";
/// The first word of what is to be written.
const TO_BE_WRITTEN: [&str; 5] = [
    // To whom, about what, where, how and when.
    "a|al|para|por|con|sin|de|del|en|sobre|desde|hasta|segun|entre|to|for|with|without|about|in|into|on|onto|at|from|\
     as|of|like|by|back|down|up|out|over|again|away",
    "que|como|cuando|donde|quien|cual|si|porque|mientras|if|because|while",
    "y|e|o|ni|and|or|then",
    "aqui|ahi|alli|arriba|abajo|debajo|encima|dentro|here|there|below|above",
    // How well and how much, and what stands for something else.
    "bien|mal|mejor|peor|claro|rapido|despacio|lento|deprisa|fatal|regular|mucho|poco|bastante|demasiado|menos|mas|\
     muy|tan|asi|solo|nada|cualquier|cualquiera|lo|bonito|pronto|tú|él|ella|usted|it|them|him|us|more|less|better|\
     faster|slower|quickly|well|shorter|longer|anything|nothing|whatever|new|diciendo|diciendole|saying",
];
/// What people write: "un correo", "tres ideas", "tests para el login".
const WRITINGS: [&str; 4] = [
    "correo|correos|email|emails|e-mail|mail|mails|mensaje|mensajes|sms|whatsapp|nota|notas|carta|cartas|texto|textos|\
     parrafo|parrafos|frase|frases|palabra|palabras|letra|letras|linea|lineas|titulo|titulos|titular|titulares|asunto|\
     respuesta|respuestas|comentario|comentarios|descripcion|descripciones|resumen|resumenes|informe|informes|articulo|\
     articulos|entrada|entradas|post|posts|tuit|tuits|tweet|tweets|hilo|hilos|poema|poemas|poesia|cancion|canciones|\
     cuento|cuentos|historia|historias|novela|novelas|libro|libros|guion|guiones|ensayo|ensayos|discurso|columna|\
     columnas|resena|resenas",
    "codigo|funcion|funciones|clase|clases|test|tests|script|scripts|documentacion|documento|documentos|docs|\
     instrucciones|pregunta|preguntas|idea|ideas|ejemplo|ejemplos|lista|listas|plan|planes|propuesta|propuestas|\
     contrato|contratos|requisitos|objetivos|conclusiones|curriculum|biografia|bio|copy|anuncio|anuncios|eslogan|\
     prompt|prompts|consulta|consultas|formula|formulas|receta|recetas|felicitacion|invitacion|saludo|saludos|\
     despedida|firma|cosa|cosas|tonterias|chorradas",
    "nombre|nombres|apellido|apellidos|direccion|direcciones|telefono|telefonos|numero|numeros|fecha|fechas|\
     contrasena|contrasenas|usuario|edad|dato|datos",
    "message|messages|note|notes|letter|letters|text|texts|paragraph|paragraphs|sentence|sentences|word|words|line|\
     lines|title|titles|headline|headlines|subject|reply|replies|answer|answers|response|responses|comment|comments|\
     description|descriptions|summary|summaries|report|reports|article|articles|thread|threads|poem|poems|poetry|song|\
     songs|story|stories|novel|novels|book|books|essay|essays|speech|code|function|functions|documentation|\
     instructions|question|questions|example|examples|list|lists|proposal|proposals|contract|ad|ads|slogan|query|\
     recipe|recipes|invitation|greeting|signature|thing|things|stuff|name|names|surname|address|addresses|phone|number|\
     numbers|date|dates|password|passwords|username|data",
];
/// Where a text goes, who gets it, and in which language.
const PLACES: [&str; 3] = [
    "chat|chats|canal|canales|grupo|grupos|equipo|jefe|jefa|cliente|gente|conversacion|campo|campos|buscador|busqueda|\
     barra|terminal|consola|formulario|casilla|celda|pagina|pestana|ventana|cuerpo|archivo|fichero|pantalla|editor|\
     caja|cuadro|recuadro|principio|final|inicio|medio|cabecera|pie|tarjeta|hoja|tabla|calendario|agenda|todos|todas|\
     ella|ellos|ellas|él",
    "channel|channels|group|team|boss|client|everyone|everybody|conversation|field|fields|box|bar|search|console|form|\
     cell|page|tab|window|body|file|screen|beginning|end|top|bottom|header|footer|card|sheet|table|calendar|him|her|\
     them",
    "ingles|espanol|castellano|frances|aleman|italiano|portugues|catalan|gallego|euskera|chino|japones|coreano|arabe|\
     ruso|english|spanish|french|german|italian|portuguese|catalan|chinese|japanese|korean|arabic|russian",
];
const TO_OR_IN: &str = "a|al|en|para|como|dentro|to|in|into|on|onto|at|for|as|inside";
/// Between those and the place: "en la primera página", "to the whole team".
const OF_A_PLACE: &str = "a|an|el|la|los|las|un|una|este|esta|ese|esa|the|this|that|del|de|primer|primera|ultimo|ultima|\
                          mismo|misma|otro|otra|nuevo|nueva|whole|first|last|same|other|new|todo|toda";
/// "A mi hermana", "for my boss".
const OF_SOMEBODY: &str = "mi|mis|tu|tus|su|sus|my|your|his|her|our|their";
/// Without a verb before it, it says where the text goes or what it is about:
/// "Madrid en ciudad", "hola para Marta".
const BELONGS: &str = "en|para|sobre|acerca|in|into|on|onto|about|for";
/// The same, unless a new part begins with it: "que te mejores".
const JOINS: &str = "que|como|cuando|si|donde|when|if|where|how";
/// How it should be.
const STYLE: &str = "formal|informal|tono|tone|mayuscula|mayusculas|minuscula|minusculas|negrita|cursiva|bold|italic|\
                     italics|caps|uppercase|lowercase|diciendo|diciendole|diciendoles|saying|telling";
/// The last words of the order, and not of the text.
const LAST: [&str; 4] = [
    "aqui|ahi|arriba|abajo|debajo|encima|here|below|above|again",
    "otra vez",
    "de nuevo",
    "veces|times",
];
/// A mark or a letter by its name.
const SPELLED: [&str; 6] = [
    "coma|punto|arroba|guion|interrogacion|exclamacion|comillas|parentesis|asterisco|almohadilla|emoji|emojis|\
     emoticono|tilde|tildes|acento|barra|zeta|hache|uve|comma|period|hyphen|underscore|slash|newline|apostrophe",
    "question|exclamation mark",
    "new line|paragraph",
    "salto de",
    "nueva linea",
    "at sign",
];
/// They think aloud.
const HESITATES: &str = "eh|ehm|em|mmm|mm|hmm|um|uh|uhm|erm";
/// Between two marks: "el lunes, no, el martes".
const CORRECTS: [&str; 4] = [
    "no",
    "perdon|perdona|digo|espera|sorry|wait",
    "bueno no",
    "no espera|perdon|mejor|wait|sorry",
];
/// Whatever follows.
const TAKES_BACK: [&str; 4] = ["mejor dicho", "quiero decir", "borra|olvida|tacha eso", "i mean|meant"];
const TAKES_BACK_IN_ENGLISH: [&str; 2] = ["scratch that", "never mind"];
/// Before "digo" it is no correction: "luego te digo".
const BEFORE_DIGO: &str = "te|le|les|os|lo|la|se|no|ya|que|me|yo";
/// What the agent does after the text.
const DOES_NEXT: [&str; 3] = [
    "abre|cierra|pulsa|presiona|aprieta|dale|guarda|guardalo|selecciona|copia|copialo|pega|pegalo|envia|envialo|\
     enviaselo|manda|mandalo|mandaselo|publica|publicalo|escribe|escribeme|teclea|dicta|cierralo|cierrala|abrelo|\
     traducelo|corrigelo|borralo|ponlo|ponle|ponme|hazlo",
    "open|close|press|hit|click|tap|save|send|copy|paste|select|scroll|submit|post|publish|write|type|translate",
    "haz|hazme clic|click|scroll|captura",
];
/// The same, unless the text asks somebody for things anyway: "arregla el bug
/// y haz commit".
const MAY_DO_NEXT: &str = "di|dime|dile|diles|avisame|avisa|pon|haz|busca|buscalo|borra|anade|adjunta|llama|leeme|leelo|\
                           lee|contesta|responde|sube|baja|cambia|cambialo|ve|vete|vuelve|marca|acepta|comparte|\
                           compartelo|imprime|quita|firma|espera|go|search|delete|add|attach|reply|call|tell|read|wait|\
                           turn|play|put|move|switch|make|share|fix";
const AND: &str = "y|e|and|luego|despues|then|o";
const NOT_SENT: [&str; 4] = [
    "sin enviar|enviarlo|mandar|mandarlo",
    "no [lo|la] envies|mandes",
    "don't|not send",
    "without sending",
];
/// Nobody ends with one.
const GOES_ON: &str = "y|e|o|ni|que|de|del|a|al|en|con|para|por|el|la|los|las|un|una|mi|tu|su|te|nos|os|le|les|se|pero|\
                       porque|como|cuando|si|and|or|but|the|an|to|of|with|for|my|your|because|if";
/// Said to the agent, or written to somebody?
const COURTESIES: [&str; 2] = ["por favor", "porfa|please"];

fn is(word: &Word, one_of: &str) -> bool {
    one_of.split('|').any(|one| one == word.key)
}

fn is_any(word: &Word, lists: &[&str]) -> bool {
    lists.iter().any(|one_of| is(word, one_of))
}

/// How many of the first words are one of these ways to say it.
fn begins(words: &[Word], ways: &[&str]) -> Option<usize> {
    const LONGEST: usize = 3;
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

/// Whether these words are the text. `is_unsure`: only when people say them to
/// each other. `asks`: they were asked for with a question. `mark`: between
/// the verb and them.
pub fn is_a_text(words: &[Word], is_unsure: bool, asks: bool, mark: Option<char>) -> bool {
    let parts = parts(words);
    // "Type 🙂": nothing in it says anything else.
    let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
        return !is_unsure;
    };
    let is_likely = is_a_message(words, is_unsure).unwrap_or(!is_unsure && !hides_an_a(&words[0], mark));
    let is_aimed = is_aimed(first, true) || parts.len() > 1 && is_aimed(last, false) || ends_with(last, &LAST);
    is_likely && !is_aimed && !is_unclear(words, &parts, asks) && !does_more(words, mark)
}

/// Whether somebody tells something, and asks nobody for anything.
pub fn is_told(words: &[Word]) -> bool {
    is_a_message(words, false) == Some(true) && !is(&words[0], ASKS_OTHERS)
}

/// Whether it begins as people do when they write to each other, or as what is
/// to be written. `None`: as neither, like a name or a search.
fn is_a_message(words: &[Word], is_unsure: bool) -> Option<bool> {
    let first = words.first()?;
    let next = words.get(1).filter(|_| first.ends == Ends::Nothing);
    if first.opens || begins(words, &SAYS).is_some() {
        return Some(true);
    }
    if is(first, QUESTIONS) {
        let end = words.iter().find(|word| word.ends == Ends::Sentence);
        return Some(end.is_some_and(|word| word.asks));
    }
    if let Some(count) = begins(words, &WHEN) {
        return Some(words.get(count).is_some_and(|word| is_any(word, &TELLS)));
    }
    if let Some((_, verbs)) = THINGS.iter().find(|(things, _)| is(first, things)) {
        return Some(says_how_it_is(parts(words)[0], verbs));
    }
    let tells = is_any(first, &TELLS)
        || !is_unsure && is(first, ASKS_OTHERS_IN_ENGLISH)
        || is(first, ASKING) && next.is_some_and(|next| is(next, ASKED));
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
    is_any(first, &TO_BE_WRITTEN).then_some(false)
}

/// "La reunión es a las diez", and neither "la hora de la reunión" nor "la
/// hora que está arriba".
fn says_how_it_is(part: &[Word], verbs: &str) -> bool {
    let is_verb = |(at, word): (usize, &Word)| is(word, verbs) && (at > 1 || is(word, IS));
    let says = part
        .iter()
        .enumerate()
        .skip(1)
        .find(|&(at, word)| is_verb((at, word)) || is(word, WHICH));
    let is_writing = part.get(1).is_some_and(|word| is_any(word, &WRITINGS));
    !is_writing && says.is_some_and(|(_, word)| !is(word, WHICH))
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
    let told = begins(part, &SAYS).unwrap_or(0);
    let mut has_verb = false;
    for (at, word) in part.iter().enumerate() {
        let belongs = is(word, BELONGS) || is_first && is(word, JOINS);
        let is_loose = !has_verb && belongs && (at == 0) != is_first && at >= told;
        let is_there = is(word, TO_OR_IN) && names_a_place(&part[at + 1..], is(&part[0], GREETS));
        let is_theirs = is(word, "a|para|to|for") && part.get(at + 1).is_some_and(|word| is(word, OF_SOMEBODY));
        if is(word, STYLE) || is_loose || is_there || is_theirs {
            return true;
        }
        has_verb |= is_any(word, &TELLS) || THINGS.iter().any(|(_, verbs)| is(word, verbs));
    }
    false
}

/// `greets`: "hola a todos" says hello to all of them.
fn names_a_place(rest: &[Word], greets: bool) -> bool {
    let Some(place) = rest.iter().take(3).find(|word| !is(word, OF_A_PLACE)) else {
        return false;
    };
    let is_name = place.bare.starts_with(char::is_uppercase) && !place.key.starts_with("i'") && place.key != "i";
    let is_place = is_any(place, &PLACES) || is_any(place, &WRITINGS);
    (is_name || is_place) && !(greets && is(place, "todos|todas|everyone|everybody"))
}

/// They think aloud, change their mind, spell, go on, or talk to the agent.
fn is_unclear(words: &[Word], parts: &[&[Word]], asks: bool) -> bool {
    let last = parts[parts.len() - 1];
    let later = &parts[1..];
    let corrects = |part: &&[Word]| is_whole(part, &CORRECTS) && !part[part.len() - 1].asks;
    let takes_back =
        |part: &&[Word]| begins(part, &TAKES_BACK).is_some() || begins(part, &TAKES_BACK_IN_ENGLISH).is_some();
    let is_digo = |pair: &[Word]| is(&pair[1], "digo") && !is(&pair[0], BEFORE_DIGO);
    let end = &words[words.len() - 1];
    let to_the_agent = !later.is_empty() && is_whole(last, &["vale|ok|okay"]) && end.asks
        || later.len() == 1 && is(&words[0], HELLO) && is_whole(last, &["gracias|thanks", "muchas gracias"]);
    has(words, &SPELLED)
        || words
            .iter()
            .any(|word| is(word, HESITATES) || asks && is(word, QUESTIONS))
        || later.iter().rev().skip(1).any(corrects)
        || later.iter().any(takes_back)
        || words.windows(2).any(is_digo)
        || ends_with(last, &COURTESIES)
        || to_the_agent
        || is(end, GOES_ON) && !end.asks
}

/// More follows than the text: "… y abre Slack", "… pero no lo envíes".
fn does_more(words: &[Word], mark: Option<char>) -> bool {
    let asks_others = is(&words[0], ASKS_OTHERS) || is(&words[0], ASKS_OTHERS_IN_ENGLISH);
    let is_set_apart = mark.is_some_and(|mark| mark != ':');
    (0..words.len()).any(|at| {
        let is_next = match at {
            0 => is_set_apart,
            _ => words[at - 1].ends != Ends::Nothing || is(&words[at - 1], AND),
        };
        let does = begins(&words[at..], &DOES_NEXT).is_some() || !asks_others && is(&words[at], MAY_DO_NEXT);
        is_next && does
    }) || is(
        &words[0],
        "envia|envialo|enviaselo|manda|mandalo|mandaselo|dale|pulsa|presiona|aprieta",
    ) || has(words, &NOT_SENT)
}
