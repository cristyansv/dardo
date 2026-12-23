//! Going to what is there by its name alone, or to a tab by its number.

use freefall_instant::{Intent, Situation, first_step, recognize};
use freefall_kernel::Platform;
use freefall_lines::Tab;

use crate::spoken::{LIVE, after, assert_for_the_model, assert_orders};

/// The names of what is open, and of the apps.
struct There {
    open: Vec<String>,
    apps: Vec<String>,
}

impl There {
    fn with(open: &[&str], apps: &[&str]) -> There {
        let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
        There {
            open: names(open),
            apps: names(apps),
        }
    }

    fn now(&self) -> Situation<'_> {
        Situation {
            open: &self.open,
            apps: &self.apps,
            ..LIVE
        }
    }
}

fn there() -> There {
    let open = [
        "✳ audio",
        "◑ river bank",
        "Budget – Figma - Part of group Work",
        "✳ correo de Ana",
        "Meeting notes",
        "goal 216",
        "Siguiente parada",
        "Home",
    ];
    There::with(&open, &["Google Chrome", "Home", "Notes", "Slack", "Terminal"])
}

#[test]
fn what_is_open_is_gone_to_by_its_name() {
    assert_orders(
        there().now(),
        &[
            (
                "tab \"Audio\"",
                &[
                    "Vete a Audio.",
                    "Ve a Audio",
                    "Vale, vete a Audio.",
                    "Y vete a Audio.",
                    "Luego vete a Audio.",
                    "Vamos a Audio.",
                    "Vuelve a Audio.",
                    "Cambia a Audio.",
                    "Pasa a Audio.",
                    "Llévame a Audio.",
                    "Quiero ir a Audio.",
                    "Vete otra vez a Audio.",
                    "Vete de nuevo a Audio.",
                    "Vete al Audio.",
                    "Vete a la de Audio.",
                    "Vete, vete a Audio.",
                    "Vete vete a Audio.",
                    "Go to Audio.",
                    "Go back to Audio.",
                    "Okay, switch to Audio.",
                    "Take me to Audio.",
                ],
            ),
            ("tab \"Figma\"", &["Vete al Figma.", "Vete de nuevo al Figma."]),
            ("tab \"correo de Ana\"", &["Vete al correo de Ana."]),
            ("tab \"river bank\"", &["Go to the river bank.", "Vete a river bank"]),
            ("tab \"goal 216\"", &["Vete al goal 216."]),
        ],
    );
}

#[test]
fn an_app_is_gone_to_by_its_name() {
    assert_orders(
        there().now(),
        &[
            (
                "open \"terminal\"",
                &[
                    "Vete a la terminal.",
                    "Vale, vete vete a la terminal.",
                    "Go back to the terminal.",
                ],
            ),
            (
                "open \"Chrome\"",
                &["Vete a Chrome.", "Vuelve a Chrome.", "Switch to Chrome."],
            ),
            // Only a part of what is open is called so.
            ("open \"Notes\"", &["Vete a Notes.", "Go to Notes."]),
        ],
    );
    // All of a tab is, and that may be the one they have in front.
    let both = There::with(&["✳ slack"], &["Slack"]);
    assert_orders(both.now(), &[("tab \"Slack\"", &["Vete a Slack."])]);
}

/// People say it to each other, too.
#[test]
fn what_is_not_there_is_for_the_model() {
    assert_for_the_model(
        there().now(),
        &[
            "Vete a casa.",
            "Vete a dormir.",
            "Vamos a ver.",
            "Vamos a comer.",
            "Go to sleep.",
            "Go to lunch.",
            "Vete a Berlín.",
            "Vete a goal 215.",
            "Vete a la siguiente.",
            "Go to the next one.",
            "Vete a home.",
            "Vete a.",
            "Vete a la.",
            "Vete a la de.",
            "Vete a 216.",
            // The sentence goes on.
            "Vete a Audio y dile que pare.",
            "Vete a Audio, luego ciérralo.",
            "Go to Audio and stop it.",
            // Or it is another one.
            "Cierra Audio.",
            "Cambia Audio.",
            "Audio.",
        ],
    );
    let nothing = There::with(&[], &[]);
    assert_for_the_model(nothing.now(), &["Vete a Audio.", "Go to Slack."]);
    let elsewhere = there();
    let windows = Situation {
        platform: Platform::Windows,
        ..elsewhere.now()
    };
    assert_for_the_model(windows, &["Vete a Audio.", "Go to Slack."]);
}

