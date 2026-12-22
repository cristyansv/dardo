//! Which session there is now, or why there can be none.

use freefall_data::Lack;
use freefall_protocol::Label;

use super::{App, missing};
use crate::mind::Thinker;
use crate::notice::Notice;
use crate::open::Open;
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
        match Open::new(plan, &**brain, self.ports.mac.clone(), self.view.settings.tolerance) {
            Ok(open) => {
                self.open = Some(open);
                self.view.doing = Some(Label::Listening);
                self.tell_memory();
            }
            Err(why) => {
                self.broken = Some(Problem {
                    notice: Notice::new("Freefall could not stop for you", why),
                    fix: Fix::Again,
                });
            }
        }
    }

    /// Nothing of the session goes on, and nothing that it brought. Why, if it
    /// was the brain that ended it.
    pub(super) async fn leave(&mut self) -> Option<String> {
        let open = self.open.take()?;
        self.ports.sound.hush();
        self.microphone = None;
        self.live = None;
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
            notice: Notice::new("Pick another model", why),
            fix: Fix::Models,
        });
        let lacks = [Lack::Screen, Lack::Accessibility];
        let lack = lacks.into_iter().find(|lack| self.view.lacks.contains(lack));
        self.broken.clone().or(brain).or_else(|| lack.map(missing))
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

    /// They have to agree to what is sent before what they want can happen.
    pub(super) fn asks(&self) -> bool {
        self.thinker.is_some() && !(self.agreed(false) && (!self.wants.live || self.agreed(true)))
    }
}
