//! What somebody says while the microphone is open, as a speech model writes
//! it: some of it is an order, and much of it is not.

use freefall_instant::{Last, Situation, recognize};
use freefall_kernel::{Frame, Platform};
use freefall_lines::testing::line as command;

pub const LIVE: Situation = Situation {
    platform: Platform::Macos,
    app: Some("Google Chrome"),
    now: 100.0,
    last: None,
    overheard: true,
    open: &[],
    apps: &[],
};

fn line_in(situation: Situation, text: &str) -> Option<String> {
    let intent = recognize(text, &situation)?;
    let lines = intent.lines(&Frame::new([], 1280, 800, 0.0), None).unwrap();
    Some(lines.join("\n"))
}

/// Each line, and all the ways to ask for it.
pub fn assert_orders(situation: Situation, table: &[(&str, &[&str])]) {
    for (line, texts) in table {
        for text in *texts {
            assert_eq!(line_in(situation.clone(), text).as_deref(), Some(*line), "{text:?}");
        }
    }
}

pub fn assert_for_the_model(situation: Situation, texts: &[&str]) {
    for text in texts {
        assert_eq!(recognize(text, &situation), None, "{text:?}");
    }
}

/// Three seconds after that line ran.
pub fn after(line: &str) -> Situation<'static> {
    let last = Last::of(&command(line), LIVE.now - 3.0);
    Situation { last, ..LIVE }
}

#[test]
fn an_app_opens_by_its_name() {
    assert_orders(
        LIVE,
        &[
            (
                "open \"Safari\"",
                &["Abre Safari.", "Ábreme Safari", "Open Safari.", "Vale. Abre Safari."],
            ),
            (
                "open \"Slack\"",
                &[
                    "Ábreme Slack",
                    "Oye, abre Slack, porfa.",
                    "Venga, abre Slack.",
                    "Okay, open Slack, please.",
                    "Open Slack, thanks.",
                ],
            ),
            ("open \"Notion\"", &["Open Notion", "Abre Notion."]),
            ("open \"Spotify\"", &["Abre el Spotify.", "Ábreme el Spotify"]),
            ("open \"App Store\"", &["Open the App Store.", "Abre la App Store."]),
            ("open \"App Cleaner\"", &["Open App Cleaner."]),
            ("open \"iTerm\"", &["Abre el iTerm."]),
            ("open \"Mail\"", &["Abre Mail.", "Open the Mail app."]),
            ("open \"Visual Studio Code\"", &["Abre Visual Studio Code."]),
            ("open \"reloj\"", &["Abre reloj."]),
            ("open \"Ajustes del Sistema\"", &["Abre Ajustes del Sistema."]),
            (
                "open \"ajustes de Bluetooth\"",
                &["Abre los ajustes de Bluetooth.", "Abre ajustes de Bluetooth."],
            ),
            ("open \"display settings\"", &["Open the display settings."]),
            // With the word for it, any name is one.
            (
                "open \"notas\"",
                &[
                    "Abre la app de notas.",
                    "Abre la app notas.",
                    "Abre la aplicación notas.",
                ],
            ),
            // An app may have the same name.
            ("open \"carpeta de descargas\"", &["Abre la carpeta de descargas."]),
            ("open \"carpeta Música\"", &["Abre la carpeta Música."]),
            ("open \"Música\"", &["Abre Música.", "Abre la app de Música."]),
            (
                "open \"Preview\"",
                &["Open the Preview app.", "Abre la app de Preview."],
            ),
            ("open \"https://google.com\"", &["Abre google.com."]),
            // Nobody may have one of that name. Then the words are for the model.
            ("open \"PDF\"", &["Abre el PDF."]),
        ],
    );
}

