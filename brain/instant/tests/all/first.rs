//! Longer requests that begin with opening an app: whether that runs at once,
//! while a model reads all of it. A step too early is much worse than none.

use freefall_instant::{Intent, Situation, first_step};
use freefall_kernel::Platform;
use freefall_text::unicode::without_marks;

const ASKED: Situation = Situation {
    platform: Platform::Macos,
    app: Some("Google Chrome"),
    now: 100.0,
    last: None,
    overheard: false,
    open: &[],
    apps: &[],
};
const LIVE: Situation = Situation {
    overheard: true,
    ..ASKED
};

/// What the user has. Only the app knows that, and the brain asks it.
const APPS: &str = "safari|notas|notes|slack|spotify|calendario|calendar|mail|whatsapp|chrome|google chrome|\
                    recordatorios|reminders|fotos|photos|mapas|maps|calculadora|calculator|terminal|musica|music|\
                    notion|figma|numbers|mensajes|messages|zoom|discord|excel|reloj|clock|telegram|chatgpt|xcode|\
                    cursor|word|keynote|contactos|contacts|linear|finder|facetime|visual studio code|\
                    monitor de actividad|activity monitor|tiempo|weather|teams|podcasts|libros|books|traductor";

/// The name of the app that opens at once.
fn at_once(said: &str, situation: &Situation) -> Option<String> {
    let is_there = |name: &String| APPS.split('|').any(|app| app == without_marks(&name.to_lowercase()));
    match first_step(said, situation)? {
        Intent::Open(name) => Some(name).filter(is_there),
        _ => None,
    }
}

fn assert_at_once(situations: &[Situation], table: &[(&str, &[&str])]) {
    let mut wrong = vec![];
    for situation in situations {
        for (name, texts) in table {
            let is_it = |said: &&&str| at_once(said, situation).as_deref() == Some(*name);
            let missed = texts.iter().filter(|said| !is_it(said));
            wrong.extend(missed.map(|said| format!("{said} (overheard: {})", situation.overheard)));
        }
    }
    assert!(wrong.is_empty(), "not at once:\n{}", wrong.join("\n"));
}

/// They are for the model, from the first word.
fn assert_whole(situations: &[Situation], texts: &[&str]) {
    let mut wrong = vec![];
    for situation in situations {
        for said in texts {
            wrong.extend(at_once(said, situation).map(|name| format!("{said} -> {name}")));
        }
    }
    assert!(wrong.is_empty(), "too early:\n{}", wrong.join("\n"));
}

