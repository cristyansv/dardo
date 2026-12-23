//! What they say is recorded for as long as they want that. What is there goes
//! after some days, also when they do not want it any more.

use std::io;
use std::time::{Duration, SystemTime};

use freefall_data::Recordings;
use freefall_kernel::job::off_thread;
use freefall_kernel::private::reason;
use futures_util::StreamExt;
use futures_util::stream::{once, poll_fn};

use super::{App, Errand, then};
use crate::notice::Notice;

/// Before the old ones are looked for again. A day would be too long: while
/// the Mac sleeps this time stands still.
const LOOKS: Duration = Duration::from_secs(3600);

impl App {
    pub(super) fn record_voice(&mut self) {
        let records = self.view.settings.records_voice;
        match (records, self.errands.is_under_way(&Errand::Phrases)) {
            (true, false) => self.follow_phrases(),
            (false, true) => {
                self.errands.cancel(&Errand::Phrases);
                // The last one may still be on its way to the disk.
                self.look_at_recordings();
            }
            _ => {}
        }
        let is_any = records || !self.view.recorded.is_zero();
        self.look_while(is_any, Errand::OldRecordings, LOOKS, App::look_at_recordings);
    }

    /// One after the other, and beside everything else.
    fn follow_phrases(&mut self) {
        let mut phrases = self.mind.phrases.follow();
        let recordings = self.recordings.clone();
        let phrases = poll_fn(move |cx| phrases.poll_recv(cx));
        let kept = phrases.then(move |phrase| {
            let recordings = recordings.clone();
            async move {
                let all = off_thread(move || recordings.keep(&phrase, SystemTime::now())).await;
                then(move |app| match all {
                    Ok(all) => app.view.recorded = all,
                    Err(why) => app.cannot_record(why),
                })
            }
        });
        self.errands.start(Errand::Phrases, kept);
    }

    /// They hear of it once, and not after everything they say.
    fn cannot_record(&mut self, why: io::Error) {
        self.errands.cancel(&Errand::Phrases);
        self.change(|settings| settings.records_voice = false);
        self.saved("what you say", Err(why));
    }

    /// Those that are too old go.
    pub(super) fn look_at_recordings(&mut self) {
        self.throw_away(Errand::Recordings, |recordings| recordings.tidy(SystemTime::now()));
    }

    pub(super) fn delete_recordings(&mut self) {
        self.throw_away(Errand::DeleteRecordings, |recordings| {
            recordings.delete().map(|()| Duration::ZERO)
        });
    }

    /// The answer of `what` is how much is left.
    fn throw_away(&mut self, kind: Errand, what: impl FnOnce(&Recordings) -> io::Result<Duration> + Send + 'static) {
        let recordings = self.recordings.clone();
        let left = async move {
            let left = off_thread(move || what(&recordings)).await;
            then(move |app| match left {
                Ok(left) => app.view.recorded = left,
                Err(why) => {
                    let why = format!("Freefall could not delete what is recorded: {}.", reason(&why));
                    app.notify(&Notice::new("Could not delete what is recorded", why));
                }
            })
        };
        self.errands.start(kind, once(left));
    }
}
