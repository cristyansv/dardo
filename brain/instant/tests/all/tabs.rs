//! Going to a tab or a window by its name, whichever app has it.

use freefall_instant::{Situation, recognize};
use freefall_kernel::Platform;

use crate::spoken::{LIVE, assert_for_the_model, assert_orders};

/// They turned to Freefall to say it, or wrote it.
const ASKED: Situation = Situation {
    overheard: false,
    ..LIVE
};

#[test]
fn a_tab_is_gone_to_by_its_name() {
    let table: &[(&str, &[&str])] = &[
        (
            "tab \"Audio\"",
            &[
                "Tap de Audio.",
                "Tab de Audio",
                "El tab de Audio.",
                "Pestaña de Audio.",
                "La pestaña de Audio",
                "La ventana de Audio.",
                "Ventana de Audio.",
                "Ve a la pestaña de Audio.",
                "Ve a la pestaña Audio.",
                "Ve al tab de Audio.",
                "Ve al tap Audio, por favor.",
                "Vete a la pestaña de Audio.",
                "Vamos a la pestaña de Audio.",
                "Oye, ve a la pestaña de Audio.",
                "Abre la pestaña de Audio.",
                "Ábreme la pestaña Audio.",
                "Abre la ventana de Audio.",
                "Cambia a la pestaña de Audio.",
                "Cámbiame al tab de Audio.",
                "Ponme la pestaña de Audio.",
                "Ponme la ventana Audio.",
                "Ponme en la pestaña de Audio.",
                "Enséñame la pestaña de Audio.",
                "Muéstrame la pestaña Audio.",
                "Llévame a la pestaña de Audio.",
                "Pasa a la pestaña de Audio.",
                "Vuelve a la pestaña de Audio.",
                "Busca la pestaña de Audio.",
                "Quiero ir a la pestaña de Audio.",
                "Quiero ver la pestaña de Audio.",
                "Ve a la pestaña llamada Audio.",
                "Abre Audio tab.",
                "Go to the Audio tab.",
                "Go to Audio tab",
                "Go back to the Audio tab.",
                "Freefall, can you go to the Audio tab?",
                "Switch to the Audio tab, please.",
                "Switch to Audio's tab.",
                "Switch to Audio’s tab.",
                "Open the Audio tab.",
                "Open my Audio tab.",
                "Take me to the Audio tab.",
                "Show me the Audio tab.",
                "Find the Audio tab.",
                "Bring up the Audio window.",
                "Go to the tab called Audio.",
                "Open the tab for Audio.",
                "Go to the “Audio” tab.",
            ],
        ),
        (
            "tab \"audio\"",
            &[
                "tap de audio",
                "pestaña de audio",
                "ve a la pestaña de audio",
                "ve a la pestaña audio",
                "abre la ventana de audio",
                "go to the audio tab",
            ],
        ),
        (
            "tab \"River Bank\"",
            &[
                "Tap de River Bank.",
                "Switch to the River Bank tab.",
                "Ve a la pestaña River Bank.",
            ],
        ),
        (
            "tab \"goal 216\"",
            &["ve a la pestaña goal 216", "go to the goal 216 tab"],
        ),
        ("tab \"factura de Ana\"", &["Ve a la pestaña de la factura de Ana."]),
        ("tab \"Presupuestos\"", &["Ve a la pestaña de los Presupuestos."]),
        (
            "tab \"Laura Gómez\"",
            &["Pestaña de Laura Gómez.", "Ventana de Laura Gómez"],
        ),
        ("tab \"node.js\"", &["Ve a la pestaña de node.js."]),
        (
            "tab \"Bernabéu\"",
            &["Pestaña del Bernabéu.", "Abre la pestaña del Bernabéu."],
        ),
    ];
    assert_orders(LIVE, table);
    assert_orders(ASKED, table);
}

/// People ask each other, too.
#[test]
fn a_question_is_an_order_when_it_is_for_the_agent() {
    let texts = [
        "¿Puedes ir a la pestaña de Audio?",
        "¿Me abres la pestaña de Audio?",
        "¿Me enseñas la pestaña de Audio?",
        "¿Me pones la pestaña de Audio?",
        "Can you go to the Audio tab?",
        "Could you switch to Audio's tab, please?",
    ];
    assert_orders(ASKED, &[("tab \"Audio\"", &texts)]);
    assert_for_the_model(LIVE, &texts);
}