#[test]
fn an_app_opens_while_a_model_reads_the_rest() {
    assert_at_once(
        &[ASKED, LIVE],
        &[
            (
                "Safari",
                &[
                    "Abre Safari y busca vuelos a Roma.",
                    "Abre Safari y busca hoteles en Lisboa para el puente de mayo.",
                    "Abre Safari y busca el mejor hotel de Lisboa.",
                    "Abre Safari, busca el tiempo en Madrid y dime si va a llover.",
                    "Abre Safari, y busca hoteles en Lisboa.",
                    "Abre Safari y luego busca hoteles en Lisboa.",
                    "Abre Safari y después ve a la web de El País.",
                    "Abre Safari. Busca vuelos a Roma.",
                    "Abre Safari y ve a la web de Renfe.",
                    "Abre Safari y abre una pestaña privada.",
                    "Abre Safari e inicia sesión en Gmail.",
                    "Abre Safari y dime qué noticias hay.",
                    "Abre Safari y descarga la última versión de Blender.",
                    "Abre Safari y pon el partido del Madrid.",
                    "Abre Safari y entra en mi cuenta de Iberia.",
                    "Abre Safari y búscame un fontanero en Getafe.",
                    "Vale, abre Safari y busca vuelos a Roma.",
                    "Oye, abre Safari y busca vuelos a Roma, por favor.",
                    "Open Safari and search for flights to Rome.",
                    "Open Safari, and look up the weather in Madrid.",
                    "Open Safari and then go to the BBC website.",
                    "Open Safari, then search for a plumber in Leeds.",
                    "Open Safari and tell me the news.",
                    "Open Safari and find a cheap hotel in Lisbon.",
                    "Please open Safari and go to bbc.co.uk.",
                ],
            ),
            ("safari", &["abre safari y busca vuelos a roma"]),
            (
                "Notas",
                &[
                    "Abre Notas y apunta que mañana llega Ana.",
                    "Abre Notas y apunta que si llueve no vamos.",
                    "Abre Notas y apunta: comprar pilas.",
                    "Abre Notas y busca la receta de la tortilla.",
                    "Abre Notas y crea una nota nueva.",
                    "Por favor, abre Notas y crea una nota nueva.",
                    "Abre Notas, crea una nota y escribe la lista de la compra.",
                    "Abre Notas y léeme la última.",
                    "Abre la aplicación Notas y añade leche a la lista de la compra.",
                ],
            ),
            (
                "Notes",
                &[
                    "Open Notes and write that Ana arrives tomorrow.",
                    "Open Notes and create a new note.",
                    "Open Notes and make a list of things to pack.",
                    "Open the Notes app and add milk to the shopping list.",
                    "Open Notes and note that the rent is due on Friday.",
                    "Abre Notes y apunta que mañana llega Ana.",
                ],
            ),
            (
                "Slack",
                &[
                    "Abre Slack y dile a Marta que llego tarde.",
                    "Abre Slack y dile a Ana que esta tarde no puedo.",
                    "Abre Slack, busca el canal de ventas y dime qué hay nuevo.",
                    "Abre Slack y mira si me ha escrito Ana.",
                    "Abre Slack y dime si hay algo nuevo.",
                    "Abre Slack y pregunta en general quién viene a comer.",
                    "Open Slack and tell Marta I'm running late.",
                    "Open Slack and tell Ana that I'm running late.",
                    "Open Slack and check if Ana has replied.",
                    "Hey, open Slack and see if there is anything new.",
                ],
            ),
            (
                "Spotify",
                &[
                    "Abre Spotify y pon música tranquila.",
                    "Abre Spotify y pon algo de jazz.",
                    "Abre Spotify y pon la lista de correr.",
                    "Abre Spotify y reproduce el podcast de ayer.",
                    "Oye, ábreme Spotify y ponme algo de jazz.",
                    "Abre el Spotify y pon el último disco de Rosalía.",
                    "Open Spotify and play some jazz.",
                    "Open Spotify and play my running playlist.",
                ],
            ),
            (
                "Calendario",
                &[
                    "Abre Calendario y dime qué tengo mañana.",
                    "Abre Calendario y dime lo que tengo mañana.",
                    "Abre Calendario y crea un evento el jueves a las cinco con Ana.",
                    "Abre Calendario y pon una reunión mañana a las nueve.",
                ],
            ),
            (
                "Calendar",
                &[
                    "Open Calendar and tell me what I have tomorrow.",
                    "Open Calendar and create an event on Thursday at five with Ana.",
                    "Open Calendar and schedule a call with Laura for tomorrow at ten.",
                ],
            ),
            (
                "Mail",
                &[
                    "Abre Mail y busca la factura de junio.",
                    "Abre Mail y contesta a Laura que sí.",
                    "Abre Mail y redacta un correo para el banco.",
                    "Abre Mail y mira si ha contestado el abogado.",
                    "Abre Mail y archiva el boletín de ayer.",
                    "Abre Mail y manda un correo a Pablo diciendo que llego el lunes.",
                    "Abre Mail y envía un mensaje a mi hermana.",
                    "Open Mail and find the invoice from June.",
                    "Open Mail, find the last email from Laura and read it to me.",
                    "Open Mail and send an email to Pablo saying I arrive on Monday.",
                    "Open Mail and write to the bank.",
                    "Open Mail and accept the invitation from Meredith.",
                ],
            ),
            (
                "WhatsApp",
                &[
                    "Abre WhatsApp y escribe a mi madre que llego a las nueve.",
                    "Abre WhatsApp y mándale un mensaje a Pablo.",
                    "Abre WhatsApp y dile a Jorge que ya voy.",
                    "Open WhatsApp and send Ana a message.",
                    "Open WhatsApp and text my sister that I'm on my way.",
                ],
            ),
            (
                "Chrome",
                &["Abre Chrome y entra en YouTube.", "Open Chrome and go to YouTube."],
            ),
            ("Google Chrome", &["Abre Google Chrome y busca vuelos a Roma."]),
            (
                "Visual Studio Code",
                &["Abre Visual Studio Code y busca dónde está la función de login."],
            ),
            (
                "Monitor de Actividad",
                &["Abre Monitor de Actividad y dime qué gasta más."],
            ),
            (
                "Recordatorios",
                &[
                    "Abre Recordatorios y añade comprar leche.",
                    "Abre Recordatorios y léeme lo que tengo para hoy.",
                    "Abre Recordatorios y recuérdame llamar a Ana mañana a las diez.",
                ],
            ),
            (
                "Reminders",
                &[
                    "Open Reminders and add buy milk.",
                    "Open Reminders and remind me to call Ana tomorrow at ten.",
                ],
            ),
            (
                "Mapas",
                &[
                    "Abre Mapas y busca una farmacia cerca de aquí.",
                    "Abre Mapas y dime cuánto tardo en llegar a Toledo.",
                ],
            ),
            ("Maps", &["Open Maps and find a pharmacy near here."]),
            ("Calculadora", &["Abre Calculadora y multiplica 38 por 12."]),
            ("Calculator", &["Open Calculator and multiply 38 by 12."]),
            (
                "Terminal",
                &["Abre Terminal y ejecuta npm test.", "Open Terminal and run npm test."],
            ),
            ("Fotos", &["Abre Fotos y enséñame las de Lisboa."]),
            ("Photos", &["Open Photos and show me the ones from Lisbon."]),
            ("Reloj", &["Abre Reloj y pon una alarma a las siete."]),
            ("Clock", &["Open Clock and set an alarm for seven."]),
            (
                "Notion",
                &[
                    "Abre Notion, por favor, y busca las notas de ayer.",
                    "Open Notion and make a page called Ideas.",
                ],
            ),
            (
                "Figma",
                &[
                    "Abre Figma y déjale un comentario a Joaquín.",
                    "Open Figma and show me the file called Harbour.",
                ],
            ),
            (
                "Zoom",
                &[
                    "Abre Zoom y únete a la reunión de las diez.",
                    "Open Zoom and join the ten o'clock meeting.",
                ],
            ),
            (
                "Discord",
                &[
                    "Abre Discord y entra en el canal general.",
                    "Open Discord and join the general channel.",
                ],
            ),
            ("Excel", &["Abre Excel y crea una tabla con los gastos del mes."]),
            (
                "Word",
                &[
                    "Abre Word y escribe una carta de presentación.",
                    "Open Word and write a cover letter.",
                ],
            ),
            (
                "Keynote",
                &["Abre Keynote y crea una presentación con tres diapositivas."],
            ),
            ("Telegram", &["Abre Telegram y dile a Jorge que me llame."]),
            (
                "ChatGPT",
                &[
                    "Abre ChatGPT y pregúntale cuántos habitantes tiene Perú.",
                    "Open ChatGPT and ask how many people live in Peru.",
                ],
            ),
            ("Contactos", &["Abre Contactos y busca el teléfono de Luis."]),
            ("Linear", &["Abre Linear y crea una tarea para arreglar el login."]),
            (
                "Finder",
                &[
                    "Abre Finder y entra en Descargas.",
                    "Abre el Finder y busca el contrato de alquiler.",
                    "Open Finder and go to Downloads.",
                ],
            ),
            (
                "FaceTime",
                &["Abre FaceTime y llama a mi madre.", "Open FaceTime and call my mother."],
            ),
            ("Podcasts", &["Abre Podcasts y pon el último de Carne Cruda."]),
        ],
    );
}