#[test]
fn the_tabs_and_pages_of_a_browser() {
    assert_orders(
        LIVE,
        &[
            (
                "press cmd+t",
                &[
                    "Nueva pestaña.",
                    "Abre una pestaña.",
                    "Abre una pestaña nueva.",
                    "Ábreme otra pestaña.",
                    "Abre un tab nuevo.",
                    "Open a new tab.",
                    "Open another tab.",
                ],
            ),
            (
                "press cmd+w",
                &[
                    "Cierra la pestaña.",
                    "Cierra esta pestaña, por favor.",
                    "Cierra el tab.",
                    "Close the tab.",
                    "Close this tab.",
                ],
            ),
            (
                "press control+tab",
                &[
                    "Siguiente pestaña.",
                    "Siguiente tab.",
                    "Ve a la siguiente pestaña.",
                    "Pasa a la pestaña siguiente.",
                    "Next tab.",
                    "Switch to the next tab.",
                ],
            ),
            (
                "press control+shift+tab",
                &[
                    "Pestaña anterior.",
                    "Tab anterior.",
                    "Vuelve a la pestaña anterior.",
                    "Previous tab.",
                ],
            ),
            (
                "press cmd+[",
                &[
                    "Atrás.",
                    "Vuelve atrás.",
                    "Ve para atrás.",
                    "Vuelve a la página anterior.",
                    "Go back.",
                    "Okay, go back.",
                ],
            ),
            ("press cmd+]", &["Ve hacia adelante.", "Go forward."]),
            (
                "press cmd+r",
                &["Recarga la página.", "Refresca la página.", "Reload the page."],
            ),
        ],
    );
    let elsewhere = Situation {
        app: Some("Slack"),
        ..LIVE
    };
    assert_for_the_model(
        elsewhere,
        &["Nueva pestaña.", "Cierra la pestaña.", "Atrás.", "Recarga."],
    );
}

#[test]
fn what_an_edit_menu_does() {
    assert_orders(
        LIVE,
        &[
            (
                "press cmd+z",
                &["Deshaz.", "Deshazlo.", "Deshaz eso.", "Undo.", "Undo that."],
            ),
            (
                "press cmd+c",
                &["Copia.", "Copia esto.", "Cópialo.", "Copy.", "Copy this."],
            ),
            (
                "press cmd+v",
                &["Pega.", "Pégalo.", "Pega esto.", "Paste.", "Paste it."],
            ),
            ("press cmd+a", &["Selecciona todo.", "Seleccionar todo.", "Select all."]),
        ],
    );
}

#[test]
fn return_is_pressed_when_they_say_so() {
    let said = [
        "Enter.",
        "Pulsa enter.",
        "Pulsa Enter, por favor.",
        "Vale, pulsa enter.",
        "Ahora pulsa enter.",
        "Pulsar enter.",
        "Púlsale a enter.",
        "Pulsa el enter.",
        "Pulsa la tecla enter.",
        "Pulsa intro.",
        "Presiona enter.",
        "Aprieta el intro.",
        "Haz enter.",
        "Dale a enter.",
        "Dale al enter.",
        "Dale al intro.",
        "Dale enter.",
        "Press enter.",
        "Press the enter key.",
        "Hit enter.",
        "Hit return.",
    ];
    // What the speech model makes of an English word within Spanish.
    let heard = [
        "Pool Center",
        "Pulse Enter.",
        "Pulse el Enter.",
        "Pulsa la Enter.",
        "Pulsa Entrero.",
        "Pulsa entero.",
        "Pulsa el entero.",
        "Dale al entero.",
        "Dale al entrer.",
    ];
    for app in [Some("Terminal"), Some("Google Chrome"), None] {
        let there = Situation { app, ..LIVE };
        assert_orders(there, &[("press return", &said), ("press return", &heard)]);
    }
    assert_for_the_model(
        LIVE,
        &[
            "Intro.",
            "Return.",
            "Entero.",
            "Entra.",
            "Center.",
            "Enter the password.",
            "Pulsa en otro.",
            "Pulsa el botón de enviar.",
            "Pulsa enter y cierra la ventana.",
            "Pulsa enter dos veces.",
            "No pulses enter.",
            "Dale a entender que no.",
            "Haz la intro.",
            "Press release.",
            "Press cmd+t.",
        ],
    );
    // They may go on: "press enter when it is done".
    assert!(!recognize("Pulsa enter.", &LIVE).unwrap().is_harmless());
}

#[test]
fn a_screenshot_is_one_that_the_user_keeps() {
    assert_orders(
        LIVE,
        &[(
            "press cmd+shift+3",
            &[
                "Haz una captura.",
                "Haz una captura de pantalla.",
                "Hazme una captura, por favor.",
                "Haz otra captura.",
                "Haz captura de pantalla.",
                "Haz una captura de toda la pantalla.",
                "Haz una captura de pantalla completa.",
                "Vale, haz una captura de la pantalla.",
                "Saca una captura.",
                "Captura la pantalla.",
                "Capturar pantalla.",
                "Captura de pantalla.",
                "Captura esto.",
                "Hazme un pantallazo.",
                "Haz un pantallazo de esto.",
                "Sácame un pantallazo.",
                "Pantallazo.",
                "Haz un screenshot.",
                "Hazme un screenshot de la pantalla.",
                "Hazle una foto a la pantalla.",
                "Take a screenshot.",
                "Take a screenshot, please.",
                "Take another screenshot.",
                "Take a screenshot of the whole screen.",
                "Take a screen shot.",
                "Screenshot.",
                "Screenshot this.",
                "Capture the screen.",
            ],
        )],
    );
    // Of a part, for somebody, or not one at all.
    assert_for_the_model(
        LIVE,
        &[
            "Haz una captura de esta ventana.",
            "Haz una captura de esta parte.",
            "Haz una captura y envíasela a Ana.",
            "Haz una captura de",
            "Abre la última captura.",
            "Captura el momento.",
            "Take a screenshot of this window.",
            "Take a screenshot and send it to Ana.",
            "Take a screenshot of",
            "Did you take a screenshot?",
            "Haz una foto.",
        ],
    );
}