/// To an open microphone, "la ventana de la cocina" is one of the kitchen.
#[test]
fn where_the_name_is_unclear_it_has_a_capital_letter() {
    let unclear = [
        "Ve a la pestaña de la factura.",
        "Abre la pestaña de los presupuestos.",
        "Pestaña del curso.",
        "La ventana de la cocina.",
        "La ventana del salón.",
        "Abre la ventana del coche.",
        "Ventana de madera.",
    ];
    assert_for_the_model(LIVE, &unclear);
    for text in unclear {
        assert!(recognize(text, &ASKED).is_some(), "{text:?}");
    }
}

#[test]
fn all_else_about_tabs_is_for_the_model() {
    for situation in [LIVE, ASKED] {
        assert_for_the_model(
            situation,
            &[
                // Something else is done to it, or asked about it.
                "Cierra la pestaña de Audio.",
                "Cierra el tab de Audio.",
                "Close the Audio tab.",
                "Recarga la pestaña de Audio.",
                "Duplica la pestaña de Audio.",
                "Mueve la pestaña de Audio.",
                "Cambia la pestaña de Audio.",
                "Lee la pestaña de Audio.",
                "¿Qué hay en la pestaña de Audio?",
                "What is in the Audio tab?",
                "La pestaña de Audio no carga.",
                "La pestaña de Audio está vacía.",
                "La ventana de Audio es enorme.",
                "Pon la ventana grande.",
                "Pon la ventana en pantalla completa.",
                "Pon la ventana de Audio a la derecha.",
                // The sentence goes on.
                "Ve a la pestaña de Ana y dile hola.",
                "Ve a la pestaña de Ana, luego dile hola.",
                "Pestaña de Audio. Escribe hola.",
                "Go to the Audio tab and press play.",
                "Go to the Audio tab, then close it.",
                "Abre la pestaña de Ana con la factura.",
                "Ve a la pestaña de Audio en Chrome.",
                // Another one, or a new one.
                "Abre Gmail en una pestaña nueva.",
                "Open Gmail in a new tab.",
                "Open a private window.",
                "Go to the private window.",
                "Open private window.",
                "Abre una ventana de incógnito.",
                "Ventana de incógnito.",
                "Abre la ventana de diálogo.",
                "Ve a la otra pestaña.",
                "Go to the other tab.",
                "Go to that tab.",
                // Which one, by where it is or by what is in it.
                "Ve a la pestaña 3.",
                "Go to tab 3.",
                "Ve a la pestaña tres.",
                "Ve a la tercera pestaña.",
                "Go to the third tab.",
                "Ve a la pestaña de al lado.",
                "Ve a la pestaña de la izquierda.",
                "Go to the left tab.",
                "Ve a la pestaña de antes.",
                "Abre la ventana de atrás.",
                "Abre la ventana de casa.",
                "Ve a la pestaña que tiene la factura.",
                "Ve a la pestaña donde sale la factura.",
                "Go to the tab with the invoice.",
                "Go to the tab I had before.",
                // Of the page or of the app in front.
                "Abre la pestaña de ajustes.",
                "Abre la pestaña de los ajustes.",
                "Go to the settings tab.",
                "Open the settings tab.",
                "Show tab bar.",
                "Open the tab.",
                "Ve a la pestaña.",
                "Ve a la pestaña de.",
                "Ve a la pestaña de la.",
                "Ve a la ventana.",
                "Go to the window.",
                // No tab at all.
                "Tap on Audio.",
                "Tap the Audio button.",
                "The Audio tab.",
                "Audio tab.",
                "La pestaña Audio.",
            ],
        );
    }
}

/// The programs for the other systems know no tab by its name.
#[test]
fn only_a_mac_knows_the_tabs_of_all_apps() {
    for platform in [Platform::Windows, Platform::Linux] {
        assert_for_the_model(
            Situation { platform, ..LIVE },
            &["Tap de Audio.", "Go to the Audio tab."],
        );
    }
}