/// An open microphone hears it said to somebody else, too.
#[test]
fn a_question_and_an_article_are_enough_with_the_talk_keys() {
    let table: &[(&str, &[&str])] = &[
        (
            "Safari",
            &[
                "¿Puedes abrir Safari y buscar vuelos a Roma?",
                "¿Me abres Safari y buscas vuelos a Roma?",
                "Can you open Safari and search for flights to Rome?",
            ],
        ),
        ("Spotify", &["¿Me abres Spotify y me pones algo de jazz?"]),
        ("calendario", &["Abre el calendario y dime qué tengo mañana."]),
        ("calculadora", &["Abre la calculadora y multiplica 38 por 12."]),
        ("terminal", &["Open the terminal and run npm test."]),
        ("mensajes", &["Abre los mensajes y léeme el último de Ana."]),
    ];
    assert_at_once(&[ASKED], table);
    let texts: Vec<&str> = table.iter().flat_map(|(_, texts)| texts.iter().copied()).collect();
    assert_whole(&[LIVE], &texts);
}

#[test]
fn what_they_turn_around_waits_for_the_model() {
    assert_whole(
        &[ASKED, LIVE],
        &[
            "Abre Safari no, Chrome.",
            "Abre Safari, no, Chrome.",
            "Abre Safari, no, abre Chrome.",
            "Abre Safari, no, mejor abre Chrome.",
            "Abre Safari, digo Chrome.",
            "Abre Safari, digo, abre Chrome.",
            "Abre Safari, perdón, abre Chrome.",
            "Abre Safari o Chrome, el que esté abierto.",
            "Abre Safari o abre Chrome.",
            "Abre Safari y no, mejor abre Chrome.",
            "Abre Safari y busca vuelos, no, mejor abre Chrome.",
            "Abre Safari y busca vuelos no mejor abre Chrome",
            "Abre Safari y busca vuelos, o mejor en Chrome.",
            "Abre Safari y busca vuelos, bueno, mejor abre Chrome.",
            "Abre Safari y busca vuelos, perdón, abre Chrome.",
            "Abre Safari y busca vuelos, no, abre Chrome.",
            "Abre Safari y busca vuelos no abre Chrome",
            "Abre Safari y busca vuelos en Chrome mejor.",
            "Abre Safari y busca vuelos, quiero decir, en Chrome.",
            "Abre Safari y busca vuelos pero en Chrome.",
            "Abre Safari y nada, déjalo.",
            "Abre Safari y busca vuelos, nada, olvídalo.",
            "Abre Safari y olvídalo.",
            "Abre Slack, bueno, abre WhatsApp.",
            "Abre Notas, espera, abre Recordatorios.",
            "Abre Safari, quiero decir, abre Chrome.",
            "Abre Safari en vez de Chrome y busca vuelos.",
            "Abre Safari y busca vuelos en vez de abrir Chrome.",
            "Open Safari no wait Chrome.",
            "Open Safari, no, open Chrome.",
            "Open Safari, sorry, open Chrome.",
            "Open Safari, I mean, open Chrome.",
            "Open Safari, actually open Chrome.",
            "Open Safari, actually, open Chrome.",
            "Open Safari and never mind.",
            "Open Safari or Chrome.",
            "Open Safari or open Chrome.",
            "Open Slack, scratch that, open WhatsApp.",
            "Open Safari and search for flights, actually use Chrome instead.",
            "Open Safari and search for flights, no, use Chrome.",
            "Open Safari and search for flights, or better, open Chrome.",
            "Open Safari and search for flights but in Chrome.",
            "Open Safari and search for flights, wait, open Chrome.",
            "Open Safari and search for flights, never mind.",
            "abre recordatorios y añade leche o añádela sin abrir nada",
            "abre recordatorios y añade leche o si puedes añádela tú",
            "abre reloj y pon un temporizador de doce minutos o puedes ponerlo tú directamente",
            "abre mapas y busca la clínica pensándolo bien mándame solo la dirección",
            "abre safari y busca vuelos a roma he cambiado de idea",
            "abre slack y dile a ana que voy no no le digas nada",
            "abre tiempo y dime si va a llover o dímelo tú",
            "Abre Tiempo y dime si va a llover, aunque me lo puedes decir sin abrirlo.",
            "Abre Notas y dime si apunté lo del dentista, si no, apúntalo en Recordatorios.",
            "Abre Spotify y pon jazz, es broma.",
            "Abre Safari y busca vuelos a Roma, que Chrome tiene mis contraseñas.",
            "Abre Safari y busca vuelos a Roma, o sea en Chrome.",
            "abre safari y busca vuelos a roma no hace falta que lo abras",
            "Abre Notas y no apuntes nada.",
            "Abre Safari y busca vuelos, qué va, abre Chrome.",
            "open reminders and add milk, or just add it without opening anything",
            "open clock and set a timer for twelve minutes, or can you just set it without opening it",
            "open maps and get directions to the Harbourview clinic, on second thought just send the address to my phone",
            "open reminders and add milk or just add it yourself",
            "open clock and set a timer for twelve minutes or can you do that without it",
            "open maps and get directions to the clinic on second thought send me the address",
            "open notes and add milk without actually opening it",
            "open safari and search for flights i changed my mind",
            "open slack and tell ana i'm late no don't tell her",
            "open safari and search for flights make that chrome",
            "Open Calendar and tell me what I have tomorrow, or you can just tell me.",
            "Open Safari and search for flights, although Chrome has my passwords.",
            "Open Safari and search for flights, hold on, I'm in a meeting.",
            "Open Spotify and play some jazz, just kidding.",
            "Open Notes and add milk to the list, if not just remember it.",
            "Open Safari and search for flights, the other browser.",
            "Open Reminders and add milk, there is no need to open it.",
        ],
    );
}

