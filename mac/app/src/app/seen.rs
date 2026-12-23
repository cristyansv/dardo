//! What the user sees of it all.

use freefall_data::AppCheck;

use super::App;
use super::live::Live;
use crate::view::Talk;

impl App {
    /// Fills in what follows from the rest, and shows it if it is new.
    pub(super) fn publish(&mut self) {
        let problem = self.problem();
        let is_live = self.view.settings.live;
        let (sharing, asks) = (self.sharing(is_live), self.asks(is_live));
        let (talk, live_waits, claude) = (self.talks(), self.live_waits(), self.claude());
        let view = &mut self.view;
        (view.problem, view.sharing, view.asks) = (problem, sharing, asks);
        (view.talk, view.live_waits, view.claude) = (talk, live_waits, claude);
        view.orders = self.orders.all();
        self.seen.send_if_modified(|seen| {
            let is_new = *seen != self.view;
            if is_new {
                seen.clone_from(&self.view);
            }
            is_new
        });
        self.write_check();
    }

    pub(super) fn talks(&self) -> Talk {
        let hears = self.microphone.as_ref().filter(|microphone| microphone.is_open());
        match (hears, self.yields(), &self.live) {
            (Some(microphone), ..) if !microphone.is_live() => Talk::Held,
            (_, Some(why), _) => Talk::Waits(why),
            (_, _, Live::On { with, fps, .. }) => Talk::Live {
                with: with.clone(),
                fps: *fps,
            },
            _ if self.view.settings.live => Talk::LiveStarts,
            _ => Talk::Off,
        }
    }

    /// For `freefall doctor`, which macOS tells nothing about the app.
    fn write_check(&mut self) {
        let Some(thinker) = &self.thinker else { return };
        let config = &thinker.config;
        let names = config.missing_key(&config.provider);
        let names = names.and_then(|vendor| config.key_envs.get(&vendor));
        let check = AppCheck {
            app: self.ports.places.app.clone(),
            lacks: self.view.lacks.clone(),
            some_apps_only: self.some_apps_only,
            shortcut_problem: self.talk_keys.as_ref().err().cloned(),
            model: config.provider.clone(),
            missing_key: names.and_then(|names| names.first()).cloned(),
        };
        if self.check.as_ref() != Some(&check) {
            // It is only for when something else does not work.
            let _ = check.save(&self.ports.env.home());
            self.check = Some(check);
        }
    }
}