#[test]
fn what_harms_nobody_need_not_wait() {
    let is_harmless = |text| recognize(text, &LIVE).unwrap().is_harmless();
    for text in [
        "Haz una captura.",
        "Siguiente canción.",
        "Más volumen.",
        "Abre Slack.",
        "Cierra los tooltips.",
    ] {
        assert!(is_harmless(text), "{text}");
    }
    for text in ["Cierra la pestaña.", "Copia.", "Deshaz."] {
        assert!(!is_harmless(text), "{text}");
    }
}

/// In a terminal, control+c stops the program that runs. The keys for the
/// sound go to nobody in Background, which is all that these systems offer, and
/// their programs open nothing.
#[test]
fn what_only_a_mac_does_is_for_the_model_elsewhere() {
    for platform in [Platform::Windows, Platform::Linux] {
        let there = Situation {
            platform,
            app: Some("Firefox"),
            ..LIVE
        };
        let words = [
            "Copia.",
            "Haz una captura.",
            "Pega.",
            "Select all.",
            "Siguiente canción.",
            "Pause.",
            "Mute.",
            "Sube el volumen.",
        ];
        assert_for_the_model(there.clone(), &words);
        assert_for_the_model(there.clone(), &["Abre Slack.", "Open Slack.", "Open example.com."]);
        // The model must not try that some other way.
        assert!(recognize("open javascript:alert(1)", &there).is_some());
        assert!(line_in(there, "Nueva pestaña.").is_some());
    }
}

#[test]
fn the_sound_the_music_and_the_brightness() {
    assert_orders(
        LIVE,
        &[
            (
                "press volumeup+volumeup",
                &[
                    "Sube el volumen.",
                    "Súbeme el volumen",
                    "Vale, sube el volumen.",
                    "Sube la música.",
                    "Más volumen.",
                    "Pon la música más alta.",
                    "Turn it up.",
                    "Turn the volume up.",
                    "Volume up.",
                    "Louder.",
                ],
            ),
            (
                "press volumeup",
                &[
                    "Sube un poco el volumen.",
                    "Sube el volumen un poco.",
                    "Sube un pelín la música.",
                    "Un poco más de volumen, por favor.",
                    "Turn it up a bit.",
                    "A little louder.",
                ],
            ),
            (
                "press volumedown+volumedown",
                &[
                    "Baja el volumen.",
                    "Baja la música.",
                    "Menos volumen.",
                    "Turn it down.",
                    "Quieter, please.",
                ],
            ),
            (
                "press volumedown",
                &["Baja el volumen un poquito.", "Turn the music down a little bit."],
            ),
            (
                "press mute",
                &[
                    "Mute.",
                    "Freefall, mute.",
                    "Silencia el sonido.",
                    "Quita el sonido.",
                    "Mute the sound.",
                    "Pon el Mac en silencio.",
                ],
            ),
            // Louder ends the silence, and softer makes it as loud as before.
            (
                "press volumeup+volumedown",
                &["Unmute.", "Activa el sonido.", "Vuelve a poner el sonido."],
            ),
            (
                "press playpause",
                &[
                    "Pausa.",
                    "Hey Freefall, can you pause?",
                    "Pausa la música.",
                    "Apaga la música.",
                    "Pause.",
                    "Pause the video.",
                    "Stop the music.",
                    "Reanuda la música.",
                    "Vuelve a poner la música.",
                    "Quita la pausa.",
                    "Resume the music.",
                ],
            ),
            (
                "press nexttrack",
                &[
                    "Siguiente canción.",
                    "Pon la siguiente canción.",
                    "Pasa a la siguiente canción.",
                    "Pasa de canción.",
                    "Cambia de canción.",
                    "Salta esta canción.",
                    "Pon otra canción.",
                    "Next song.",
                    "Skip this song.",
                    "Play the next track.",
                ],
            ),
            (
                "press previoustrack",
                &["Canción anterior.", "Vuelve a la canción anterior.", "Previous song."],
            ),
            (
                "press brightnessup+brightnessup",
                &[
                    "Sube el brillo.",
                    "Más brillo.",
                    "Sube el brillo de la pantalla.",
                    "Make the screen brighter.",
                ],
            ),
            (
                "press brightnessdown",
                &[
                    "Baja un poco el brillo.",
                    "Dim the screen a bit.",
                    "Turn down the brightness a little.",
                ],
            ),
        ],
    );
}