#[test]
fn a_longer_request_begins_with_going_there() {
    let there = there();
    let first = |text| first_step(text, &there.now());
    let tab = |name: &str| Some(Intent::Tab(Tab::Named(name.into())));
    assert_eq!(first("Vete a Audio y dile que pare."), tab("Audio"));
    assert_eq!(first("Vale, vete a la pestaña de Audio y dile que pare."), tab("Audio"));
    assert_eq!(
        first("Go to the river bank and tell Ana it is done."),
        tab("river bank")
    );
    assert_eq!(
        first("Vete a Chrome y busca vuelos a Roma."),
        Some(Intent::Open("Chrome".into()))
    );
    assert_eq!(first("Vete a Berlín y busca un hotel."), None);
    assert_eq!(first("Vete a Audio y copia esto."), None, "that is here");
}

#[test]
fn a_tab_is_gone_to_by_its_number() {
    let first: &[&str] = &[
        "Vete al tap uno.",
        "Vale, vete al tapo uno.",
        "Vete al tab número uno.",
        "Vete a la primera tab.",
        "Ve a la primera pestaña.",
        "Go to the first tab.",
    ];
    let second: &[&str] = &[
        "Vete al tap dos.",
        "Tab dos.",
        "Ve a la pestaña 2.",
        "Ve a la pestaña dos.",
        "Cambia al segundo tab.",
        "Pasa a la segunda pestaña.",
        "Go to tab 2.",
        "Go to tab two.",
        "Switch to the second tab, please.",
    ];
    let eighth: &[&str] = &["Vete al tab ocho.", "Go to the eighth tab."];
    for app in ["Google Chrome", "Safari"] {
        let table = [("press cmd+1", first), ("press cmd+2", second), ("press cmd+8", eighth)];
        assert_orders(Situation { app: Some(app), ..LIVE }, &table);
    }
    for app in ["Terminal", "Ghostty", "iTerm2", "kitty"] {
        let table = [
            ("tab 1", first),
            ("tab 2", second),
            ("tab 8", eighth),
            ("tab 9", &["Vete al tab nueve.", "Go to the ninth tab."]),
            ("tab 12", &["Vete al tab 12.", "Tab doce."]),
        ];
        assert_orders(Situation { app: Some(app), ..LIVE }, &table);
    }
    assert_for_the_model(
        LIVE,
        &[
            // In a browser that is the last one, whatever its number.
            "Vete al tab nueve.",
            "Vete al tab 12.",
            "La última pestaña.",
            "Una pestaña.",
            // The end of what they said before.
            "La segunda pestaña.",
            "The second tab.",
            "Cierra la segunda pestaña.",
            "Mueve la pestaña dos.",
        ],
    );
    // There the keys do something else.
    for app in ["Notes", "Figma"] {
        let app = Some(app);
        assert_for_the_model(Situation { app, ..LIVE }, &["Vete al tap dos.", "Go to tab 2."]);
    }
}

/// The only place that nobody has to count.
#[test]
fn the_last_tab_is_gone_to_as_the_last() {
    let last: &[&str] = &[
        "Vete al último tab.",
        "Vete al último tap.",
        "Vete allá al último tap.",
        "Vale, vete a la última pestaña.",
        "Go to the last tab.",
    ];
    for (app, goes) in [
        ("Google Chrome", "press cmd+9"),
        ("Terminal", "tab last"),
        ("Ghostty", "tab last"),
    ] {
        assert_orders(Situation { app: Some(app), ..LIVE }, &[(goes, last)]);
    }
    for (line, goes) in [("press cmd+1", "press cmd+9"), ("tab 1", "tab last")] {
        assert_orders(
            after(line),
            &[(goes, &["A la última.", "Vete a la última.", "The last one."])],
        );
    }
    let in_notes = Situation {
        app: Some("Notes"),
        ..LIVE
    };
    assert_for_the_model(in_notes, last);
    assert_for_the_model(
        LIVE,
        &[
            "Vete al último mensaje.",
            "Cierra la última pestaña.",
            "Vete a la última.",
        ],
    );
}

