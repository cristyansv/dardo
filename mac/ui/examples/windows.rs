//! The real windows on this Mac, with an app that only plays. For a look by
//! hand: the icon, the menu, the windows and the shortcuts.
//!
//! `cargo run -p freefall-ui --example windows`
//!
//! Quit Freefall first: both would have the same shortcuts.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    use std::thread;

    use freefall_ui::testing::samples;
    use objc2::MainThreadMarker;
    use tokio::sync::{mpsc, watch};

    let mtm = MainThreadMarker::new().expect("a program begins on its main thread");
    let (tell, view) = watch::channel(samples::installed());
    let (wishes, mut wished) = mpsc::unbounded_channel();
    thread::spawn(move || {
        while let Some(wish) = wished.blocking_recv() {
            tell.send_modify(|view| play::answer(view, wish));
        }
    });
    freefall_ui::run(mtm, view, wishes, || {});
}

#[cfg(target_os = "macos")]
mod play {
    use std::sync::Arc;

    use freefall_app::{Rehearsal, View, Wish};
    use freefall_ui::testing::samples;

    pub fn answer(view: &mut View, wish: Wish) {
        match wish {
            Wish::Change(change) => change(Arc::make_mut(&mut view.settings)),
            Wish::Agree(yes) => view.asks = !yes,
            Wish::Allow => *view = with_settings_of(view, samples::allowing()),
            Wish::Again => *view = with_settings_of(view, samples::ready()),
            Wish::Live(on) => {
                Arc::make_mut(&mut view.settings).live = on;
                view.talk = if on { samples::ready() } else { samples::muted() }.talk;
            }
            Wish::Rehearse(_) => view.rehearsal = Some(Rehearsal::Done),
            _ => {}
        }
    }

    fn with_settings_of(now: &View, next: View) -> View {
        View {
            settings: now.settings.clone(),
            ..next
        }
    }
}
