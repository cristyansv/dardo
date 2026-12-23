//! Whether there is internet: macOS says it, the companion shows it, and every
//! brain goes by it.

use freefall_kernel::online::{OFFLINE, SURE};
use futures_util::StreamExt;
use futures_util::stream::poll_fn;

use super::{App, Errand, then};
use crate::show::now;

impl App {
    /// For as long as the app runs.
    pub(super) fn watch_internet(&mut self) {
        let (running, mut news) = self.ports.mac.internet();
        let news = poll_fn(move |cx| {
            let _for_as_long = &running;
            news.poll_recv(cx)
        });
        let news = news.map(|is_there| then(move |app| app.mind.online.set(is_there)));
        self.errands.start(Errand::Internet, news);
    }

    /// It comes back at once.
    pub(super) fn show_internet(&mut self) {
        let is_online = self.mind.online.is();
        if is_online && self.view.is_offline {
            self.show_offline(false);
            self.live.can_answer();
        }
        let is_news = !is_online && !self.view.is_offline;
        self.look_while(is_news, Errand::Offline, SURE, |app| app.show_offline(true));
    }

    fn show_offline(&mut self, is_offline: bool) {
        self.view.is_offline = is_offline;
        self.show
            .stage
            .offline(is_offline.then_some(self.tongue.pick(OFFLINE)), now());
    }
}