#[test]
fn a_page_scrolls_in_spanish() {
    assert_orders(
        LIVE,
        &[
            (
                "scroll 640 400 down",
                &[
                    "Baja.",
                    "Go down.",
                    "Haz scroll hacia abajo.",
                    "Haz scroll.",
                    "Scroll down.",
                    "Baja más.",
                    "Sigue bajando.",
                    "Keep scrolling.",
                    "Baja una página.",
                    "Página abajo.",
                ],
            ),
            (
                "scroll 640 400 up",
                &["Sube.", "Sube más.", "Scroll up.", "Sigue subiendo."],
            ),
            (
                "scroll 640 400 down 0.33",
                &[
                    "Baja un poco.",
                    "Baja un poquito.",
                    "Baja un poco más.",
                    "Scroll down a bit.",
                ],
            ),
            (
                "scroll 640 400 up 0.33",
                &["Sube un poco.", "Haz scroll hacia arriba un poco."],
            ),
            ("scroll 640 400 down 3", &["Baja tres veces.", "Scroll down a lot."]),
            ("scroll 640 400 up 2", &["Sube dos páginas.", "Sube 2 páginas."]),
            ("scroll 640 400 down 0.5", &["Baja media página."]),
        ],
    );
}

#[test]
fn right_after_an_order_a_word_is_enough() {
    assert_orders(
        after("press volumeup+volumeup"),
        &[
            (
                "press volumeup+volumeup",
                &["Más.", "Otra vez.", "Más alto.", "Súbelo.", "Again.", "More."],
            ),
            ("press volumeup", &["Un poco más.", "Sube un poco.", "A bit more."]),
            (
                "press volumedown+volumedown",
                &["Baja.", "Baja más.", "Más bajo.", "Bájalo.", "Sigue bajando."],
            ),
            (
                "press volumedown",
                &["Baja un poco.", "Baja un poco más.", "Un poco más bajo."],
            ),
        ],
    );
    assert_orders(
        after("press brightnessdown"),
        &[
            ("press brightnessdown+brightnessdown", &["Más.", "Baja."]),
            ("press brightnessup", &["Sube un poco."]),
        ],
    );
    assert_orders(
        after("press nexttrack"),
        &[
            (
                "press nexttrack",
                &["Otra.", "Siguiente.", "La siguiente.", "Next.", "Another one."],
            ),
            ("press previoustrack", &["La anterior.", "Anterior."]),
        ],
    );
    assert_orders(
        after("press playpause"),
        &[("press playpause", &["Play.", "Dale al play."])],
    );
    assert_orders(
        after("scroll 640 400 0 680"),
        &[
            ("scroll 640 400 0 680", &["Más.", "Otra vez.", "Sigue.", "Keep going."]),
            ("scroll 640 400 down", &["Baja.", "Baja más.", "Más abajo."]),
            ("scroll 640 400 down 0.33", &["Un poco más.", "Baja un poco."]),
            ("scroll 640 400 up", &["Sube.", "Más arriba."]),
        ],
    );
    // Now it is a file.
    assert_for_the_model(after("scroll 640 400 0 680"), &["Súbelo.", "Bájalo.", "Más alto."]);
    // Of the song, or of the page?
    for line in ["press nexttrack", "press mute", "press playpause"] {
        assert_for_the_model(
            after(line),
            &["Más.", "Más alto.", "Baja.", "Baja un poco.", "Sube más.", "Súbelo."],
        );
    }
    // One further, or this one from the start?
    assert_for_the_model(after("press nexttrack"), &["Otra vez.", "Again.", "Un poco más."]);
    assert_for_the_model(after("click 10 10"), &["Más.", "Otra vez.", "Más alto."]);
    let long_ago = Situation {
        last: Last::of(&command("press volumeup"), LIVE.now - 16.0),
        ..LIVE
    };
    let words = ["Más.", "Otra vez.", "Baja.", "Un poco más.", "Más alto."];
    let in_a_chat = Situation {
        app: Some("Slack"),
        ..long_ago.clone()
    };
    assert_for_the_model(in_a_chat, &words);
    // Then it is about the page.
    assert_orders(
        long_ago,
        &[
            ("scroll 640 400 down", &["Baja."]),
            ("scroll 640 400 down 0.33", &["Baja un poco."]),
        ],
    );
}

