//! Whether there is internet: macOS says it, and the companion shows it.

use std::time::Duration;

use futures_util::StreamExt;
use futures_util::stream::poll_fn;

use super::{App, Errand, then};
use crate::show::now;

pub(super) const OFFLINE: &str = "No internet. I'll go on when it's back.";

/// Another network takes a moment to come, and that is not worth a word.
const SURE: Duration = Duration::from_secs(2);

impl App {
    /// For as long as the app runs.
    pub(super) fn watch_internet(&mut self) {
        let (running, mut news) = self.ports.mac.internet();
        let news = poll_fn(move |cx| {
            let _for_as_long = &running;
            news.poll_recv(cx)
        });
        let news = news.map(|is_there| then(move |app| app.is_online = is_there));
        self.errands.start(Errand::Internet, news);
    }

    /// It comes back at once.
    pub(super) fn show_internet(&mut self) {
        if self.is_online && self.view.is_offline {
            self.show_offline(false);
        }
        let is_news = !self.is_online && !self.view.is_offline;
        self.look_while(is_news, Errand::Offline, SURE, |app| app.show_offline(true));
    }

    fn show_offline(&mut self, is_offline: bool) {
        self.view.is_offline = is_offline;
        self.show.stage.offline(is_offline.then_some(OFFLINE), now());
    }
}