#[test]
fn what_hangs_on_a_condition_or_a_time_waits_for_the_model() {
    assert_whole(
        &[ASKED, LIVE],
        &[
            "Abre Safari cuando termine.",
            "Abre Safari cuando termine y busca vuelos.",
            "Abre Safari cuando termine la descarga y busca vuelos.",
            "Abre Safari y busca vuelos cuando termine la descarga.",
            "Abre Notas si hay algo de Ana.",
            "Abre Notas si hay algo de Ana y léemelo.",
            "Abre Notas y crea una nota si hay algo de Ana.",
            "Abre Slack en cinco minutos y dile a Ana que voy.",
            "Abre Safari en cuanto acabe esto y busca vuelos.",
            "Abre Safari y busca vuelos en cinco minutos.",
            "Abre Safari y busca vuelos dentro de media hora.",
            "Abre Spotify y pon jazz a las ocho.",
            "Abre Spotify y pon jazz mañana a las ocho.",
            "Abre Spotify y pon música cuando termine la descarga.",
            "Abre Spotify y pon jazz dentro de diez minutos.",
            "Abre Spotify y pon jazz esta noche.",
            "Abre Safari mañana a las ocho y compra las entradas.",
            "Abre Safari y descarga el informe esta noche.",
            "Abre Safari y descarga el informe luego.",
            "Abre Safari luego, ahora pon algo de música.",
            "Abre Safari luego y ahora pon algo de música.",
            "Abre Safari después y ahora busca vuelos.",
            "Abre Safari. Luego. Ahora busca vuelos.",
            "Abre Safari luego busca vuelos.",
            "Cuando termine la descarga abre Safari y busca vuelos.",
            "Cuando termine la descarga, abre Safari y busca vuelos.",
            "A las ocho abre Spotify y pon jazz.",
            "Si hay algo de Ana abre Notas y apúntalo.",
            "Si hay algo de Ana, abre Notas y apunta la hora.",
            "Mañana abre Slack y dile a Ana que voy.",
            "Open Safari when it's done.",
            "Open Safari when it's done and search for flights.",
            "Open Safari and search for flights when the download is done.",
            "Open Notes if there is anything from Ana.",
            "Open Slack in five minutes and tell Ana I'm coming.",
            "Open Safari and search for flights in five minutes.",
            "Open Safari later, now play some music.",
            "Open Spotify and play jazz at eight.",
            "Open Spotify and play music when the download finishes.",
            "Open Spotify and play something in ten minutes.",
            "Open Spotify and play some jazz tonight.",
            "When the download finishes, open Safari and search for flights.",
            "If Ana has written, open Notes and add the time.",
            "Open Safari once the update is done and go to YouTube.",
            "Tomorrow open Slack and tell Ana I'm coming.",
            "abre Zoom y entra en la reunión de Nerea, que empieza a las cuatro, no antes",
            "abre zoom y entra en la reunión de nerea que empieza a las cuatro no antes",
            "Abre Zoom y entra en la reunión de Nerea a las cuatro.",
            "Abre Zoom y únete cinco minutos antes de la reunión.",
            "Abre Slack y avisa a Ana a las cuatro.",
            "Abre Slack y avisa a Ana a las 16:00.",
            "Abre Slack y dile a Ana mañana que no voy.",
            "Abre Slack y avisa al equipo cuando acabe la reunión.",
            "Abre Slack y dile a Ana que ya está cuando termine la descarga.",
            "Abre Mail y escribe a Ana si no ha contestado.",
            "Abre Mail y contesta a Ana el lunes.",
            "Abre Safari y compra las entradas mañana a las diez.",
            "Abre Safari y descarga el informe al acabar la reunión.",
            "Abre Word y escribe el informe esta noche.",
            "Abre Spotify y pon jazz más tarde.",
            "Abre Spotify y pon jazz a partir de las ocho.",
            "Abre Spotify y pon jazz por la noche.",
            "Abre Slack y dile a Ana que voy, todavía no.",
            "Abre Reloj y pon un temporizador cuando meta la pasta.",
            "Open Zoom and join Nerea's meeting at four.",
            "Open Zoom and join the meeting, not before four.",
            "Open Zoom and join five minutes before the meeting.",
            "Open Slack and message Ana at four.",
            "Open Slack and tell Ana tomorrow that I'm not coming.",
            "Open Slack and tell the team I'm out once the meeting ends.",
            "Open Slack and tell Ana it is done when the download finishes.",
            "Open Slack and tell Ana I'm coming, not yet.",
            "Open Messages and text Ana if it rains.",
            "Open Mail and reply to Ana on Monday.",
            "Open Safari and buy the tickets tomorrow at ten.",
            "Open Safari and check the score if the match has started.",
            "Open Word and write the report tonight.",
            "Open Spotify and play some jazz in a bit.",
            "Open Clock and start the timer in five minutes.",
            "open Zoom and join the standup which I'm now hearing has been pushed to three",
            "Open Zoom and join the call that Priya moved to three.",
            "Open Zoom and join the standup whose start has been pushed to three.",
            "Open Safari and buy the tickets which go on sale at noon.",
            "Abre Zoom y entra en la reunión que han pasado a las tres.",
            "Abre Safari y compra las entradas que salen a la venta el viernes.",
        ],
    );
}

