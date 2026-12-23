//! Which session there is now, or why there can be none.

use freefall_data::Lack;
use freefall_kernel::config::split_spec;
use freefall_protocol::{Label, Mode};

use super::live::Live;
use super::{App, missing, some_apps_only};
use crate::mind::Thinker;
use crate::notice::Notice;
use crate::open::Open;
use crate::ports::Provider;
use crate::session::Plan;
use crate::sharing::Sharing;
use crate::show::now;
use crate::view::{Fix, Problem, Rehearsal};

impl App {
    /// The session there should be. `None`: there can be none now.
    pub(super) fn plan(&self) -> Option<Plan> {
        let can = self.thinker.is_some() && self.blocked().is_none() && self.agreed(false);
        let plan = Plan::of(&self.view.settings);
        can.then(|| if self.rehearses() { plan.rehearsed() } else { plan })
    }

    pub(super) fn rehearses(&self) -> bool {
        self.view.rehearsal == Some(Rehearsal::Runs)
    }

    pub(super) fn enter(&mut self, plan: Plan) {
        let Some(Ok(brain)) = self.thinker.as_ref().map(|thinker| &thinker.brain) else {
            return;
        };
        self.mind.apps.set(self.ports.mac.apps());
        match Open::new(plan, &**brain, self.ports.mac.clone(), self.view.settings.tolerance) {
            Ok(open) => {
                self.open = Some(open);
                self.view.doing = Some(Label::Listening);
                self.tell_memory();
                self.tell_record();
            }
            Err(why) => {
                self.broken = Some(Problem {
                    notice: Notice::new("Freefall could not stop for you", why),
                    fix: Fix::Again,
                });
                self.brain_failed();
            }
        }
    }

    /// They want something, and mean the display they are at. What works goes on
    /// where it is. They may call something that is open by its name: with one
    /// app shared, those of the others are nobody's business.
    pub(super) fn looks(&mut self) {
        match self.view.settings.only_app {
            None => self.ports.mac.read_open(&self.mind.open),
            Some(_) => self.mind.open.set(vec![]),
        }
        if self.tasks.active().is_none()
            && let Some(open) = &mut self.open
        {
            open.look();
        }
    }

    /// Nothing of the session goes on, and nothing that it brought. Why, if it
    /// was the brain that ended it.
    pub(super) async fn leave(&mut self) -> Option<String> {
        let open = self.open.take()?;
        self.ports.sound.hush();
        self.microphone = None;
        self.live = Live::Off;
        self.is_unheard = false;
        self.view.doing = None;
        self.tasks.new_session();
        let stage = &mut self.show.stage;
        stage.answered(false, now());
        stage.cancel_preview(now());
        stage.label(Label::Listening, now());
        open.close().await
    }

    pub(super) async fn thinks(&mut self, news: Result<Thinker, String>) {
        self.leave().await;
        self.broken = None;
        match news {
            Ok(thinker) => {
                self.thinker = Some(thinker);
                self.look_at_models();
                self.read_notes();
                self.read_orders();
            }
            Err(why) => {
                self.thinker = None;
                self.broken = Some(Problem {
                    notice: Notice::new("Your settings file has a mistake", why),
                    fix: Fix::Again,
                });
            }
        }
    }

    /// Why nothing can be done, however long the user waits.
    pub(super) fn blocked(&self) -> Option<Problem> {
        let brain = self.thinker.as_ref().and_then(|thinker| thinker.brain.as_ref().err());
        let brain = brain.map(|why| Problem {
            notice: Notice::new("The model does not start", why),
            fix: Fix::Models,
        });
        let lacks = [Lack::Screen, Lack::Accessibility];
        let lack = lacks.into_iter().find(|lack| self.view.lacks.contains(lack));
        let claude = self.without_claude();
        self.broken.clone().or(brain).or(claude).or_else(|| lack.map(missing))
    }

    /// What the user has to put right.
    pub(super) fn problem(&self) -> Option<Problem> {
        let provider = self.not_ready().and_then(|provider| {
            Some(Problem {
                notice: Notice::new(&format!("{} is not ready", provider.name), provider.problem.as_ref()?),
                fix: Fix::Models,
            })
        });
        let is_deaf = self.deaf || self.view.settings.live && self.view.lacks.contains(&Lack::Microphone);
        let deaf = is_deaf.then(|| missing(Lack::Microphone));
        self.blocked().or(provider).or(deaf).or(self.falls_short())
    }

    /// What it types and clicks may not arrive. In Background it sends that to
    /// one app alone, and they may have chosen that one.
    pub(super) fn falls_short(&self) -> Option<Problem> {
        let is_behind = self.view.settings.mode == Mode::Background;
        (self.some_apps_only && !is_behind).then(some_apps_only)
    }

    /// Whoever has to think now, or to answer in Live, and cannot.
    pub(super) fn not_ready(&self) -> Option<&Provider> {
        let config = &self.thinker.as_ref()?.config;
        let live = self.view.settings.live.then_some(&config.live_provider);
        let mut used = [&config.provider].into_iter().chain(live);
        used.find_map(|model| self.is_not_ready(model))
    }

    /// Whose model this is, when they cannot be used now.
    pub(super) fn is_not_ready(&self, model: &str) -> Option<&Provider> {
        let (vendor, _) = split_spec(model);
        let mut idle = self.view.providers.iter().filter(|one| one.problem.is_some());
        idle.find(|one| one.vendor == vendor)
    }

    /// With everybody that Live needs, or without.
    pub(super) fn sharing(&self, live: bool) -> Option<Sharing> {
        let thinker = self.thinker.as_ref()?;
        Some(Sharing::of(&thinker.config, live))
    }

    pub(super) fn agreed(&self, live: bool) -> bool {
        let agreed = self.view.settings.agreed.as_ref();
        self.sharing(live).is_some_and(|sharing| sharing.is_agreed(agreed))
    }

    /// They have to agree to what is sent before that can happen.
    pub(super) fn asks(&self, live: bool) -> bool {
        self.thinker.is_some() && !self.agreed(live)
    }
}
