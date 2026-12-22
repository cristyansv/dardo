//! The real windows on this Mac, with an app that only plays. For a look by
//! hand: the icon, the box, the menus and the shortcuts.
//!
//! `cargo run -p freefall-ui --example windows`
//!
//! Quit Freefall first: both would have the same shortcuts. What you ask it
//! for goes on until you stop it, and then there is an answer.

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

    use freefall_app::{NewKey, Rehearsal, Talk, View, Wish};
    use freefall_ui::testing::samples;

    pub fn answer(view: &mut View, wish: Wish) {
        match wish {
            Wish::Change(change) => change(Arc::make_mut(&mut view.settings)),
            Wish::Agree(yes) => view.asks = !yes,
            Wish::Ask(_) => *view = with_settings_of(view, samples::working()),
            Wish::Stop => *view = with_settings_of(view, samples::answered()),
            Wish::CloseCard | Wish::Insert => view.card = None,
            Wish::Talk(is_down) => view.talk = if is_down { Talk::Held } else { Talk::Off },
            Wish::Live(false) => view.talk = Talk::Off,
            Wish::Rehearse(_) => view.rehearsal = Some(Rehearsal::Done),
            Wish::Key(name, Some(_)) => {
                let came = Some(Err("This app only plays: it keeps no key.".into()));
                view.new_key = Some(NewKey { name, came });
            }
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
