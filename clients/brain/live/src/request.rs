//! Whether what the user said needs a look at the screen.
//!
//! The microphone is open and not everything it hears is for Freefall, so a
//! screenshot goes out only with words that may need one. The model asks when
//! it misses it, which takes a whole step more.

use std::collections::HashSet;
use std::sync::LazyLock;

use freefall_gate::words::imperative;
use freefall_pycompat::unicode::without_marks;

/// In this many words "the one on the right" is all there is to say.
const SHORT: usize = 6;

/// Orders open a sentence: "abre el correo", "next".
static ORDERS: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    [
        // English
        "accept add answer approve arrange back book buy call cancel change check choose clear commit compare continue \
         copy create cut decline delete deploy disable download drag draw drop edit enable enter erase exit export fill \
         filter focus go hide highlight import insert install join launch log look make maximize merge minimize mute next \
         paste pause pick pin press previous print publish pull push put quit read record redo refresh reject release \
         reload remove rename reopen reply resize restart resume return review run save schedule select set share skip \
         sort submit switch tap tick toggle turn undo unmute update upload use zoom",
        // Spanish
        "abre acepta activa actualiza adelante adjunta agranda agrega amplia anade anota anterior apaga apunta aprueba \
         archiva arranca arrastra asigna atras aumenta avanza baja borra busca calcula cambia cancela carga centra cierra \
         clica clicka clickea cliquea coge colorea comenta commitea comparte completa compra comprueba conecta confirma \
         contesta continua convierte copia corrige corta crea da deja desactiva descarga deshaz desmarca despliega \
         desplaza dibuja duplica edita ejecuta elige elimina enciende encuentra ensena entra envia escoge escribe exporta \
         filtra firma graba guarda haz importa imprime inicia inserta instala lanza lee limpia llama localiza manda marca \
         maximiza mergea mete minimiza modifica mueve navega ordena organiza pasa pausa pega pide pincha pon presiona \
         programa publica pulsa pushea quita recarga rechaza recorta recuerda redacta reduce reemplaza reenvia refresca \
         rehaz reinicia rellena renombra repite reproduce reserva responde restaura resume retrocede revisa rota saca sal \
         salta selecciona senala siguiente sigue silencia sincroniza sube subraya suelta sustituye teclea termina toca \
         traduce usa ve verifica vuelve",
    ]
    .iter()
    .flat_map(|words| words.split_whitespace())
    .collect()
});

/// "¿Me abres Slack?" is the order and an s, but not with these.
const ASKED: [&str; 5] = ["pones", "haces", "deshaces", "rehaces", "sales"];

/// Spanish writes these onto the verb: "ponlo", "mándaselo".
const PRONOUNS: [&str; 10] = ["me", "te", "se", "nos", "lo", "la", "le", "los", "las", "les"];

/// "Quiero que abras el calendario", "necesito mandar un correo".
const WISHES: [&str; 12] = [
    "puedes", "puede", "podrias", "podria", "quiero", "querria", "quisiera", "necesito", "gustaria", "need", "want",
    "id",
];

/// Said before the order.
#[rustfmt::skip]
const BEFORE_IT: [&str; 43] = [
    "a", "ah", "ahora", "and", "bien", "bueno", "claude", "eh", "entonces", "freefall", "hey", "hola", "i", "just",
    "la", "las", "le", "les", "lo", "los", "luego", "me", "mira", "mejor", "no", "nos", "now", "oh", "ok", "okay",
    "oye", "pues", "se", "si", "so", "te", "then", "tio", "vale", "venga", "ver", "y", "yes",
];

/// What is on a screen.
#[rustfmt::skip]
const ON_SCREEN: [&str; 26] = [
    "boton", "botones", "button", "buttons", "casilla", "checkbox", "cursor", "desplegable", "dropdown", "enlace",
    "icon", "icono", "link", "menu", "pantalla", "pestana", "pestanas", "popup", "screen", "scroll", "sidebar", "tab",
    "tabs", "ventana", "ventanas", "window",
];

/// Where to look, in "the one on the left".
#[rustfmt::skip]
const PLACES: [&str; 13] = [
    "abajo", "ahi", "alli", "aqui", "arriba", "bottom", "derecha", "here", "izquierda", "left", "right", "there", "top",
];

/// Something the user looks at, in a question.
const THINGS: [&str; 4] = ["eso", "esto", "that", "this"];

const QUESTIONS: [&str; 17] = [
    "como", "cual", "cuales", "cuando", "cuanto", "cuantos", "donde", "how", "que", "quien", "what", "whats", "when",
    "where", "which", "who", "why",
];