#[test]
fn what_was_written_goes_when_they_say_so() {
    let send = [
        "Envíalo.",
        "Vale, envíalo.",
        "Envíalo, por favor.",
        "Envíalo ya.",
        "Mándalo.",
        "Y mándalo ya.",
        "Dale a enviar.",
        "Send it.",
        "Okay, send it now.",
        // More may come after these.
        "Y envía.",
        "Enviar.",
        "Send.",
    ];
    assert_orders(after("type \"Hola\""), &[("press return", &send)]);
    let more = [
        "No lo envíes.",
        "No, envíalo mañana.",
        "Envíalo a Ana.",
        "Envíaselo a Ana.",
        "Envía el informe.",
        "Send it to Ana.",
        "Send the report.",
        "Okay, pause.",
        "Can you send it?",
        "¿Lo envías?",
    ];
    assert_for_the_model(after("type \"Hola\""), &more);
    // It has gone, or something else came after it.
    for line in ["type \"Hola\\n\"", "press return", "click 10 10", "open \"Slack\""] {
        assert_for_the_model(after(line), &send);
    }
    assert_for_the_model(LIVE, &send);
}

#[test]
fn a_page_goes_to_its_parts_and_its_ends() {
    assert_orders(
        LIVE,
        &[
            (
                "scroll 640 400 next section",
                &[
                    "Baja hasta la siguiente parte.",
                    "Baja a la siguiente sección.",
                    "Siguiente sección.",
                    "La siguiente parte.",
                    "Ve a la siguiente sección.",
                    "Baja al siguiente apartado.",
                    "Haz scroll hasta la siguiente sección.",
                    "Next section.",
                    "Go to the next section.",
                    "Scroll down to the next section.",
                ],
            ),
            (
                "scroll 640 400 previous section",
                &[
                    "Sube a la sección anterior.",
                    "Vuelve a la parte anterior.",
                    "Sección anterior.",
                    "Previous section.",
                    "Go back to the previous section.",
                ],
            ),
            (
                "scroll 640 400 bottom",
                &[
                    "Baja del todo.",
                    "Baja hasta el final.",
                    "Baja al final de la página.",
                    "Baja hasta abajo.",
                    "Ve al final.",
                    "Scroll to the bottom.",
                    "Go to the end of the page.",
                    "Scroll all the way down.",
                ],
            ),
            (
                "scroll 640 400 top",
                &[
                    "Vuelve arriba.",
                    "Sube del todo.",
                    "Sube arriba del todo.",
                    "Vuelve al principio.",
                    "Sube hasta el principio de la página.",
                    "Haz scroll hasta arriba.",
                    "Go back to the top.",
                    "Back to the top.",
                    "Scroll to the top.",
                    "Go to the top of the page.",
                ],
            ),
        ],
    );
    assert_orders(
        after("scroll 640 400 next section"),
        &[
            (
                "scroll 640 400 next section",
                &["Siguiente.", "La siguiente.", "Next.", "Otra.", "Más.", "Keep going."],
            ),
            ("scroll 640 400 previous section", &["La anterior.", "Previous."]),
            ("scroll 640 400 down", &["Baja."]),
            ("scroll 640 400 down 0.33", &["Un poco más."]),
        ],
    );
    assert_for_the_model(after("scroll 640 400 down"), &["Siguiente.", "La anterior."]);
    let in_a_chat = Situation {
        app: Some("Slack"),
        ..LIVE
    };
    let words = [
        "Siguiente parte.",
        "Baja hasta el final.",
        "Vuelve arriba.",
        "Go to the top.",
    ];
    assert_for_the_model(in_a_chat.clone(), &words);
    assert_orders(
        in_a_chat,
        &[(
            "scroll 640 400 bottom",
            &["Scroll to the bottom.", "Haz scroll hasta abajo."],
        )],
    );
}