/// Whatever is in front.
#[test]
fn a_number_alone_is_a_tab_of_the_terminal() {
    let table: &[(&str, &[&str])] = &[
        (
            "tab 1",
            &[
                "Uno.",
                "Uno",
                "uno",
                "1",
                "1.",
                "One.",
                "El uno.",
                "Vale, uno.",
                "Okay, one.",
                "Uno, uno.",
            ],
        ),
        (
            "tab 2",
            &[
                "Dos.",
                "La dos.",
                "Al dos.",
                "Número dos.",
                "Two!",
                "Number two.",
                "A la dos.",
                "Y dos.",
            ],
        ),
        (
            "tab 3",
            &[
                "Tres.",
                "Three.",
                "¿Tres?",
                "Vale, ¿tres?",
                "Oye, tres.",
                "Freefall, tres.",
                "Vete a la terminal tres.",
                "Terminal 3.",
            ],
        ),
        ("tab 10", &["Diez.", "Ten.", "10."]),
        ("tab 14", &["14."]),
    ];
    let apps = [Some("Google Chrome"), Some("Terminal"), Some("Notes"), None];
    for app in apps {
        for overheard in [true, false] {
            assert_orders(Situation { app, overheard, ..LIVE }, table);
        }
    }
    assert_orders(after("press cmd+2"), table);
    assert_for_the_model(
        LIVE,
        &[
            "Uno de los dos.",
            "Uno, dos, tres.",
            "¿Me das dos?",
            "¿Uno de los dos?",
            "Dos cosas.",
            "Two of them.",
            "A las tres.",
            "La una.",
            "Cero.",
            "100.",
            "2.5",
            "2026",
            "Uno: arregla eso",
            "Dos puntos.",
            "One more.",
            "A dos.",
        ],
    );
    let windows = Situation {
        platform: Platform::Windows,
        ..LIVE
    };
    assert_for_the_model(windows, &["Uno.", "Two."]);
}

/// They may still be saying what the text needs.
#[test]
fn after_a_text_that_waits_a_number_is_for_the_model() {
    assert_for_the_model(after("type \"the code is\""), &["Cuatro.", "Four.", "Y dos."]);
}

#[test]
fn after_a_tab_the_next_one_is_a_tab() {
    let second = &["A la segunda.", "Vete a la segunda.", "Al segundo.", "The second one."];
    for (line, goes) in [
        ("press cmd+1", "press cmd+2"),
        ("press control+tab", "press cmd+2"),
        ("press control+shift+tab", "press cmd+2"),
        ("tab 1", "tab 2"),
    ] {
        assert_orders(
            after(line),
            &[
                (goes, second),
                ("press control+tab", &["Siguiente.", "La siguiente.", "The next one."]),
                ("press control+shift+tab", &["La anterior.", "The previous one."]),
            ],
        );
    }
    assert_for_the_model(after("press cmd+b"), &["A la segunda.", "Siguiente."]);
    assert_eq!(recognize("A la segunda.", &LIVE), None);
}

