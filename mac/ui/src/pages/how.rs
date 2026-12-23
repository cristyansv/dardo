//! How things are, in a word or two.

use freefall_app::{Status, Talk, View};

pub fn how(view: &View) -> String {
    let words = match view.status() {
        Status::Starting => return starting(view),
        Status::NeedsYou => "Needs you",
        Status::Offline => "No internet",
        Status::Ready => return unheard(view),
        Status::Listening => "Listening",
        Status::Thinking => "Thinking",
        Status::Working => "Working",
        Status::Asking => "Waiting for you",
        Status::Paused => "Paused",
    };
    words.into()
}

/// They want it so, or another app has the microphone.
fn unheard(view: &View) -> String {
    match &view.talk {
        Talk::Waits(why) => why.clone(),
        _ => "Muted".into(),
    }
}

/// They want to be heard, and nobody hears them yet.
fn starting(view: &View) -> String {
    let download = view.download.as_ref();
    match download.and_then(|download| download.words().ok()) {
        Some(words) => words,
        None if view.live_waits.is_some() => "Can't hear you".into(),
        None => "Starting".into(),
    }
}

#[cfg(test)]
mod tests {
    use freefall_app::{Download, Notice};
    use freefall_protocol::Label;

    use super::*;

    fn with(talk: Talk) -> View {
        View {
            doing: Some(Label::Listening),
            talk,
            ..View::default()
        }
    }

    #[test]
    fn it_is_muted_or_it_listens() {
        let (with_whom, fps) = ("Claude".into(), None);
        assert_eq!(how(&with(Talk::Off)), "Muted");
        assert_eq!(how(&with(Talk::Live { with: with_whom, fps })), "Listening");
        assert_eq!(how(&with(Talk::Held)), "Listening");
        let on_a_call = Talk::Waits("Zoom uses the microphone".into());
        assert_eq!(how(&with(on_a_call)), "Zoom uses the microphone");
    }

    #[test]
    fn until_it_listens_it_says_how_far_that_is() {
        let mut view = with(Talk::LiveStarts);
        assert_eq!(how(&view), "Starting");
        view.live_waits = Some(Notice::line("Live waits for the microphone"));
        assert_eq!(how(&view), "Can't hear you");
        for (share, says) in [
            (Ok(0.0), "Loading, 0%"),
            (Ok(0.624), "Loading, 62%"),
            (Err("The disk is full.".into()), "Can't hear you"),
        ] {
            let spec = String::new();
            view.download = Some(Download { spec, share });
            assert_eq!(how(&view), says);
        }
    }

    #[test]
    fn a_problem_comes_before_what_loads() {
        let view = View {
            asks: true,
            download: Some(Download {
                spec: String::new(),
                share: Ok(0.5),
            }),
            ..with(Talk::LiveStarts)
        };
        assert_eq!(how(&view), "Needs you");
    }
}
