//! Whether what the user said needs a look at the screen.
//!
//! The microphone is open and not everything it hears is for Freefall, so a
//! screenshot goes out only with words that may need one. The model asks when
//! it misses it, which takes a whole step more.

use std::collections::HashSet;
use std::sync::LazyLock;

use freefall_gate::words::imperative;
use freefall_text::unicode::without_marks;

/// In this many words "the one on the right" is all there is to say.
const SHORT: usize = 6;
/// And in this many, a word such as "volume" says what is wanted of it.
const BRIEF: usize = 8;

/// Orders open a sentence: "abre el correo", "next". Those that count wherever
/// they stand, such as "open", are in [`imperative`].
static ENGLISH: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    let words = "accept add answer approve arrange back book brighten buy call cancel change check choose clear commit \
                 compare connect continue copy create cut decline delete deploy dim disable disconnect download drag draw \
                 drop edit email enable enter erase exit export fill filter fix focus go hide highlight import insert \
                 install join launch log look lower make maximize merge message minimize mute next pair paste pause pick \
                 pin press previous print publish pull push put quit raise read record redo refresh reject release reload \
                 remind remove rename reopen reply resize restart resume return review run save schedule select set share \
                 skip sort submit switch tap tell text tick toggle turn undo unmute update upload use zoom";
    words.split_whitespace().collect()
});
static SPANISH: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    let words = "abre acepta activa actualiza adelante adjunta agranda agrega amplia anade anota anterior apaga aplaza \
                 apunta aprueba archiva arranca arrastra arregla asigna atenua atras aumenta avanza baja bloquea borra \
                 busca calcula calla cambia cancela carga centra cierra clica clicka clickea cliquea coge colorea comenta \
                 commitea comparte completa compra comprueba conecta confirma contesta continua convierte copia corrige \
                 corta crea da deja desactiva desbloquea descarga desconecta deshaz desmarca despliega desplaza di dibuja \
                 duplica edita ejecuta elige elimina empareja enciende encuentra ensena entra envia escoge escribe exporta \
                 filtra firma graba guarda haz importa imprime inicia inserta instala lanza lee limpia llama localiza \
                 manda marca maximiza mergea mete minimiza modifica mueve navega ordena organiza pasa pausa pega pide \
                 pincha pon pospon prepara presiona programa publica pulsa pushea quita recarga rechaza recorta recuerda \
                 redacta reduce reemplaza reenvia refresca rehaz reinicia rellena renombra repite reproduce reserva \
                 responde restaura resume retrocede revisa rota saca sal salta selecciona senala siguiente sigue silencia \
                 sincroniza soluciona sube subraya suelta sustituye teclea termina toca traduce usa ve verifica vincula \
                 vuelve";
    words.split_whitespace().collect()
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

/// "Que no me moleste nadie", "que se oiga más".
#[rustfmt::skip]
const WISHED: [&str; 32] = [
    "abra", "apague", "aparezca", "avise", "baje", "borre", "cierre", "conecte", "dure", "encienda", "funcione",
    "guarde", "interrumpa", "interrumpan", "lea", "moleste", "molesten", "muestre", "oiga", "pare", "ponga", "quite",
    "reproduzca", "salga", "salgan", "salte", "suba", "suene", "suenen", "vaya", "vea", "vean",
];

/// Said before the order. They alone ask for nothing.
#[rustfmt::skip]
const BEFORE_IT: [&str; 47] = [
    "a", "ah", "ahora", "and", "bien", "bueno", "claude", "eh", "entonces", "favor", "freefall", "hey", "hola", "i",
    "just", "la", "las", "le", "les", "lo", "los", "luego", "me", "mira", "mejor", "no", "nos", "now", "oh", "ok",
    "okay", "oye", "please", "por", "porfa", "pues", "se", "si", "so", "te", "then", "tio", "vale", "venga", "ver", "y",
    "yes",
];