/// As people say it while they look at a page: in pieces, and twice.
#[test]
fn a_bit_more_is_said_in_many_ways() {
    let up = &[
        "Sube para arriba un poquito.",
        "Sube, sube un poco.",
        "Un poquito para arriba.",
        "Vale, sube un poquito.",
    ];
    let down = &[
        "Un poquito para abajo.",
        "Un poquito.",
        "Un poco más abajo.",
        "Un poco hacia abajo.",
        "Luego baja, baja un poco.",
        "Baja, baja un poco.",
        "Baja un poco más.",
        "And a bit more.",
    ];
    assert_orders(
        after("scroll 640 400 down"),
        &[
            ("scroll 640 400 up 0.33", up),
            ("scroll 640 400 down 0.33", down),
            (
                "scroll 640 400 down",
                &["Vete para abajo.", "Baja, baja.", "Y baja más."],
            ),
        ],
    );
    assert_for_the_model(LIVE, &["Un poquito."]);
    // It may be about the place: "move the title", "click there".
    for line in ["drag 10 10 90 90", "click 10 10"] {
        assert_for_the_model(after(line), &["Un poquito.", "Un poquito para abajo.", "Más arriba."]);
    }
    assert_orders(
        after("press volumeup"),
        &[("press volumeup", &["Un poquito.", "Un poco más."])],
    );
}

/// Without a verb, too, and after nothing at all: there is a page to read, or
/// what an agent wrote in a terminal.
#[test]
fn what_is_read_goes_up_and_down_in_a_few_words() {
    let table: &[(&str, &[&str])] = &[
        (
            "scroll 640 400 down",
            &[
                "Baja.",
                "Bajamos.",
                "Vete para abajo.",
                "Vamos para abajo.",
                "Más para abajo.",
                "Para abajo.",
            ],
        ),
        (
            "scroll 640 400 up",
            &["Sube.", "Subimos.", "Vete para arriba.", "Hacia arriba."],
        ),
        (
            "scroll 640 400 down 0.33",
            &[
                "Un poquito para abajo",
                "Un poco más abajo.",
                "Más para abajo un poquito un poquito",
                "Para abajo un poco.",
                "Baja para abajo un poquito.",
                "Vete un poco para abajo.",
                "A bit further down.",
                "Down a bit.",
            ],
        ),
        (
            "scroll 640 400 up 0.33",
            &["Un poquito para arriba.", "Sube para arriba un poquito.", "Up a bit."],
        ),
    ];
    for app in ["Terminal", "Google Chrome", "Preview"] {
        assert_orders(Situation { app: Some(app), ..LIVE }, table);
    }
    assert_orders(after("open \"Terminal\""), table);
    let in_a_chat = Situation {
        app: Some("Slack"),
        ..LIVE
    };
    assert_for_the_model(
        in_a_chat,
        &["Un poquito para abajo.", "Más abajo.", "Baja.", "Vete para abajo."],
    );
    assert_for_the_model(
        LIVE,
        &[
            // They may go on: "arriba a la derecha".
            "Arriba.",
            "Abajo.",
            "Más abajo.",
            "Further down.",
            "Para abajo del todo no.",
            "Más abajo pone el precio.",
            "Para la música.",
        ],
    );
}

#[test]
fn a_tab_closes_and_opens_where_there_are_tabs() {
    let closes: &[&str] = &[
        "Vale, eh cierra este tab.",
        "Cierra esta pestaña.",
        "Cierra este tap.",
        "Close this tab.",
    ];
    for app in ["Google Chrome", "Terminal", "iTerm2"] {
        let table = [("press cmd+w", closes), ("press cmd+t", &["Abre una pestaña nueva."])];
        assert_orders(Situation { app: Some(app), ..LIVE }, &table);
    }
    // There it may close something else, or do nothing.
    for (app, platform) in [("Notes", Platform::Macos), ("Terminal", Platform::Linux)] {
        let app = Some(app);
        assert_for_the_model(Situation { app, platform, ..LIVE }, closes);
    }
}

#[test]
fn what_was_pasted_waits_to_be_sent() {
    for line in ["press cmd+v", "press control+v", "type \"Hola\""] {
        let sent = &["Envía.", "Vale, envía.", "Y envía.", "Envíalo.", "Send it."];
        assert_orders(after(line), &[("press return", sent)]);
    }
    assert_for_the_model(after("press cmd+c"), &["Envía.", "Envíalo."]);
}