/// They mean it for now. The words alone do not say so, and it is only slower.
#[test]
fn what_could_also_put_it_off_waits_for_the_model() {
    assert_whole(
        &[ASKED, LIVE],
        &[
            "Abre Slack y dile a Ana que me llame cuando pueda.",
            "Open Telegram and tell Jorge to call me when he can.",
            "Abre Safari y busca vuelos a Roma el viernes.",
            "Open Safari and book a table on Saturday at nine.",
            "Abre Safari y busca un fontanero que abra hoy.",
            "Open Maps and find a café that has wifi.",
            "Abre Notas y apunta la lista de la compra: leche, pan y huevos.",
            "Abre Spotify y pon algo tranquilo, que estoy estudiando.",
            // A sign alone is read as a dash.
            "Abre Calculadora y calcula el 21 % de 340.",
        ],
    );
}

/// It is about what they are told or asked, or about the thing.
#[test]
fn a_time_an_if_or_a_no_can_be_no_reason_to_wait() {
    assert_at_once(
        &[ASKED, LIVE],
        &[
            (
                "Safari",
                &[
                    "Abre Safari y busca vuelos para mañana.",
                    "Abre Safari y busca un restaurante para el viernes.",
                    "Open Safari and find a hotel for tonight.",
                    "Open Safari and find out when the shop closes tomorrow.",
                    "Open Safari and find out which shops open tomorrow.",
                    "Open Safari and search for how to boil an egg.",
                    "Abre Safari y busca cómo quitar una mancha de vino.",
                    "Open Safari and search for hotels or hostels in Rome.",
                ],
            ),
            (
                "Slack",
                &[
                    "Abre Slack y dile a Ana que no puedo ir a las cuatro.",
                    "Abre Slack y pregunta a Ana si viene a las cuatro.",
                    "Open Slack and tell Ana that I can't make it at four.",
                    "Open Slack and tell Ana I can't make it at four.",
                    "Open Slack and ask Ana if she is coming at four.",
                    "Open Slack and let me know if Ana has replied.",
                ],
            ),
            ("Mail", &["Open Mail and tell me when the flight leaves tomorrow."]),
            ("Spotify", &["Abre Spotify y pon jazz o algo así."]),
            (
                "Reloj",
                &[
                    "Abre Reloj y pon el despertador a las siete.",
                    "Abre Reloj y pon un temporizador de doce minutos.",
                ],
            ),
            ("Clock", &["Open Clock and set a timer for twelve minutes."]),
            (
                "Reminders",
                &["Open Reminders and remind me tomorrow at nine to call Ana."],
            ),
            ("Zoom", &["Abre Zoom y entra en la reunión de las cuatro."]),
        ],
    );
}

