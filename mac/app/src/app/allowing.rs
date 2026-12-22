//! What macOS has to allow, one after another. Each of its questions is a
//! window of its own, and two at once lie over each other.

use std::mem;
use std::time::Duration;

use freefall_data::Lack;
use freefall_voice::{Access, Permission};
use futures_util::Stream;
use futures_util::stream::unfold;
use tokio::time::{Instant, sleep};

use super::{App, Errand, Then, then};
use crate::view::Way;

/// How they work together: they say it, it clicks, and it looks. The screen
/// is the last, since the app has to open again after it.
const ORDER: [Lack; 3] = [Lack::Microphone, Lack::Accessibility, Lack::Screen];

/// Nothing comes of a question once they are elsewhere for so long.
const SOON: Duration = Duration::from_secs(5);

/// How long the user may take, in seconds.
const PATIENCE: u32 = 120;

const SETTINGS: &str = "com.apple.systempreferences";

/// What macOS was asked for last.
pub(super) struct Asked {
    lack: Lack,
    /// When they last had macOS in front of them.
    since: Instant,
    /// They were in its settings.
    went: bool,
    /// How many times they have clicked once they are at the switch.
    clicks: u32,
    /// They are at the switch now.
    is_at_the_switch: bool,
}

impl App {
    /// They clicked on "Allow", which is for all that is missing.
    pub(super) fn allow(&mut self) {
        let next = ORDER.into_iter().find(|lack| self.view.lacks.contains(lack));
        // Its question leads to the switch with one of its buttons.
        self.wait_for(next, 1);
        if let Some(lack) = next {
            self.ports.mac.allow(permission(lack));
        }
    }

    pub(super) fn open_system_settings(&mut self) {
        if let Some(lack) = self.asked.as_ref().map(|asked| asked.lack) {
            self.wait_for(Some(lack), 0);
            self.ports.mac.open_settings(permission(lack));
        } else if self.some_apps_only {
            // Nothing is missing, and there they can choose all apps.
            self.errands.start(Errand::Permissions, looks());
            self.ports.mac.open_settings(Permission::Accessibility);
        }
    }

    /// Until they click on it. The app that macOS lets look at the screen does
    /// not see it before it opens again.
    pub(super) fn is_at_the_switch(&self) -> bool {
        self.asked.as_ref().is_some_and(|asked| asked.is_at_the_switch)
    }

    /// macOS does not say when the user has done it. `clicks`: so many lead to
    /// the switch.
    fn wait_for(&mut self, lack: Option<Lack>, clicks: u32) {
        let since = Instant::now();
        let clicks = self.ports.mac.clicks().wrapping_add(clicks);
        self.asked = lack.map(|lack| Asked {
            lack,
            since,
            went: false,
            clicks,
            is_at_the_switch: false,
        });
        self.view.asked = lack.map(|lack| (lack, Way::Asks));
        match lack {
            Some(_) => self.errands.start(Errand::Permissions, looks()),
            None => self.errands.cancel(&Errand::Permissions),
        }
    }

    pub(super) fn look_at_permissions(&mut self) {
        let only_some = self.ports.mac.access(Permission::Accessibility) == Access::SomeApps;
        let did_know = mem::replace(&mut self.some_apps_only, only_some);
        if let Some(problem) = self.falls_short().filter(|_| !did_know) {
            self.notify(&problem.notice);
        }
        let mac = &self.ports.mac;
        let lacks = |lack: &Lack| !matches!(mac.access(permission(*lack)), Access::Allowed | Access::SomeApps);
        self.view.lacks = Lack::ALL.into_iter().filter(lacks).collect();
        self.deaf &= self.view.lacks.contains(&Lack::Microphone);
        let Some(asked) = &mut self.asked else { return };
        if !self.view.lacks.contains(&asked.lack) {
            return self.allow();
        }
        let front = mac.desk().front().and_then(|app| app.bundle);
        let is_there = front.as_deref() == Some(SETTINGS);
        if is_there {
            (asked.since, asked.went) = (Instant::now(), true);
        }
        asked.is_at_the_switch = is_there && mac.clicks() <= asked.clicks;
        // Of the others macOS never says that it has asked.
        let is_refused = asked.lack == Lack::Microphone && mac.access(Permission::Microphone) != Access::NotAsked;
        let is_over = !is_there && (is_refused || asked.since.elapsed() >= SOON);
        let way = match (is_over, asked.lack) {
            (false, _) => Way::Asks,
            (true, Lack::Screen) if asked.went => Way::Restart,
            (true, _) => Way::Settings,
        };
        self.view.asked = Some((asked.lack, way));
    }
}

/// macOS does not say when they have changed something: each second, for as
/// long as they may take.
fn looks() -> impl Stream<Item = Then> {
    unfold(PATIENCE, |left| async move {
        sleep(Duration::from_secs(1)).await;
        (left > 0).then(|| (then(App::look_at_permissions), left - 1))
    })
}

fn permission(lack: Lack) -> Permission {
    match lack {
        Lack::Screen => Permission::Screen,
        Lack::Accessibility => Permission::Accessibility,
        Lack::Microphone => Permission::Microphone,
    }
}