/// The microphone hears the room as well.
#[test]
fn down_alone_is_for_the_page_when_there_is_something_to_read() {
    let with = |app| Situation { app, ..LIVE };
    let words = ["Baja.", "Sube.", "Go down."];
    for app in [
        "Google Chrome",
        "Safari",
        "Preview",
        "Vista Previa",
        "Notas",
        "Adobe Acrobat Reader",
    ] {
        assert!(
            words.iter().all(|text| recognize(text, &with(Some(app))).is_some()),
            "{app}"
        );
    }
    for app in [Some("Slack"), Some("Spotify"), None] {
        assert_for_the_model(with(app), &words);
        assert_orders(with(app), &[("scroll 640 400 down", &["Scroll down.", "Baja más."])]);
    }
}

#[test]
fn what_the_agent_shows_goes_by_its_name() {
    let clear: &[(&str, &[&str])] = &[(
        "clear",
        &[
            "Cierra los tooltips.",
            "Cierra todos los tooltips.",
            "Cierra el tooltip.",
            "Cierra las tarjetas.",
            "Quita las tarjetas, por favor.",
            "Quítame las tarjetas.",
            "Quita los avisos de Freefall.",
            "Freefall, esconde los globos.",
            "Close the cards.",
            "Close all the cards.",
            "Close all the tooltips.",
            "Dismiss the tooltips.",
            "Hide your cards.",
        ],
    )];
    assert_orders(LIVE, clear);
    let elsewhere = Situation {
        platform: Platform::Windows,
        ..LIVE
    };
    assert_for_the_model(elsewhere, clear[0].1);
    // One of Trello, one of the system, one of the page.
    assert_for_the_model(
        LIVE,
        &[
            "Cierra la tarjeta.",
            "Quita los avisos.",
            "Cierra el mensaje.",
            "Cierra las tarjetas de Trello.",
            "Cierra el aviso de cookies.",
            "Close the card.",
            "Close the cards on the left.",
        ],
    );
}

#[test]
fn right_after_something_was_shown_little_says_that_it_can_go() {
    let little = &[
        "Ciérralas todas.",
        "Ciérralas.",
        "Ciérralo.",
        "Cierra eso.",
        "Cierra esto.",
        "Quita eso.",
        "Quítalo.",
        "Cierra la tarjeta.",
        "Quita el aviso.",
        "Close it.",
        "Close that.",
        "Close them all.",
        "Dismiss that.",
        "Dismiss.",
    ];
    let said = |ago| Situation {
        last: Some(Last::said(LIVE.now - ago)),
        ..LIVE
    };
    let stays = Situation {
        last: Some(Last::stays(LIVE.now - 99.0)),
        ..LIVE
    };
    for shown in [
        said(3.0),
        stays,
        after("answer \"Because.\""),
        after("label 10 10 \"here\""),
        after("point 9 9"),
    ] {
        assert_orders(shown.clone(), &[("clear", little)]);
        assert_for_the_model(shown, &["Cierra la ventana.", "Más.", "Sí.", "Ciérralo todo y apaga."]);
    }
    // Later, and after anything else, it is about something else.
    for other in [
        LIVE,
        said(15.1),
        after("open \"Notes\""),
        after("click 10 10"),
        after("clear"),
        after("press cmd+shift+3"),
    ] {
        assert_for_the_model(other, little);
    }
}

/// Asked for while the keys are held, or typed: that is for nobody else.
#[test]
fn a_question_is_an_order_when_it_is_for_the_agent() {
    let asked = Situation {
        overheard: false,
        ..LIVE
    };
    let orders: &[(&str, &[&str])] = &[
        (
            "open \"Slack\"",
            &[
                "¿Me abres Slack?",
                "¿Podrías abrirme Slack?",
                "Could you please open Slack?",
            ],
        ),
        ("press cmd+[", &["Can you go back?", "¿Puedes volver atrás?"]),
        (
            "press playpause",
            &["Can you pause?", "Vale, pausa.", "Hey Freefall, can you pause?"],
        ),
        (
            "press volumeup+volumeup",
            &["¿Me subes el volumen?", "¿Puedes subir el volumen?"],
        ),
        ("press nexttrack", &["¿Me pones la siguiente canción?"]),
        ("scroll 640 400 down", &["¿Puedes bajar?"]),
        ("scroll 640 400 down 0.33", &["¿Puedes bajar un poco?"]),
        (
            "scroll 640 400 next section",
            &["¿Puedes bajar hasta la siguiente sección?"],
        ),
    ];
    assert_orders(asked, orders);
    for (_, texts) in orders {
        let texts = texts.iter().filter(|text| !text.contains("Freefall"));
        assert_for_the_model(LIVE, &texts.copied().collect::<Vec<_>>());
    }
}

