//! What is dictated word for word, and what only sounds like it. A text that
//! is wrong is worse than one that comes a second later.

use freefall_instant::{Situation, is_dictation, is_unfinished, recognize};
use freefall_kernel::{Frame, Platform};
use freefall_lines::quote;

const LIVE: Situation = Situation {
    platform: Platform::Macos,
    app: Some("Slack"),
    now: 100.0,
    last: None,
    overheard: true,
    open: &[],
    apps: &[],
};
/// Typed, or said while the talk keys are held.
const ASKED: Situation = Situation {
    overheard: false,
    ..LIVE
};

fn lines(text: &str, situation: Situation) -> Option<Vec<String>> {
    let intent = recognize(text, &situation)?;
    Some(intent.lines(&Frame::new([], 1280, 800, 0.0), None).unwrap())
}

/// The same for everybody who asks, whatever way. Each miss is told.
fn assert_lines<'a>(table: impl IntoIterator<Item = (&'a str, Option<Vec<String>>)>) {
    let mut wrong = vec![];
    for (said, expected) in table {
        for situation in [LIVE, ASKED] {
            let done = lines(said, situation.clone());
            if done != expected {
                wrong.push(format!("{said:?}: {done:?} (overheard: {})", situation.overheard));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn typed(text: &str) -> String {
    format!("type {}", quote(text))
}

fn assert_typed(table: &[(&str, &str)]) {
    assert_lines(table.iter().map(|&(said, text)| (said, Some(vec![typed(text)]))));
}

fn assert_sent(table: &[(&str, &str)]) {
    let sent = |text| Some(vec![typed(text), "press return".into()]);
    assert_lines(table.iter().map(|&(said, text)| (said, sent(text))));
}

fn assert_for_the_model(texts: &[&str]) {
    assert_lines(texts.iter().map(|&said| (said, None)));
}

#[test]
fn what_people_write_to_each_other_is_typed_as_it_was_said() {
    assert_typed(&[
        (
            "Escribe ahora mismo lo compruebo en el almacén.",
            "ahora mismo lo compruebo en el almacén",
        ),
        ("Escribe las recojo esta tarde.", "las recojo esta tarde"),
        ("Escribe los pago el lunes.", "los pago el lunes"),
        ("Escribe lo consulto y te digo.", "lo consulto y te digo"),
        (
            "Escribe quedamos a su disposición para cualquier duda.",
            "quedamos a su disposición para cualquier duda",
        ),
        ("Escribe quedo a tu disposición.", "quedo a tu disposición"),
        (
            "Escribe apúntame para el curso de prevención.",
            "apúntame para el curso de prevención",
        ),
        ("Escribe resérvame dos sitios.", "resérvame dos sitios"),
        ("Escribe guárdame uno.", "guárdame uno"),
        (
            "Escribe recibida la transferencia, mañana preparamos todo.",
            "recibida la transferencia, mañana preparamos todo",
        ),
        ("Escribe enviado el presupuesto.", "enviado el presupuesto"),
        (
            "Escribe mañana viene el inspector, que esté todo recogido.",
            "mañana viene el inspector, que esté todo recogido",
        ),
        ("Escribe hoy cerramos antes.", "hoy cerramos antes"),
        ("Escribe hoy sale tu pedido.", "hoy sale tu pedido"),
        ("Escribe a ti te toca el viernes.", "a ti te toca el viernes"),
        ("Escribe a mí me parece bien.", "a mí me parece bien"),
        ("Type thank you for your order.", "thank you for your order"),
        ("Type thanks for your help.", "thanks for your help"),
        (
            "Type thank you for your patience, we are on it.",
            "thank you for your patience, we are on it",
        ),
        ("Type happy to help with the move.", "happy to help with the move"),
        ("Type glad to hear that.", "glad to hear that"),
        (
            "Type please find the invoice attached.",
            "please find the invoice attached",
        ),
        (
            "Type best regards and have a great weekend.",
            "best regards and have a great weekend",
        ),
        ("Type have a nice trip.", "have a nice trip"),
        ("Escribe hola.", "hola"),
        ("Escribe hola, ¿qué tal?", "hola, ¿qué tal?"),
        ("Escribe hola Ana, ¿cómo estás?", "hola Ana, ¿cómo estás?"),
        (
            "Escribe hola a todos, hoy no puedo ir.",
            "hola a todos, hoy no puedo ir",
        ),
        ("Escribe buenos días.", "buenos días"),
        ("Escribe buenas tardes, equipo.", "buenas tardes, equipo"),
        ("Escribe gracias.", "gracias"),
        ("Escribe muchas gracias.", "muchas gracias"),
        ("Escribe muchas gracias por todo.", "muchas gracias por todo"),
        (
            "Escribe gracias por avisar, lo miro esta tarde.",
            "gracias por avisar, lo miro esta tarde",
        ),
        ("Escribe vale.", "vale"),
        ("Escribe vale, gracias.", "vale, gracias"),
        ("Escribe vale, perfecto.", "vale, perfecto"),
        ("Escribe ok, lo miro.", "ok, lo miro"),
        ("Escribe sí.", "sí"),
        ("Escribe sí, me parece bien.", "sí, me parece bien"),
        ("Escribe no.", "no"),
        ("Escribe no puedo hoy.", "no puedo hoy"),
        ("Escribe perfecto, nos vemos mañana.", "perfecto, nos vemos mañana"),
        ("Escribe genial, nos vemos el lunes.", "genial, nos vemos el lunes"),
        ("Escribe perdona, no lo había visto.", "perdona, no lo había visto"),
        ("Escribe feliz cumpleaños.", "feliz cumpleaños"),
        ("Escribe llego en diez minutos.", "llego en diez minutos"),
        ("Escribe llego tarde, lo siento.", "llego tarde, lo siento"),
        (
            "Escribe estoy en una reunión, te llamo después.",
            "estoy en una reunión, te llamo después",
        ),
        ("Escribe te llamo luego.", "te llamo luego"),
        (
            "Escribe te mando el documento esta tarde.",
            "te mando el documento esta tarde",
        ),
        ("Escribe te lo mando luego, gracias.", "te lo mando luego, gracias"),
        ("Escribe nos vemos mañana a las cinco.", "nos vemos mañana a las cinco"),
        ("Escribe creo que llego tarde.", "creo que llego tarde"),
        ("Escribe me parece bien.", "me parece bien"),
        ("Escribe lo siento.", "lo siento"),
        ("Escribe hasta luego.", "hasta luego"),
        ("Escribe de acuerdo.", "de acuerdo"),
        ("Escribe por supuesto.", "por supuesto"),
        (
            "Escribe mañana no puedo, ¿lo dejamos para el jueves?",
            "mañana no puedo, ¿lo dejamos para el jueves?",
        ),
        ("Escribe hoy no voy a la oficina.", "hoy no voy a la oficina"),
        ("Escribe luego te cuento.", "luego te cuento"),
        ("Escribe ahora no puedo.", "ahora no puedo"),
        ("Escribe ya voy.", "ya voy"),
        ("Escribe pues no lo sé.", "pues no lo sé"),
        ("Escribe es urgente.", "es urgente"),
        ("Escribe hay reunión mañana.", "hay reunión mañana"),
        ("Escribe yo me encargo.", "yo me encargo"),
        (
            "Escribe mándame la factura cuando puedas.",
            "mándame la factura cuando puedas",
        ),
        ("Escribe avísame cuando llegues.", "avísame cuando llegues"),
        ("Escribe llegaré tarde.", "llegaré tarde"),
        ("Escribe mañana llegaremos a las seis.", "mañana llegaremos a las seis"),
        ("Escribe ahora mismo no puedo.", "ahora mismo no puedo"),
        ("Escribe ni idea.", "ni idea"),
        ("Escribe buena idea.", "buena idea"),
        ("Escribe confirmado para el jueves.", "confirmado para el jueves"),
        ("Escribe anotado.", "anotado"),
        ("Escribe hoy cerramos a las siete.", "hoy cerramos a las siete"),
        ("Escribe hola a todos.", "hola a todos"),
        ("Escribe gracias a ti.", "gracias a ti"),
        (
            "Escribe hola Ana, llámame cuando puedas.",
            "hola Ana, llámame cuando puedas",
        ),
        ("Escribe ahora lo miro.", "ahora lo miro"),
        ("Escribe lo subo después de comer.", "lo subo después de comer"),
        ("Escribe mañana lo cerramos.", "mañana lo cerramos"),
        ("Escribe ya lo tienes en tu correo.", "ya lo tienes en tu correo"),
        (
            "Escribe lo he probado en el móvil y va perfecto.",
            "lo he probado en el móvil y va perfecto",
        ),
        (
            "Escribe he quedado a las once, vuelvo sobre la una.",
            "he quedado a las once, vuelvo sobre la una",
        ),
        (
            "Escribe estoy abajo, sal cuando quieras.",
            "estoy abajo, sal cuando quieras",
        ),
        ("Escribe borradla y volved a probar.", "borradla y volved a probar"),
        // The whole of an answer.
        ("Escribe sí, hazlo.", "sí, hazlo"),
        ("Escribe vale, sigue.", "vale, sigue"),
        ("Type yes, go ahead.", "yes, go ahead"),
        ("Escribe un placer.", "un placer"),
        ("Escribe que descanses.", "que descanses"),
        ("Escribe no puedo hoy, mejor mañana.", "no puedo hoy, mejor mañana"),
        (
            "Escribe hoy no puedo y mañana tampoco.",
            "hoy no puedo y mañana tampoco",
        ),
        ("Escribe gracias y perdona la espera.", "gracias y perdona la espera"),
        ("Escribe ya arreglado.", "ya arreglado"),
        ("Escribe ya estoy aquí.", "ya estoy aquí"),
        ("Escribe estoy abajo.", "estoy abajo"),
        ("Escribe ¿estás ahí?", "¿estás ahí?"),
        // The marks are of the text.
        ("Escribe ¡hola!", "¡hola!"),
        ("Escribe ¿qué tal?", "¿qué tal?"),
        ("Escribe ¿quién viene mañana?", "¿quién viene mañana?"),
        (
            "Escribe ¿me mandas la factura? Gracias.",
            "¿me mandas la factura? Gracias.",
        ),
        ("Escribe qué tal.", "qué tal"),
        ("Escribe cómo estás?", "cómo estás?"),
        // A question is a text to its end.
        ("Escribe ¿estáis abiertos en Navidad?", "¿estáis abiertos en Navidad?"),
        (
            "Escribe ¿Tenéis mesa para Marta? Somos dos.",
            "¿Tenéis mesa para Marta? Somos dos.",
        ),
    ]);
}

#[test]
fn a_sentence_that_begins_with_a_thing_is_typed_too() {
    assert_typed(&[
        (
            "Type the discount applies to orders over fifty euros.",
            "the discount applies to orders over fifty euros",
        ),
        ("Type our offer includes the setup.", "our offer includes the setup"),
        ("Escribe la reunión es a las diez.", "la reunión es a las diez"),
        (
            "Escribe el martes no puedo, ¿te va bien el jueves?",
            "el martes no puedo, ¿te va bien el jueves?",
        ),
        ("Escribe el deploy está listo.", "el deploy está listo"),
        ("Escribe mi vuelo sale a las ocho.", "mi vuelo sale a las ocho"),
        ("Escribe esto es una prueba.", "esto es una prueba"),
        ("Escribe todo está listo.", "todo está listo"),
        ("Escribe la web va muy lenta hoy.", "la web va muy lenta hoy"),
        ("Escribe el coche lo tengo yo.", "el coche lo tengo yo"),
        (
            "Escribe la reunión se pasa a las doce.",
            "la reunión se pasa a las doce",
        ),
        ("Escribe la web no funciona.", "la web no funciona"),
        (
            "Escribe el botón de guardar no hace nada.",
            "el botón de guardar no hace nada",
        ),
        ("Escribe el deploy falló anoche.", "el deploy falló anoche"),
        (
            "Escribe el deploy ha fallado otra vez.",
            "el deploy ha fallado otra vez",
        ),
        ("Escribe mi hermana llegará el jueves.", "mi hermana llegará el jueves"),
        ("Escribe el informe está listo.", "el informe está listo"),
        ("Escribe el código no compila.", "el código no compila"),
        ("Escribe eso parece un error.", "eso parece un error"),
        ("Escribe todo va bien.", "todo va bien"),
        ("Escribe mi vuelo aterriza a las ocho.", "mi vuelo aterriza a las ocho"),
        ("Escribe el meeting es a las cinco.", "el meeting es a las cinco"),
        ("Type the meeting is at ten.", "the meeting is at ten"),
        ("Type this is great.", "this is great"),
        ("Type this looks great.", "this looks great"),
        ("Type the build failed again.", "the build failed again"),
        ("Type my order arrived yesterday.", "my order arrived yesterday"),
        ("Type the test passes locally.", "the test passes locally"),
    ]);
}

#[test]
fn names_numbers_lists_searches_and_commands_are_typed() {
    assert_typed(&[
        ("Escribe zapatos rojos.", "zapatos rojos"),
        (
            "Escribe restaurantes italianos cerca de mí.",
            "restaurantes italianos cerca de mí",
        ),
        ("Escribe Barcelona.", "Barcelona"),
        ("Escribe Marta Ruiz.", "Marta Ruiz"),
        (
            "Escribe reunión con Pablo a las cinco.",
            "reunión con Pablo a las cinco",
        ),
        ("Escribe leche, huevos y pan.", "leche, huevos y pan"),
        ("Escribe comprar pan.", "comprar pan"),
        ("Escribe comprar un regalo para Javi.", "comprar un regalo para Javi"),
        (
            "Escribe hablar con Marta sobre el contrato.",
            "hablar con Marta sobre el contrato",
        ),
        ("Escribe pendiente.", "pendiente"),
        ("Escribe hecho.", "hecho"),
        ("Escribe 28013.", "28013"),
        ("Escribe 3:30.", "3:30"),
        ("Escribe ana@example.com.", "ana@example.com"),
        ("Escribe www.example.com.", "www.example.com"),
        ("Escribe npm run dev.", "npm run dev"),
        ("Escribe git status.", "git status"),
        ("Type git checkout main.", "git checkout main"),
        ("Teclea ls -la.", "ls -la"),
        ("Teclea cd ..", "cd .."),
        ("Teclea cd ...", "cd .."),
        ("Type ana@example.com.", "ana@example.com"),
        // To another agent, in its own window.
        ("Escribe arregla el bug del login.", "arregla el bug del login"),
        ("Type fix the login bug.", "fix the login bug"),
        ("Type run the tests again.", "run the tests again"),
        (
            "Escribe prueba otra vez, sigue fallando.",
            "prueba otra vez, sigue fallando",
        ),
        (
            "Type refactor this module and run the tests.",
            "refactor this module and run the tests",
        ),
        ("Type add a retry to the handler.", "add a retry to the handler"),
        (
            "Escribe genera datos de prueba para cien clientes.",
            "genera datos de prueba para cien clientes",
        ),
        (
            "Escribe quiero que arregles el bug del login y hagas commit.",
            "quiero que arregles el bug del login y hagas commit",
        ),
        (
            "Escribe revisa el último cambio y dime qué falta.",
            "revisa el último cambio y dime qué falta",
        ),
        (
            "Escribe añade un botón para cerrar la ventana.",
            "añade un botón para cerrar la ventana",
        ),
    ]);
}

#[test]
fn both_languages_mix() {
    assert_typed(&[
        ("Escribe hello world.", "hello world"),
        ("Escribe hello, how are you?", "hello, how are you?"),
        ("Escribe looks good to me.", "looks good to me"),
        ("Escribe I'll be there in ten minutes.", "I'll be there in ten minutes"),
        ("Escribe can you send me the invoice?", "can you send me the invoice?"),
        (
            "Escribe hola team, el deploy está listo.",
            "hola team, el deploy está listo",
        ),
        ("Escribe sorry, llego tarde.", "sorry, llego tarde"),
        ("Escribe let's do it.", "let's do it"),
        ("Type hello.", "hello"),
        ("Type hello world.", "hello world"),
        ("Type hola, ¿qué tal?", "hola, ¿qué tal?"),
        ("Type gracias.", "gracias"),
        ("Type thanks, see you then.", "thanks, see you then"),
        ("Type I'm on my way.", "I'm on my way"),
        ("Type see you tomorrow.", "see you tomorrow"),
        ("Type how are you?", "how are you?"),
        ("Type sounds good.", "sounds good"),
        ("Type on my way.", "on my way"),
        ("Type it looks good.", "it looks good"),
        ("Type good idea.", "good idea"),
        ("Type I'm here.", "I'm here"),
        ("Type see you on Monday.", "see you on Monday"),
        ("Type can we move it to Friday?", "can we move it to Friday?"),
        ("Type why is the build so slow.", "why is the build so slow"),
        ("Write hi.", "hi"),
        ("Write: I'm running late.", "I'm running late"),
        ("Write thank you so much.", "thank you so much"),
    ]);
}

#[test]
fn the_verb_comes_in_many_ways() {
    assert_typed(&[
        ("Escribe: hola, ¿qué tal?", "hola, ¿qué tal?"),
        ("Escribe, hola, ¿qué tal?", "hola, ¿qué tal?"),
        ("Escribe. Hola, ¿qué tal?", "Hola, ¿qué tal?"),
        ("Escribe... hola.", "hola"),
        ("escribe: llego en diez minutos", "llego en diez minutos"),
        ("Escribe: zapatos rojos.", "zapatos rojos"),
        ("Escribe esto: llego tarde.", "llego tarde"),
        ("Escribe lo siguiente: llego tarde.", "llego tarde"),
        ("Type this: I'm late.", "I'm late"),
        (
            "Vale, escribe perfecto, nos vemos mañana.",
            "perfecto, nos vemos mañana",
        ),
        ("Oye, escribe hola.", "hola"),
        ("Por favor, escribe hola.", "hola"),
        ("Ahora escribe hola.", "hola"),
        ("Freefall, escribe hola.", "hola"),
        ("Freefall, ¿puedes escribir hola?", "hola"),
        ("Teclea hola.", "hola"),
        ("Teclea 1234.", "1234"),
        ("Dicta hola, ¿qué tal?", "hola, ¿qué tal?"),
        ("ESCRIBE HOLA", "HOLA"),
        // What stands in quotation marks is the text, whatever it is.
        ("Escribe \"hola\".", "hola"),
        ("Escribe “un correo a Ana”.", "un correo a Ana"),
        ("Escribe \"hola\", por favor.", "hola"),
        ("Type \"it.\"", "it."),
        ("Write \"a poem\".", "a poem"),
    ]);
}

/// Said in one breath, the pronoun sounds like the end of the verb.
#[test]
fn a_pronoun_at_the_verb_goes_back_to_the_text() {
    assert_typed(&[
        (
            "Escríbete dejo las llaves en el buzón.",
            "te dejo las llaves en el buzón",
        ),
        (
            "Escríbete he mandado el contrato esta mañana.",
            "te he mandado el contrato esta mañana",
        ),
        ("Escríbete lo explico luego con calma.", "te lo explico luego con calma"),
        ("Escríbete espero abajo, no tardes.", "te espero abajo, no tardes"),
        ("Escríbete debo 20 euros.", "te debo 20 euros"),
        ("Escribete paso a buscar a las 8", "te paso a buscar a las 8"),
        ("Escríbete ha llegado un paquete.", "te ha llegado un paquete"),
        ("Escríbete va a encantar.", "te va a encantar"),
        ("Escríbete llamaré el lunes.", "te llamaré el lunes"),
        ("Vale, escríbete llamo luego.", "te llamo luego"),
        (
            "Escríbenos vemos mañana en la estación.",
            "nos vemos mañana en la estación",
        ),
        ("Escríbenos lo pensamos y te digo.", "nos lo pensamos y te digo"),
        ("Escríbese me ha olvidado el paraguas.", "se me ha olvidado el paraguas"),
        ("Escríbese lo digo cuando llegue.", "se lo digo cuando llegue"),
        ("Escríbelo tengo casi terminado.", "lo tengo casi terminado"),
        ("Escríbelo he probado y va perfecto.", "lo he probado y va perfecto"),
        ("Escríbela llamo esta tarde.", "la llamo esta tarde"),
        ("Escríbelo necesito para mañana.", "lo necesito para mañana"),
        ("Escríbelo siento, llego tarde.", "lo siento, llego tarde"),
        ("Escríbela tengo apuntada.", "la tengo apuntada"),
        ("Escríbela tengo", "la tengo"),
        ("Escríbelo he visto y me gusta.", "lo he visto y me gusta"),
        ("Escríbelo hago yo.", "lo hago yo"),
        ("Escríbelo mando a las 9.", "lo mando a las 9"),
        ("Escribe: te dejo las llaves.", "te dejo las llaves"),
    ]);
    assert_sent(&[("Escríbete llamo luego y envíalo.", "te llamo luego")]);
    assert_for_the_model(&[
        // It is what is to be written, for whom and how.
        "Escríbete esto en la agenda.",
        "Escríbete una nota.",
        "Escríbete a ti mismo que llegue pronto.",
        "Escríbenos un eslogan.",
        "Escríbelo como un poema.",
        "Escríbelo luego.",
        "Escríbela otra vez.",
        "Escríbelos en una lista.",
        // And this is why.
        "Escríbelo necesito enviarlo ya.",
        "Escríbelo tengo que salir.",
        "Escríbelo tengo prisa.",
        "Escríbelo espero que te guste.",
        "Escríbelo espero a Marta.",
        "Escríbelo he visto un error.",
        "Escríbelo he quedado a las 8.",
        "Escríbelo hago el resto el lunes.",
        // Both could be meant.
        "Escríbeme voy a casa.",
        "Escríbeme falta una hora.",
        "Escríbele llamo mañana.",
        "Escríbele he dicho que sí.",
        "Escríbelo llego tarde.",
        "Escríbete, dejo las llaves.",
    ]);
}

/// People ask that of each other, too, and the microphone is always open.
#[test]
fn a_question_is_an_order_when_it_is_surely_for_the_agent() {
    for (said, text) in [
        ("¿Puedes escribir hola?", "hola"),
        ("¿Podrías escribir llego tarde?", "llego tarde"),
        ("Can you type hello?", "hello"),
    ] {
        assert_eq!(lines(said, LIVE), None, "{said}");
        assert_eq!(lines(said, ASKED), Some(vec![typed(text)]), "{said}");
    }
}

/// A name or a search has no full stop. Two sentences do.
#[test]
fn the_last_full_stop_is_of_the_order_unless_there_are_sentences() {
    assert_typed(&[
        ("Escribe hola. Llego tarde.", "hola. Llego tarde."),
        (
            "Escribe hola, Ana. Te mando el informe. Un saludo.",
            "hola, Ana. Te mando el informe. Un saludo.",
        ),
        ("Escribe ¿vienes? Te espero.", "¿vienes? Te espero."),
        ("Escribe hola...", "hola"),
        ("Escribe ¡hola! ¿Qué tal?", "¡hola! ¿Qué tal?"),
        ("Escribe example.com.", "example.com"),
    ]);
}

/// The marks of what was said first, and the middle of a long text, say
/// nothing about where it goes.
#[test]
fn a_long_text_is_typed_whole() {
    for text in [
        "hola Ana, he dejado los cambios en el documento, échales un vistazo cuando puedas y me dices",
        "hola equipo, ayer terminamos la primera versión de la web, hoy la probamos con dos clientes y mañana os \
         cuento cómo ha ido",
        "creo que deberíamos esperar una semana más antes de lanzar, porque todavía faltan los textos en inglés, y \
         no quiero que salga a medias",
        "thanks for the quick reply, I looked at the numbers with Pablo this morning, and we think that the second \
         option is better",
        "he hablado con el equipo de ventas y me dicen que el cliente quiere ver una demo antes de firmar el contrato",
        "revisa la exportación a PDF porque corta la última columna de la tabla cuando tiene más de ocho campos",
        "the new checkout in Safari takes about ten seconds to load on my phone and then it shows an empty page",
    ] {
        assert_typed(&[(&format!("Escribe {text}."), text)]);
    }
}

#[test]
fn an_ending_that_sends_it_is_no_text() {
    assert_sent(&[
        ("Escribe hola y envíalo.", "hola"),
        ("Escribe hola, y envíalo.", "hola"),
        ("Escribe hola. Y envíalo.", "hola"),
        ("Escribe hola, ¿qué tal? Y envíalo.", "hola, ¿qué tal?"),
        ("Escribe hola, ¿qué tal? y envíalo.", "hola, ¿qué tal?"),
        ("Escribe llego en diez minutos y mándalo.", "llego en diez minutos"),
        ("Escribe llego en diez minutos y envía.", "llego en diez minutos"),
        (
            "Escribe llego en diez minutos y luego envíalo.",
            "llego en diez minutos",
        ),
        ("Escribe llego en diez minutos y dale a enter.", "llego en diez minutos"),
        ("Escribe llego tarde y dale al enter.", "llego tarde"),
        ("Escribe llego tarde y dale a intro.", "llego tarde"),
        ("Escribe llego tarde y pulsa enter.", "llego tarde"),
        ("Escribe llego tarde y pulsa intro.", "llego tarde"),
        ("Escribe llego tarde y pulsa la tecla enter.", "llego tarde"),
        ("Escribe llego tarde y presiona enter.", "llego tarde"),
        ("Escribe llego tarde y le das a enter.", "llego tarde"),
        ("Escribe llego tarde, dale a enter.", "llego tarde"),
        ("Escribe llego tarde. Pulsa enter.", "llego tarde"),
        ("Escribe llego tarde y enter.", "llego tarde"),
        ("Escribe llego tarde y envíalo, por favor.", "llego tarde"),
        ("Escribe \"hola\" y envíalo.", "hola"),
        ("Escribe \"revisa el informe\" y envíalo.", "revisa el informe"),
        ("Escribe npm run dev y dale a enter.", "npm run dev"),
        (
            "Escribe arregla el bug del login y dale a enter.",
            "arregla el bug del login",
        ),
        ("Escribe zapatos rojos y pulsa intro.", "zapatos rojos"),
        ("Escribe hola. Llego tarde. Y envíalo.", "hola. Llego tarde."),
        ("Type hello and send it.", "hello"),
        ("Type see you tomorrow and send it.", "see you tomorrow"),
        ("Type see you tomorrow and then send it.", "see you tomorrow"),
        ("Type see you tomorrow and press enter.", "see you tomorrow"),
        ("Type see you tomorrow, then hit return.", "see you tomorrow"),
        ("Type see you tomorrow and press the return key.", "see you tomorrow"),
        ("Type hola and send it.", "hola"),
        (
            "Type summarize the failing tests, suggest a fix for each one, and press enter.",
            "summarize the failing tests, suggest a fix for each one",
        ),
        ("Type hola y dale a enter.", "hola"),
        ("Escribe on my way and send it.", "on my way"),
        ("Freefall, ¿puedes escribir hola y enviarlo?", "hola"),
        ("Freefall, ¿puedes escribir hola y dar a enter?", "hola"),
    ]);
}

/// What to write, and not the text itself.
#[test]
fn what_to_write_about_is_for_the_model() {
    assert_for_the_model(&[
        "Escribe un correo a Ana.",
        "Escribe un correo a Ana diciendo que llego tarde.",
        "Escribe: un correo a Ana diciendo que llego tarde.",
        "Escribe correo a Ana.",
        "Escribe un mensaje a Pablo.",
        "Escribe un mensaje.",
        "Escribe mensaje a Pablo que llego tarde.",
        "Escribe un poema.",
        "Escribe un poema sobre el mar.",
        "Escribe una respuesta.",
        "Escribe una respuesta amable.",
        "Escribe la respuesta.",
        "Escribe la respuesta a la pregunta tres.",
        "Escribe respuestas cortas.",
        "Escribe dos párrafos sobre el proyecto.",
        "Escribe tres ideas para el vídeo.",
        "Escribe 5 ideas para el vídeo.",
        "Escribe ideas para el vídeo.",
        "Escribe preguntas para la entrevista.",
        "Escribe buenas preguntas.",
        "Escribe código para ordenar una lista.",
        "Escribe una función que sume dos números.",
        "Escribe tests para el login.",
        "Escribe test for the login.",
        "Escribe update for the team.",
        "Escribe los tests.",
        "Escribe el título.",
        "Escribe un título mejor.",
        "Escribe un resumen de la reunión.",
        "Escribe un comentario.",
        "Escribe un saludo.",
        "Escribe algo.",
        "Escribe algo bonito.",
        "Escribe lo que quieras.",
        "Escribe lo que te he dicho.",
        "Escribe lo mismo.",
        "Escribe lo mismo que antes.",
        "Escribe lo de ayer.",
        "Escribe lo típico.",
        "Escribe lo último que he dicho.",
        "Escribe la compra en la lista.",
        "Escribe la prueba de ayer.",
        "Escribe otra cosa.",
        "Escribe otra frase.",
        "Escribe más.",
        "Escribe todo.",
        "Escribe todo lo que está en la pantalla.",
        "Escribe todo lo que he dicho.",
        "Escribe algo no muy largo.",
        "Escribe algo de por qué cerramos en agosto.",
        "Escribe esto.",
        "Escribe eso.",
        "Escribe eso en inglés.",
        "Escribe esto en el documento.",
        "Escribe mi dirección.",
        "Escribe mi dirección de correo.",
        "Escribe mi nombre.",
        "Escribe mi email.",
        "Escribe tu nombre.",
        "Escribe su teléfono.",
        "Escribe la fecha de hoy.",
        "Escribe el nombre de la empresa.",
        "Escribe el número que hay en la factura.",
        "Escribe la palabra hola.",
        "Escribe la contraseña.",
        "Escribe la dirección, está en la factura.",
        "Escribe el precio que aparece arriba.",
        "Escribe la capital de Francia.",
        "Escribe qué necesitas.",
        "Escribe cómo se hace.",
        "¿Puedes escribir cómo se hace?",
        "Escribe un año.",
        "Escribe el mensaje no voy.",
        "Escribe un cartel de se traspasa.",
        "Escribe un cartel de no pasar.",
        "Escribe la palabra está.",
        "Escribe el informe que está en la mesa.",
        "Escribe explicaciones claras.",
        "Escribe preguntando si hay mesa.",
        "Escribe disculpándote por el retraso.",
        "Escribe pidiendo perdón.",
        "Escribe asking for a refund.",
        "Type a message.",
        "Type a reply to Anna.",
        "Type the code.",
        "Type the address.",
        "Type your name.",
        "Type my email.",
        "Type what I said.",
        "Type what is on the screen.",
        "Write why it failed.",
        "Write how it works.",
        "Type it.",
        "Type it again.",
        "Type that again.",
        "Type this.",
        "Type something nice.",
        "Write a poem.",
        "Write an email to Anna.",
        "Write the tests.",
        "Write code that sorts a list.",
        "Write tests for the login.",
        "Write good code.",
        "Write back to him.",
        "Write to Anna.",
        "Write something nice.",
        "Write it down.",
        "Write.",
        "Type.",
        "Escribe.",
        "Escribe \"\".",
    ]);
}

#[test]
fn what_is_for_somebody_is_for_the_model() {
    assert_for_the_model(&[
        "Escribe a ti misma.",
        "Escribe a mi jefa que llego tarde.",
        "Escribe a su disposición.",
        "Type thank you to your boss.",
        "Type thank you for my boss.",
        "Type happy birthday to my sister.",
        "Escribe a Ana.",
        "Escribe a Ana que llego tarde.",
        "Escribe a mi hermana que llego tarde.",
        "Escribe al equipo que la reunión se retrasa.",
        "Escribe hola a Ana.",
        "Escribe gracias a Pablo.",
        "Escribe feliz cumpleaños a Luis.",
        "Escribe llego tarde a mi madre.",
        "Escribe llego tarde al grupo.",
        "Escribe llego tarde a todos.",
        "Escribe vale al último que me ha hablado.",
        "Escribe hola a la de contabilidad.",
        "Escribe hola para Marta.",
        "Escribe mañana a Ana.",
        // The "a" before a name in A is not heard.
        "Escribe Ana que llego tarde.",
        "Escribe Alberto.",
        "Escribe Ana, llego tarde.",
        "Escribe Marta que llego tarde.",
        "Escribe que llego tarde.",
        "Escribe que sí.",
        "Escribe diciendo que no voy.",
        "Escribe de parte de Marta que no puede venir.",
        "Escríbele que llego tarde.",
        "Escríbele a Ana.",
        "Escríbele hola.",
        "Escríbeme.",
        "Escríbeme luego.",
        "Escríbelo.",
        "Escríbelo en inglés.",
        "Type hello to Anna.",
        "Type thanks to the team.",
        "Write hello to Anna.",
        "Write to him that I'm late.",
    ]);
}

#[test]
fn where_and_how_are_for_the_model() {
    assert_for_the_model(&[
        "Escribe a partir de la segunda línea.",
        "Escribe las cuatro primeras.",
        "Escribe los de ayer.",
        "Escribe la foto de portada.",
        "Escribe traducido al inglés.",
        "Escribe en el buscador zapatos rojos.",
        "Escribe en Slack que llego tarde.",
        "Escribe en inglés que llego tarde.",
        "Escribe en mayúsculas hola.",
        "Escribe aquí.",
        "Escribe aquí hola.",
        "Escribe hola aquí.",
        "Escribe hola arriba.",
        "Escribe llego tarde aquí.",
        "Escribe eso va aquí.",
        "Escribe hola en el chat.",
        "Escribe hola en el chat de Ana.",
        "Escribe hola en Slack.",
        "Escribe hola, en Slack.",
        "Escribe hola en el campo de arriba.",
        "Escribe hola en el asunto.",
        "Escribe hola en inglés.",
        "Escribe hola, ¿qué tal? En inglés.",
        "Escribe buenos días en francés.",
        "Escribe te quiero en japonés.",
        "Escribe llego tarde en inglés.",
        "Escribe llego tarde en el chat.",
        "Escribe llego tarde en el grupo de la familia.",
        "Escribe llego tarde pero más formal.",
        "Escribe vale, hazlo más corto.",
        "Escribe llego tarde con un tono más formal.",
        "Escribe hola en mayúsculas.",
        "Escribe hola con mayúscula.",
        "Escribe hola tres veces.",
        "Escribe hola otra vez.",
        "Escribe llego tarde otra vez.",
        "Escribe zapatos rojos en el buscador.",
        "Escribe Marta en el nombre y Ruiz en el apellido.",
        "Escribe justo delante del saludo la fecha.",
        "Escribe urgente arriba, en rojo.",
        "Escribe urgente pero muy grande.",
        "Escribe Madrid en ciudad.",
        "Escribe 50 en cantidad.",
        "Escribe comprar pan en la lista.",
        "Escribe comprar en concepto.",
        "Escribe comprar pan en el concepto.",
        "Escribe lugar para el nombre.",
        "Escribe más corto.",
        "Escribe más formal.",
        "Escribe mejor.",
        "Escribe bien.",
        "Escribe otra vez.",
        "Escribe otra vez lo mismo.",
        "Escribe de nuevo.",
        "Escribe sin tildes.",
        "Escribe con b.",
        "Escribe Ruiz con zeta.",
        "Escribe debajo.",
        "Escribe a mano.",
        "Type hello in the chat.",
        "Type hello in Slack.",
        "Type hello here.",
        "Type hello in Spanish.",
        "Type hello again.",
        "Type hello three times.",
        "Type in the search box.",
        "Type in your password.",
        "Type into the box.",
        "Write hi in the title.",
        "Write good morning in French.",
        "Write shorter.",
        "Type really slowly.",
    ]);
}

#[test]
fn what_is_said_about_writing_is_for_the_model() {
    assert_for_the_model(&[
        "Escribe muy bien.",
        "Escribe fatal.",
        "Escribe mucho.",
        "Escribe novelas.",
        "Escribe libros para niños.",
        "Escribe en un periódico.",
        "Escribe todos los días.",
        "Escribe como los ángeles.",
        "Escribe sobre política.",
        "Escribe acerca de cómo empezó la empresa.",
        "Escribe desde pequeña.",
        "Escribe más rápido.",
        "Escribe rápido.",
        "Escribe despacio.",
        "Escribe claro.",
        "Escribe fenomenal, da gusto leerla.",
        "Escribe perfectamente.",
        "Escribe increíblemente bien.",
        "Escribe tú.",
        "Escribe tú el correo.",
        "Escribe cuando puedas.",
        "Escribe cuando llegues.",
        "Escribe si necesitas algo.",
        "Escribe luego.",
        "Escribe mañana.",
        "Escribe ya.",
        "Escribe y calla.",
        "Escribir es difícil.",
        "Escribir código es fácil.",
        "¿Escribe Marta?",
        "¿Escribes?",
        "Escribes muy bien.",
        "¿Me escribes luego?",
        "Me escribes luego.",
        "No escribas hola.",
        "Te escribo luego.",
        "Ha escrito hola.",
        "He types hello.",
        "What type hello?",
        "The type hello.",
        "'Type hello'",
        "Type \"hello",
    ]);
    // Typed, the first word is the verb. Overheard, it may be the noun.
    for said in [
        "Type B is better.",
        "Type A personality.",
        "Type 2 diabetes.",
        "Type of thing.",
        "Type safety is important.",
        "Type checking failed.",
        "Type check failed.",
        "Type fix failed.",
        "Type error in line five.",
        "Type inference.",
        "Type faster.",
        "Write faster.",
    ] {
        assert_eq!(lines(said, LIVE), None, "{said:?}");
    }
}

#[test]
fn more_than_a_text_is_for_the_model() {
    assert_for_the_model(&[
        "Escribe hola y abre Slack.",
        "Escribe hola y luego abre Slack.",
        "Escribe hola. Abre Slack.",
        "Escribe hola, abre Slack.",
        "Escribe. Abre Slack.",
        "Escribe hola en el chat y dale a enter.",
        "Escribe hola y dale a enviar.",
        "Escribe hola y dale.",
        "Escribe hola y dale a guardar.",
        "Escribe hola y guárdalo.",
        "Escribe hola y haz clic en enviar.",
        "Escribe hola y envíaselo a Ana.",
        "Escribe hola y mándaselo.",
        "Escribe hola y envíalo a Ana.",
        "Escribe hola y envíalo por correo.",
        "Escribe hola y envíalo mañana.",
        "Escribe hola y no lo envíes.",
        "Escribe hola pero no lo envíes.",
        "Escribe hola sin enviarlo.",
        "Escribe hola y dime cuándo contesta.",
        "Escribe hola, escribe adiós.",
        "Escribe hola y escribe adiós.",
        "Escribe hola y pon un corazón.",
        "Escribe adiós y apaga el ordenador.",
        "Escribe hola y sube el volumen.",
        "Escribe hola y minimiza la ventana.",
        "Escribe hola y tapa la cámara.",
        "Escribe hola, apaga la luz.",
        "Escribe hola y bórralo.",
        "Escribe hola y subráyalo.",
        "Escribe no puedo hablar y cuélgale.",
        "Escribe voy para allá y compárteles mi ubicación.",
        "Escribe hasta luego y sal de la llamada.",
        "Escribe de acuerdo, pero antes léeme lo que ha puesto.",
        "Escribe hola, ahora abre Slack.",
        "Escribe y envía hola.",
        "Escribe y envíalo.",
        "Escribe envíalo.",
        "Type hello and open Slack.",
        "Type hello and click send.",
        "Type hello and mute me.",
        "Type hello and lock the screen.",
        "Type hello and send it to Anna.",
        "Type hello, then close the window.",
        "Type hello but don't send it.",
        // Somebody is asked to do both, or the text is sent.
        "Escribe revisa el informe y envíalo.",
        "Escribe firma el contrato y mándalo.",
    ]);
}

#[test]
fn what_the_speech_model_cannot_write_down_is_for_the_model() {
    assert_for_the_model(&[
        // They changed their mind on the way.
        "Escribe nos vemos el lunes, no, el martes.",
        "Escribe nos vemos el lunes, perdón, el martes.",
        "Escribe nos vemos el lunes, digo, el martes.",
        "Escribe nos vemos el lunes digo el martes.",
        "Escribe nos vemos el lunes, mejor dicho, el martes.",
        "Escribe nos vemos el lunes, o mejor, el martes.",
        "Escribe nos vemos el lunes, bueno, el martes.",
        "Escribe somos cinco, bueno, mejor pon que somos seis.",
        "Escribe nos vemos el lunes, me he equivocado, el martes.",
        "Escribe nos vemos el lunes, corrijo, el martes.",
        "Escribe nos vemos el lunes, mentira, el martes.",
        "Escribe hola, borra eso.",
        "Escribe hola, no, espera.",
        "Type see you Monday, no wait, Tuesday.",
        "Type see you Monday, I mean Tuesday.",
        "Type see you Monday, scratch that.",
        "Type see you Monday, actually, Tuesday.",
        "Type see you Monday, make that Tuesday.",
        // They think aloud.
        "Escribe eh, hola.",
        "Escribe hola, eh, ¿qué tal?",
        "Type um, hello.",
        // The names of marks.
        "Escribe hola coma qué tal.",
        "Escribe ana arroba example punto com.",
        "Escribe hola punto y aparte.",
        "Escribe dos puntos y luego la lista.",
        "Type hello colon how are you.",
        "Escribe hola, abre interrogación, qué tal.",
        "Escribe hola y un emoji.",
        "Escribe barra clear.",
        "Escribe be de Burgos, seguido de un siete.",
        "Escribe Paula con dos eles.",
        "Escribe Javier con b.",
        "Type slash clear.",
        "Type hello comma how are you.",
        "Type hello new line how are you.",
        // To the agent, or in the text?
        "Escribe hola, por favor.",
        "Escribe hola, porfa.",
        "Escribe hola, gracias.",
        "Escribe hola, ¿vale?",
        "Escribe mándame la factura, por favor.",
        "Escribe por favor hola.",
        "Type hello please.",
        "Type hello, okay?",
        "¿Puedes escribir hola, qué tal?",
        // It is not over.
        "Escribe hola y",
        "Escribe llego a la",
        "Escribe te mando el",
        "Type I'm going to the",
    ]);
}

/// Return starts a new line there.
#[test]
fn a_mail_is_not_sent_with_return() {
    let mail = || Situation {
        app: Some("Mail"),
        ..LIVE
    };
    assert_eq!(lines("Escribe un saludo cordial y envíalo.", mail()), None);
    assert_eq!(lines("Escribe gracias por todo y envíalo.", mail()), None);
    assert_eq!(
        lines("Escribe gracias por todo y dale a enter.", mail()),
        Some(vec![typed("gracias por todo"), "press return".into()])
    );
    assert_eq!(
        lines("Escribe gracias por todo.", mail()),
        Some(vec![typed("gracias por todo")])
    );
}

/// As it was written: neither letters nor accents are changed.
#[test]
fn a_text_is_typed_letter_by_letter() {
    for text in [
        "Ω",
        "R = 4.7 kΩ",
        "atra\u{301}s",
        "hello  there",
        "日本語",
        "🙂 hola",
        "🙂",
    ] {
        let line = Some(vec![typed(text)]);
        assert_eq!(lines(&format!("type {text}"), ASKED), line);
        assert_eq!(lines(&format!("escribe \"{text}\""), LIVE), line);
    }
    let longest = "x".repeat(2000);
    assert!(lines(&format!("type {longest}"), ASKED).is_some());
    assert_eq!(lines(&format!("type {longest}x"), ASKED), None);
    assert_eq!(lines("type a\u{7}b", ASKED), None);
    assert_eq!(lines("escribe hola\nllego tarde", ASKED), None);
}

/// However they go on: nobody knows yet whether it is word for word.
#[test]
fn a_text_to_write_is_known_by_its_first_words() {
    for begins in [
        "Escribe mañana no puedo ir porque tengo que",
        "Oye, por favor, escribe un correo a Ana que diga",
        "¿Puedes escribir que llegaré tarde y que",
        "Dicta: hola",
        "Type I will be there at five, and then we can",
        "Could you type the following",
        "Write an email to Ana that says",
    ] {
        assert!(is_dictation(begins), "{begins}");
    }
    for begins in [
        "Explícame cómo escribe la gente",
        "Escribir es difícil, y por eso",
        "Abre el correo y escribe a Ana que",
        "And then he said that the type of",
        "la la la",
        "",
    ] {
        assert!(!is_dictation(begins), "{begins}");
    }
}

#[test]
fn nobody_ends_with_a_word_that_needs_another() {
    for said in [
        "Escribe mañana no puedo ir a la.",
        "Escribe un correo a Ana y",
        "Abre la carpeta de…",
        "Busca vuelos para mi",
        "Busca un regalo para",
        "Type we can move our call to.",
        "Open the",
        "Dile que",
        // A speech model writes an article with nothing after it as "él".
        "Escribe lo vemos él.",
        "Escribe mañana tengo un, eh.",
        "Escribe necesitamos más, ¿eh?",
        "Escribe te mando el mmm.",
        "Escribe la semana que viene hacemos el, este.",
        "Type we need to talk about the, um.",
        "Type I will send you the, ah.",
    ] {
        assert!(is_unfinished(said), "{said}");
        assert_eq!(recognize(said, &LIVE), None, "{said}");
    }
    for said in [
        "Escribe mañana no puedo ir.",
        "Escribe nos vemos a la una.",
        "¿Para quién es el té?",
        "Creo que sí.",
        "Es para ti.",
        "Se lo doy a él.",
        "Quiero este.",
        "Para.",
        "Vale, para.",
        "What is it for?",
        "Zoom in.",
        "",
        "…",
    ] {
        assert!(!is_unfinished(said), "{said}");
    }
}

/// They stopped in the middle, and the speech model wrote a mark there.
#[test]
fn a_text_with_a_break_in_it_is_for_the_model() {
    assert_for_the_model(&[
        "Escribe tenemos que subir el. Pricing en enero.",
        "Escribe tenemos que subir el, pricing en enero.",
        "Escribe estoy con un... Proveedor, dame un rato.",
        "Escribe lo vemos él. Lunes con calma.",
        "Escribe la semana que viene hacemos el, este, launch de la app.",
        "Type we should ship it on Monday or. Tuesday.",
        "Type I will send you the, invoice tomorrow.",
        "Type the new version is, ah, almost ready.",
    ]);
    assert_typed(&[
        (
            "Escribe no voy porque, la verdad, estoy cansado.",
            "no voy porque, la verdad, estoy cansado",
        ),
        (
            "Escribe este viernes no puedo, es para él. Mañana hablamos.",
            "este viernes no puedo, es para él. Mañana hablamos.",
        ),
    ]);
}
