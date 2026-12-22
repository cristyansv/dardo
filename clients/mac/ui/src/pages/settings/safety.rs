//! When it asks first, and what stops it.

use freefall_app::View;
use freefall_hands::Tolerance;

use super::toggle;
use crate::own::Own;
use crate::page::{Page, choice, line, slider};

pub fn page(view: &View, _: &Own) -> Page {
    let settings = &view.settings;
    let asks = toggle(settings.confirmations, |settings, on| settings.confirmations = on);
    let waits = slider(f64::from(settings.countdown), 1.0, 10.0, 10, |seconds, own| {
        own.change(move |settings| settings.countdown = seconds as u8);
    });
    let tolerances = vec![
        (Tolerance::Sensitive, "At once".into()),
        (Tolerance::Standard, "After a short move".into()),
        (Tolerance::Assistive, "After a long move".into()),
    ];
    let stops = choice(tolerances, &settings.tolerance, |tolerance, own| {
        let tolerance = *tolerance;
        own.change(move |settings| settings.tolerance = tolerance);
    });
    Page::from([
        line("Ask before sending, deleting, paying and passwords").with(asks),
        line("How long it waits for your answer")
            .noted(format!("{} s", settings.countdown))
            .with(waits),
        line("Your mouse stops it").apart().with(stops),
    ])
}

#[cfg(test)]
mod tests {
    use freefall_app::Settings;
    use freefall_hands::Tolerance;

    use super::*;

    #[test]
    fn a_control_changes_its_own_setting_and_no_other() {
        let mut own = Own::default();
        let page = page(&View::default(), &own);
        page.turn("Ask before sending, deleting, paying and passwords", false, &mut own);
        page.slide("How long it waits for your answer", 7.0, &mut own);
        page.choose("Your mouse stops it", "After a long move", &mut own);
        let expected = Settings {
            confirmations: false,
            countdown: 7,
            tolerance: Tolerance::Assistive,
            ..Settings::default()
        };
        assert_eq!(own.changed(&Settings::default()), expected);
    }

    #[test]
    fn the_seconds_are_there_to_read() {
        let page = page(&View::default(), &Own::default());
        assert!(page.words().contains(&"3 s"));
    }
}