/// A Spanish verb after one of these tells something: "te llama tu madre", "no
/// abre hoy". An order has another form there: "no abras", "me abres Slack".
const TELLING: [&str; 7] = ["le", "les", "me", "no", "nos", "se", "te"];

/// What is on a screen.
#[rustfmt::skip]
const ON_SCREEN: [&str; 26] = [
    "boton", "botones", "button", "buttons", "casilla", "checkbox", "cursor", "desplegable", "dropdown", "enlace",
    "icon", "icono", "link", "menu", "pantalla", "pestana", "pestanas", "popup", "screen", "scroll", "sidebar", "tab",
    "tabs", "ventana", "ventanas", "window",
];

/// A part of the computer, or something in it.
#[rustfmt::skip]
const COMPUTER: [&str; 76] = [
    "airpods", "altavoces", "altavoz", "app", "apps", "aplicacion", "aplicaciones", "archivo", "archivos",
    "auriculares", "bateria", "battery", "bluetooth", "brightness", "brillo", "calendar", "calendario", "cancion",
    "carpeta", "carpetas", "chrome", "correo", "correos", "descargas", "document", "documento", "documentos",
    "downloads", "email", "emails", "excel", "fichero", "ficheros", "file", "files", "finder", "folder", "folders",
    "foto", "fotos", "gmail", "headphones", "mail", "mails", "mensaje", "mensajes", "message", "messages", "microfono",
    "microphone", "monitor", "musica", "music", "navegador", "nota", "notas", "notes", "notion", "photos", "raton",
    "safari", "settings", "slack", "song", "sonido", "sound", "speaker", "speakers", "spotify", "teclado", "video",
    "volume", "volumen", "whatsapp", "wifi", "youtube",
];

/// What is wrong with it.
#[rustfmt::skip]
const TROUBLES: [&str; 9] = [
    "se oye", "se ve", "no oigo", "no veo", "no me entero", "cant hear", "cant see", "too loud", "too quiet",
];

/// Of what somebody said or did: "me ha mandado un correo".
#[rustfmt::skip]
const TOLD: [&str; 20] = [
    "ayer", "dice", "dicho", "dije", "dijo", "era", "estaba", "fue", "ha", "had", "han", "has", "he", "hemos", "said",
    "she", "told", "was", "were", "yesterday",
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
    let Some(first) = first_word(said) else {
        return false;
    };
    let first = first.as_str();
    let words = words(said);
    let any = |of: &[&str]| words.iter().any(|word| of.contains(&word.as_str()));
    let asks = said.contains('?') || QUESTIONS.contains(&first);
    let has_trouble = || {
        let said = format!(" {} ", words.join(" "));
        TROUBLES.iter().any(|trouble| said.contains(&format!(" {trouble} ")))
    };
    let wanted = without_what_it_tells(said);
    imperative(&wanted)
        || first_word(&wanted).is_some_and(|word| is_order(&word))
        || said
            .split(['.', ',', ';', ':', '!', '?'])
            .skip(1)
            .any(goes_on_with_an_order)
        || WISHES.contains(&first)
        || first == "que" && any(&WISHED)
        || words.len() <= BRIEF && !any(&TOLD) && (any(&COMPUTER) || has_trouble())
        || any(&ON_SCREEN)
        || any(&PLACES) && (asks || words.len() <= SHORT)
        || any(&THINGS) && asks
}

/// Without the verbs that are no orders, see [`TELLING`].
fn without_what_it_tells(said: &str) -> String {
    let mut before = String::new();
    let mut rest = Vec::new();
    for word in said.split_whitespace() {
        let low = without_marks(&word.to_lowercase());
        // The comma counts: "no, abre la otra" is an order.
        let low = low.trim_start_matches(['¿', '¡']);
        let verb = low.trim_end_matches(|c: char| !c.is_alphanumeric());
        if !(TELLING.contains(&before.as_str()) && SPANISH.contains(verb)) {
            rest.push(word);
        }
        // "Me lo manda Ana."
        if !["la", "las", "lo", "los"].contains(&low) {
            before = low.to_owned();
        }
    }
    rest.join(" ")
}

