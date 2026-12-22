//! Which version it is, and what helps when something does not work.

use freefall_app::View;

use crate::own::Own;
use crate::page::{Page, button, line};
use crate::report;

pub fn page(view: &View, own: &Own) -> Page {
    let report = report::text(view, &own.machine);
    let is_copied = own.copied == report;
    let copy = button("Copy", move |own| own.copy(report.clone())).named("Copy the report");
    Page::from([
        line("Version").noted(env!("CARGO_PKG_VERSION")),
        line("Report for an issue, without keys or requests")
            .noted(if is_copied { "Copied" } else { "" })
            .with(copy),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::own::Todo;

    #[test]
    fn a_report_can_be_copied() {
        let mut own = Own::default();
        let page = |own: &Own| page(&View::default(), own);
        assert!(page(&own).words().contains(&env!("CARGO_PKG_VERSION")));
        page(&own).press("Copy the report", &mut own);
        let Some(Todo::Copy(report)) = own.todo.pop() else {
            panic!("nothing was copied");
        };
        assert!(report.starts_with("Freefall report"));
        assert!(!page(&own).words().contains(&"Copied"));
        own.copied = report;
        assert!(page(&own).words().contains(&"Copied"));
    }
}