/// The app that opens would cover it.
#[test]
fn what_is_about_the_screen_as_it_is_now_waits_for_the_model() {
    assert_whole(
        &[ASKED, LIVE],
        &[
            "Abre Notas y pega esto.",
            "Abre Notas y apunta esto.",
            "Abre Notas y escribe esto que tengo aquí.",
            "Abre Mail y manda esto a Ana.",
            "Abre Slack y comparte esta página con Marta.",
            "Abre Mail y envíaselo a Ana.",
            "Abre Slack y mándaselo a Marta.",
            "Abre Slack, busca a Marta y mándaselo.",
            "Abre Slack, busca a Marta y pégalo.",
            "Abre ChatGPT y pregúntale qué significa esto.",
            "Abre Notas y guarda lo que tengo seleccionado.",
            "Abre Notas y apunta lo que pone aquí.",
            "Abre Notas y apunta lo que pone.",
            "Abre Notas y guarda lo que tengo delante.",
            "Abre Notas y apunta el número que sale en pantalla.",
            "Abre Safari y busca esta palabra.",
            "Abre Safari y busca la palabra seleccionada.",
            "Abre Finder y mueve este archivo al escritorio.",
            "Abre Slack y cierra esta ventana.",
            "Abre Slack y cierra la ventana.",
            "Abre Traductor y traduce la selección.",
            "Abre Mail y adjunta el documento que tengo abierto.",
            "Abre Mail y manda el documento a Ana.",
            "Abre Mail y envía la factura a Pablo.",
            "Abre Mail y manda a Ana el documento.",
            "Abre Notas y copia el texto.",
            "Abre Notas y pega el texto.",
            "Abre Notas y guárdalo.",
            "Abre Notas y apúntalo.",
            "Abre Notas y apunta eso.",
            "Abre Spotify y ponla otra vez.",
            "Open Notes and paste this.",
            "Open Notes and write this down.",
            "Open Notes and write that down.",
            "Open Notes and write it down.",
            "Open Notes and paste that.",
            "Open Slack and send it to Ana.",
            "Open Slack, find Ana and send it to her.",
            "Open Slack and send that to Ana.",
            "Open Mail and send this page to Ana.",
            "Open Mail and send the document to Ana.",
            "Open ChatGPT and ask what this means.",
            "Open Notes and save the selected text.",
            "Open Slack and share what's on my screen.",
            "Open Safari and search for this word.",
            "Open Safari and search for that.",
            "Open Notes and copy it there.",
            "Open Notes and paste the text.",
            "Open Slack and close this window.",
            "Open Slack and close the window.",
            "Open Mail and attach the document I have open.",
            "Open Mail and send Ana the document I have open.",
            "Abre Notas y apunta el número que sale ahí.",
            "Abre Notas y apunta la dirección.",
            "Abre Slack y dile a Ana el código.",
            "Abre Notas y guarda la página actual.",
            "Abre Slack y mándale a Ana un resumen de la página en la que estoy.",
            "Open Notes and write down the number shown there.",
            "Open Notes and write the address down.",
            "Open Notes and write a summary of the current page.",
            "Open Slack and send Ana a link to the page I'm on.",
            "Open Mail and answer the email I've got open.",
        ],
    );
}