/// Whoever wants one of these waits a second for the model. That is better
/// than a page that is gone, or music in the middle of a call.
#[test]
fn whatever_could_mean_something_else_is_for_the_model() {
    let words = [
        // More than the order.
        "Abre el último correo de Ana.",
        "Abre Slack y dime si hay algo nuevo.",
        "Abre WhatsApp y escribe a mi hermana que llego tarde.",
        "Abre el Finder y entra en Downloads.",
        "Abre Slack en otra pantalla.",
        "Abre Notion, por favor, y busca las notas de ayer.",
        "Open Safari and search for flights to London.",
        "Open Slack in a new window.",
        "Baja el volumen a la mitad.",
        "Baja el volumen al 20.",
        "Baja el volumen al 20 %.",
        "Baja el volumen de Spotify.",
        "Baja el volumen de la tele.",
        "Sube el volumen al máximo en los ajustes.",
        "Sube el volumen y pon la siguiente canción.",
        "Sube mucho el volumen.",
        "Turn the volume down to ten percent.",
        "Turn it up to eleven.",
        "Sube el brillo de la foto.",
        "Baja el brillo del monitor de la izquierda.",
        "Cierra la pestaña de YouTube.",
        "Cierra todas las pestañas.",
        "Cierra las otras pestañas.",
        "Close the tab with the invoice.",
        "Copia el enlace y pégalo en Notion.",
        "Copia el texto de arriba.",
        "Selecciona todo el texto y hazlo más grande.",
        "Deshaz los últimos tres cambios.",
        "Deshaz el commit.",
        "Vuelve atrás y ciérralo.",
        // Of a video, most likely.
        "Vuelve un poco atrás.",
        "Go back a bit.",
        "Pausa un poco.",
        "Baja al último mensaje.",
        "Baja hasta la parte de los precios.",
        "Baja hasta el final y vuelve arriba.",
        "Al final.",
        "Del todo.",
        "Siguiente capítulo.",
        "Siguiente canción de Rosalía.",
        "Pon la canción de ayer.",
        // Something to do with a thing on the screen, not with the Mac.
        "Sube el archivo.",
        "Sube los cambios.",
        "Sube el commit.",
        "Súbelo a GitHub.",
        "Súbelo.",
        "Sube el vídeo a YouTube.",
        "Sube el vídeo.",
        "Sube el audio.",
        "Sube la página.",
        "Sube el precio.",
        "Baja el archivo.",
        "Baja el PDF.",
        "Bájalo.",
        "Bájame el vídeo.",
        "Baja la factura.",
        "Abre el archivo.",
        "Abre el documento.",
        "Abre la última factura.",
        "Abre el correo.",
        "Abre el mail.",
        "Abre el Mail.",
        "Abre el calendario.",
        "Abre el Calendar.",
        "Abre las fotos.",
        "Abre los ajustes.",
        "Abre los ajustes de sonido y sube el volumen.",
        "Abre los ajustes de la reunión de ayer.",
        "Abre Ajustes.",
        "Abre Settings.",
        "Abre la home.",
        "Abre Home.",
        "Abre la preview.",
        "Open preview.",
        "Open the console.",
        "Abre la consola.",
        "Abre un pull request.",
        "Abre el pull request.",
        "Abre una cuenta.",
        "Abre otra.",
        "Abre esto.",
        "Ábrelo.",
        "Abre más.",
        "Abre.",
        "Open it.",
        "Open it here.",
        "Open the file.",
        "Open the door.",
        "Open a ticket.",
        "Cierra el trato.",
        "Cierra el ticket.",
        "Cierra la ventana.",
        "Cierra esto.",
        "Cierra Slack.",
        "Ciérralo.",
        "Close the deal.",
        "Close it.",
        "Página siguiente.",
        "La página siguiente.",
        "Next page.",
        "Siguiente paso.",
        "Next step.",
        "Siguiente pregunta.",
        "Siguiente tema.",
        "Siguiente vídeo.",
        "Siguiente episodio.",
        "Pégalo aquí.",
        "Paste it here.",
        "Cópialo en un documento.",
        "Copia de seguridad.",
        "Silencia la conversación.",
        "Silencia todas las respuestas.",
        "Mute the channel.",
        "Mute the conversation.",
        "Pausa la campaña.",
        "Pausa el deploy.",
        "Pause the campaign.",
        "Apaga el ordenador.",
        "Quita la música.",
        "Quita la música del vídeo.",
        "Pon música.",
        "Play.",
        "Play the video of Ana.",
        "Dale al play.",
        "Más claro.",
        "Darker.",
        "Brighter.",
        // For the others on a call.
        "Can you mute?",
        "Can you go back, please?",
        "Could you reload the page?",
        "¿Puedes pausar?",
        "¿Me bajas el volumen?",
        "Vale, pausa.",
        "Bueno, pausa.",
        "Okay, copy.",
        "Please mute.",
        "Hey, undo.",
        // For a person, or about one.
        "Baja la voz.",
        "Sube la voz.",
        "Baja un poco la voz.",
        "Baja a comer.",
        "Baja ya.",
        "Move down a bit.",
        "Sube a casa.",
        "Sube al coche.",
        "Baja del sofá.",
        "Baja la persiana.",
        "Baja la tele.",
        "Sube un poco la persiana.",
        "Abre la puerta.",
        "Ábreme la puerta.",
        "¿Me abres la puerta?",
        "Abre la ventana.",
        "Abre los ojos.",
        "Abre la boca.",
        "Abre la bolsa.",
        "Abre un poco la ventana.",
        "Cierra la puerta.",
        "Cierra la boca.",
        "Cierra el pico.",
        "Cierra los ojos.",
        "Vuelve.",
        "Vuelve pronto.",
        "Vuelve a casa.",
        "¿Puedes volver?",
        "Pasa.",
        "Pasa, pasa.",
        "Pásame la canción.",
        "Pasa la canción.",
        "Adelante.",
        "¡Adelante!",
        "Go ahead.",
        "Forward.",
        "Avanza.",
        "Espera.",
        "Silencio.",
        "Silencio, por favor.",
        "Sigue.",
        "Continúa.",
        "Keep going.",
        "Go on.",
        "Come back.",
        "Copy that.",
        "Got it.",
        "You're on mute.",
        "Estás en mute.",
        "Estás en silencio.",
        "Mute yourself.",
        "Silencia el micro.",
        "Mute the mic.",
        "Haz una pausa.",
        "Una pausa.",
        "Hacemos una pausa.",
        "Take a break.",
        "Cambia de tema.",
        "Pega un grito.",
        "Pégame.",
        "¿Me pegas?",
        "No pega.",
        "¿Pega?",
        "Turn him down.",
        "Turn down the offer.",
        "Turn it off.",
        "Turn around.",
        "Undo the damage.",
        "Shut up.",
        // Said about something, or not an order at all.
        "¿Sube el volumen?",
        "¿Abre Safari?",
        "¿Abres Slack?",
        "Abres Slack.",
        "No abras Slack.",
        "No, la anterior.",
        "No bajes el volumen.",
        "No subas la música.",
        "Ha subido el volumen.",
        "El volumen está muy alto.",
        "Don't turn it up.",
        "I turned it up.",
        "Is it louder?",
        "He's going back.",
        "Atrás del todo.",
        "Está atrás.",
        "La pestaña siguiente está vacía.",
        "Baja mucho.",
        "Sube cinco.",
        "Bajan un poco.",
        "Un poco.",
        "Un poco más.",
        "Más.",
        "Otra vez.",
        "Otra.",
        "Again.",
        "More.",
        "Siguiente.",
        "La siguiente.",
        "Next.",
        "Skip.",
        "Anterior.",
        "Más alto.",
        "Más bajo.",
        "Más abajo.",
        "Next week.",
        "Next, please.",
        "Volumen.",
        "Música.",
        "Brillo.",
        "La pestaña.",
        "Pestaña.",
        // The end of what somebody began before a pause.
        "La siguiente pestaña.",
        "La pestaña anterior.",
        "La siguiente canción.",
        "The next song.",
        // The answer to a question of the agent.
        "Actualiza.",
        "Sí.",
        "Dale.",
        "Vale.",
        "Hazlo.",
        "Yes, do it.",
        "Deshacerlo todo.",
        "Todo.",
        // "Para" is "for", too: what comes after a pause.
        "Para el vídeo.",
        "Para la música.",
        "Para la siguiente canción.",
        // A stop is not for here.
        "Para.",
        "Stop.",
        "Para ya.",
        // Whoever helps somebody else on a call says these, too.
        "Press command T.",
        "Click.",
        "Click here.",
        "Double click.",
    ];
    assert_for_the_model(LIVE, &words);
    // Nor with another app in front.
    let slack = Situation {
        app: Some("Slack"),
        ..LIVE
    };
    assert_for_the_model(slack, &words);
}
