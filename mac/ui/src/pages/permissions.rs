//! What macOS lets the app do.

use freefall_app::{View, Wish};
use freefall_data::Lack;
use freefall_voice::Permission;

use crate::page::{Mark, Row, Tone, button, line};

pub fn permission(lack: Lack) -> Permission {
    match lack {
        Lack::Screen => Permission::Screen,
        Lack::Accessibility => Permission::Accessibility,
        Lack::Microphone => Permission::Microphone,
    }
}

pub fn rows(view: &View) -> Vec<Row> {
    let row = |lack: Lack| {
        let what_for = match lack {
            Lack::Screen => "to see your screen",
            Lack::Accessibility => "to click and type for you",
            Lack::Microphone => "to hear you",
        };
        let row = line(format!("{}, {what_for}", lack.name()));
        if !view.lacks.contains(&lack) {
            return row.marked(Mark::Done);
        }
        let allow = button("Allow", move |own| own.wish(Wish::Allow(permission(lack))));
        row.marked(Mark::Dot(Tone::Waits))
            .with(allow.named(format!("Allow {}", lack.name())))
    };
    Lack::ALL.map(row).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::own::Own;
    use crate::page::Page;

    #[test]
    fn what_is_missing_can_be_allowed_right_there() {
        let mut own = Own::default();
        let view = View {
            lacks: [Lack::Accessibility].into(),
            ..View::default()
        };
        let page = Page(rows(&view));
        assert_eq!(
            page.words(),
            [
                "Screen Recording, to see your screen",
                "Accessibility, to click and type for you",
                "Microphone, to hear you",
            ]
        );
        let marks: Vec<_> = page.0.iter().map(|row| row.mark).collect();
        assert_eq!(
            marks,
            [Some(Mark::Done), Some(Mark::Dot(Tone::Waits)), Some(Mark::Done)]
        );
        assert!(!page.has("Allow Screen Recording"), "it is allowed");
        page.press("Allow Accessibility", &mut own);
        assert!(matches!(own.wishes()[..], [Wish::Allow(Permission::Accessibility)]));
    }
}