fn is_order(word: &str) -> bool {
    is_bare_order(word) || is_order_with_pronouns(word)
}

fn is_bare_order(word: &str) -> bool {
    let one = word.strip_suffix('s').unwrap_or(word);
    ASKED.contains(&word)
        || [word, one]
            .iter()
            .any(|word| ENGLISH.contains(word) || SPANISH.contains(word))
}

/// One, or two: "mándaselo".
fn is_order_with_pronouns(word: &str) -> bool {
    fn stems(word: &str) -> impl Iterator<Item = &str> {
        PRONOUNS.iter().filter_map(|pronoun| word.strip_suffix(pronoun))
    }
    stems(word).any(|stem| is_bare_order(stem) || stems(stem).any(is_bare_order))
}

/// After a comma: "esto va lento, ciérralo". A Spanish verb alone is no order
/// there, for "vuelve" is also what a sister does at ten.
fn goes_on_with_an_order(said: &str) -> bool {
    first_word(said).is_some_and(|word| {
        ["haz", "pon"].contains(&word.as_str()) || ENGLISH.contains(word.as_str()) || is_order_with_pronouns(&word)
    })
}

/// The first one that is not only said before an order.
fn first_word(said: &str) -> Option<String> {
    words(said).into_iter().find(|word| !BEFORE_IT.contains(&word.as_str()))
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
        the second tab
        No se oye nada, arréglalo.
        Que no me moleste nadie.
        que se vea más grande
        El wifi va fatal, pásate al del iPhone.
        Dile a Marta que llego diez minutos tarde.
        dime cuántos correos tengo sin leer
        Me queda poca batería, haz que dure más.
        No me entero de nada, súbelo.
        esto va muy lento, ciérralo
        hay mucha luz, ponlo más oscuro
        conéctame los auriculares
        se oye muy bajo
        no veo nada
        el volumen al máximo
        más brillo
        tengo correos nuevos
        dónde está el documento de Laura
        no encuentro la carpeta de facturas
        tell Marta I'm running late
        fix the wifi
        it's too dark, turn the brightness up
        I can't hear anything
        any new emails?
        connect my AirPods
        dim the screen a bit
        please next
        porfa ciérralo
        no, abre la otra
        no. Borra la otra
        no abras Safari
        no me abre el correo
        no se ve nada
        me abres la segunda
        ¿me lo mandas?
        se lo mandas a Ana
        la siguiente";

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
        he said he would be late
        Vale Juan, mañana te llamo y lo vemos.
        Oye, ¿has sacado ya la basura?
        Mamá, ahora bajo, que estoy terminando una cosa.
        No, si yo ya le dije a Carlos que el viernes no podía.
        mi hermana sale tarde, vuelve a las diez
        pues nada, sigue igual que siempre
        mi hermano vuelve mañana y se va el domingo
        que no, que no, que ya te lo dije ayer
        que tengas buen día
        le mandé un correo ayer y no me ha contestado
        me ha escrito un mensaje mi madre
        se me ha olvidado el cargador en casa
        ayer me quedé sin batería en el tren y tuve que volver andando
        a mí esa canción no me gusta nada, la verdad
        ¿quieres un café?
        ¿a qué hora comemos?
        ¿vienes o qué?
        dice que no le funciona el wifi en su casa
        I sent him an email yesterday and he never replied
        she told me the wifi was down all day
        do you want some coffee?
        let me think about it
        Please.
        Por favor.
        porfa
        please, please
        Te llama tu madre.
        ¿te llama tu madre?
        Me da igual.
        No abre hoy.
        ya no abre los lunes
        Se llama Ana.
        No pasa nada.
        me lo manda Ana mañana
        no lo usa nadie
        nos llama luego
        le da miedo
        me di cuenta tarde";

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