#[test]
fn what_comes_before_it_waits_for_the_model() {
    assert_whole(
        &[ASKED, LIVE],
        &[
            "Abre Slack, pero antes guarda el documento.",
            "Abre Slack y antes guarda el documento.",
            "Abre Slack y dile a Ana que voy, pero antes cierra Safari.",
            "Abre Slack y dile a Ana que voy, y antes cierra Safari.",
            "Abre Slack y primero guarda lo que estoy haciendo.",
            "Open Slack, but first save the document.",
            "Open Slack and before that save the file.",
            "Open Slack and tell Ana I'm coming, but first close Safari.",
            "Open Slack and first save the document.",
            "Busca vuelos y abre Safari.",
            "Cierra Safari y abre Chrome.",
            "Sube el volumen y abre Spotify.",
            "Guarda el documento, abre Slack y dile a Ana que ya está.",
            "Save the document, open Slack and tell Ana it's done.",
            "Escribe hola, abre Slack y dile a Ana que ya está.",
        ],
    );
}

#[test]
fn what_is_no_order_to_open_an_app_waits_for_the_model() {
    assert_whole(
        &[ASKED, LIVE],
        &[
            // One name, or two: nobody knows which.
            "Abre Safari y Chrome.",
            "Abre Safari y Notas y ponlos uno al lado del otro.",
            "Abre Fotos y vídeos.",
            "Abre Buscar y reemplazar.",
            "Open Find and Replace.",
            "Open Health and Fitness.",
            "Open Photos and Videos.",
            // A thing, and no app.
            "Abre el último correo y contéstale que sí.",
            "Abre el documento del contrato y dime cuánto pago.",
            "Abre la puerta y mira quién es.",
            "Abre un correo nuevo y escribe a Ana.",
            "Abre una pestaña y busca vuelos.",
            "Abre el correo de Ana y contesta que sí.",
            "Abre Photoshop y crea un documento nuevo.",
            "Abre Safari en modo privado y busca vuelos.",
            "Abre dos ventanas de Safari y busca vuelos en las dos.",
            "Open the last email and reply that I agree.",
            "Open a new tab and search for flights.",
            "Open the door and see who it is.",
            // Nothing is asked for but that, or nobody asks.
            "Abre Safari.",
            "Abre Safari y",
            "Abre Safari y…",
            "Abre Safari y te cuento.",
            "Abre Slack y verás lo que ha puesto Marta.",
            "Open Safari and",
            "Open Safari and you will see.",
            "No abras Safari y busca vuelos en Chrome.",
            "Don't open Safari and search for flights in Chrome.",
            "Abre Safari y no busques nada.",
            "Open Safari and don't search for anything.",
            "Dile a Ana que abra Safari y busque vuelos.",
            "Tell Ana to open Safari and search for flights.",
            "Explícame cómo se abre Safari y se busca un vuelo.",
            "¿Quién abre Slack y quién abre Teams?",
            "Marta abre Safari y busca vuelos.",
            "Escribe abre Safari y busca vuelos.",
            "Type open Safari and search for flights.",
        ],
    );
}

#[test]
fn other_systems_open_nothing_by_name() {
    let windows = Situation {
        platform: Platform::Windows,
        ..ASKED
    };
    assert_whole(&[windows], &["Open Safari and search for flights to Rome."]);
}