pub fn needs_screen(said: &str) -> bool {
    let words = words(said);
    let any = |of: &[&str]| words.iter().any(|word| of.contains(&word.as_str()));
    let Some(first) = words.iter().find(|word| !BEFORE_IT.contains(&word.as_str())) else {
        return false;
    };
    let first = first.as_str();
    let asks = said.contains('?') || QUESTIONS.contains(&first);
    imperative(said)
        || is_order(first)
        || WISHES.contains(&first)
        || any(&ON_SCREEN)
        || any(&PLACES) && (asks || words.len() <= SHORT)
        || any(&THINGS) && asks
}

fn is_order(word: &str) -> bool {
    let bare = |word: &str| {
        let one = word.strip_suffix('s').unwrap_or(word);
        ORDERS.contains(word) || ORDERS.contains(one) || ASKED.contains(&word)
    };
    let without_pronoun = |word: &str| -> Vec<String> {
        let stems = PRONOUNS.iter().filter_map(|pronoun| word.strip_suffix(pronoun));
        stems.map(str::to_owned).collect()
    };
    let stems = without_pronoun(word);
    bare(word)
        || stems
            .iter()
            .any(|stem| bare(stem) || without_pronoun(stem).iter().any(|stem| bare(stem)))
}

/// Small letters without accents.
fn words(text: &str) -> Vec<String> {
    without_marks(&text.to_lowercase().replace(['\'', '’'], ""))
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOR_THE_SCREEN: &str = "
        abre los ajustes
        abre Safari
        pulsa el botón Cancel
        haz clic en Guardar
        cierra la ventana
        baja un poco
        sube el volumen
        busca restaurantes en Madrid
        escribe hola qué tal
        ponme música
        ponlo en pantalla completa
        ¿me abres el correo?
        ¿me pones el vídeo de ayer?
        puedes abrir Slack
        podrías cerrar esto
        quiero que abras el calendario
        necesito que mandes un mensaje a Elena
        vete a la siguiente pestaña
        ve a la página anterior
        dale a enviar
        dale al play
        selecciona todo
        copia esto
        pégalo ahí
        borra el último párrafo
        manda un email a Dan
        mándaselo a Dan
        responde que sí
        crea una carpeta nueva
        muéstrame dónde está el botón
        enséñame los pull requests
        quita esa pestaña
        haz un commit
        haz merge de la pull request
        mergea la PR
        minimiza todo
        cambia a la otra ventana
        vuelve atrás
        siguiente
        reproduce el vídeo
        descarga el fichero
        traduce esto al inglés
        léeme el último mensaje
        apunta que mañana tengo reunión
        recuérdame llamar a Elena
        no, el otro botón
        el de la derecha
        qué pone ahí
        ¿qué es esto?
        qué es eso
        vale, ahora ciérrala
        oye, ponle un título
        bueno, pues guárdalo
        go back
        next
        press enter
        scroll down
        what does it say here?
        read this to me
        I want to reply to Ana
        now paste it there
        could you make it bigger
        the second tab";

    const NOT_FOR_IT: &str = "
        qué hora es
        cuántos días tiene febrero
        y luego le dije que no pasaba nada
        pues eso, que mañana hablamos
        sí
        no
        vale, gracias
        bueno, ya veremos lo que pasa con el contrato de Elena
        me ha dicho que llega a las cinco
        la reunión de mañana es a las diez
        hoy he comido fatal
        qué tal el fin de semana
        creo que no le gustó nada la propuesta del martes
        se lo comenté a mi hermano el otro día y no sabía qué decir
        what time is it
        yeah, I told him it was fine
        thanks a lot
        how many days does February have
        he said he would be late";

    fn lines(text: &str) -> impl Iterator<Item = &str> {
        text.lines().map(str::trim).filter(|line| !line.is_empty())
    }

    #[test]
    fn an_order_needs_the_screen_and_talk_does_not() {
        let missed: Vec<&str> = lines(FOR_THE_SCREEN).filter(|said| !needs_screen(said)).collect();
        assert!(missed.is_empty(), "{missed:?}");
        let sent: Vec<&str> = lines(NOT_FOR_IT).filter(|said| needs_screen(said)).collect();
        assert!(sent.is_empty(), "{sent:?}");
        assert!(!needs_screen("") && !needs_screen("¿...?") && !needs_screen("oye"));
    }

    #[test]
    fn reads_what_spanish_writes_onto_a_verb() {
        for word in [
            "pon",
            "ponlo",
            "mandaselo",
            "abremela",
            "vete",
            "dejanos",
            "abres",
            "pones",
        ] {
            assert!(is_order(word), "{word}");
        }
        for word in ["me", "selo", "hola", "hermano", "tampoco", "les"] {
            assert!(!is_order(word), "{word}");
        }
    }
}
