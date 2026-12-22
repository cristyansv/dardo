//! What the user sees of it all.

use freefall_data::AppCheck;
use freefall_kernel::config::split_spec;

use super::App;
use super::live::Live;
use crate::view::{Fix, Talk};

impl App {
    /// Fills in what follows from the rest, and shows it if it is new.
    pub(super) fn publish(&mut self) {
        let config = self.thinker.as_ref().map(|thinker| thinker.config.clone());
        let chosen = config.as_ref().map(|config| split_spec(&config.provider).0);
        let problem = self.problem();
        let works = |fix: Fix| {
            let mut others = self.view.providers.iter();
            let other = others.find(|one| one.problem.is_none() && Some(&one.vendor) != chosen.as_ref());
            other.filter(|_| fix == Fix::Models).cloned()
        };
        let offer = problem.as_ref().and_then(|problem| works(problem.fix));
        let is_live = self.view.settings.live;
        let (sharing, asks) = (self.sharing(is_live), self.asks(is_live));
        let (talk, live_waits, claude) = (self.talks(), self.live_waits(), self.claude());
        let view = &mut self.view;
        (view.problem, view.offer, view.sharing, view.asks) = (problem, offer, sharing, asks);
        (view.talk, view.live_waits, view.claude) = (talk, live_waits, claude);
        view.tasks = self.tasks.all();
        if let (Some(config), Some(thinker)) = (&config, &self.thinker) {
            view.model.clone_from(&config.provider);
            let listener = match &*config.stt {
                "off" => &config.local_stt,
                stt => stt,
            };
            listener.clone_into(&mut view.listener);
            view.remarks.clone_from(&thinker.config.notes);
        }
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
        match (hears, &self.live) {
            (Some(microphone), _) if !microphone.is_live() => Talk::Held,
            (_, Live::On { with, fps, .. }) => Talk::Live {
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
