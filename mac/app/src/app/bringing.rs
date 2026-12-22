//! Nothing can be done without Claude Code. So it comes when they want it, and
//! then they sign in: both are between them and Anthropic.

use futures_util::future::LocalBoxFuture;
use futures_util::stream::once;

use super::{App, Errand, then};
use crate::claude::{Claude, Missing};
use crate::notice::Notice;
use crate::view::{Fix, Problem};

impl App {
    /// What is missing of it, as they want it now.
    pub(super) fn bring_claude(&mut self) {
        match self.missing_of_claude() {
            Some(Missing::Program) if !self.claude_comes() => {
                let install = self.ports.brains.install_claude();
                self.wait_for_claude(install, App::claude_is_here);
            }
            // Their browser opens once more: nobody knows whether they still
            // have that page.
            Some(Missing::SignIn) => self.sign_in_to_claude(),
            Some(Missing::Program) | None => {}
        }
    }

    /// Whoever had it before may still be signed in.
    fn claude_is_here(&mut self) {
        if self.missing_of_claude() == Some(Missing::SignIn) {
            self.sign_in_to_claude();
        }
    }

    fn sign_in_to_claude(&mut self) {
        let sign_in = self.ports.brains.sign_in_to_claude();
        self.wait_for_claude(sign_in, |_| {});
    }

    /// `next`: once it is done.
    fn wait_for_claude(&mut self, step: LocalBoxFuture<'static, Result<(), String>>, next: fn(&mut App)) {
        let Some(thinker) = &self.thinker else { return };
        let (brains, config) = (self.ports.brains.clone(), thinker.config.clone());
        self.trouble = None;
        let news = async move {
            let done = step.await;
            let providers = brains.providers(config).await;
            then(move |app| {
                app.view.providers = providers;
                app.errands.cancel(&Errand::Claude);
                match done {
                    Ok(()) => next(app),
                    Err(why) => app.trouble = Some(why),
                }
            })
        };
        self.errands.start(Errand::Claude, once(news));
    }

    /// `None`: it was ready from the start, or somebody else thinks.
    pub(super) fn claude(&self) -> Option<Claude> {
        let missing = self.missing_of_claude();
        let was_missing = self.view.claude.is_some();
        (missing.is_some() || was_missing).then(|| Claude {
            missing,
            comes: missing.is_some() && self.claude_comes(),
            trouble: self.trouble.clone(),
        })
    }

    pub(super) fn without_claude(&self) -> Option<Problem> {
        let claude = self.claude()?;
        let missing = claude.missing?;
        let short = match missing {
            Missing::Program => "Claude Code is not here yet",
            Missing::SignIn => "Sign in to Claude Code",
        };
        Some(Problem {
            notice: Notice::new(short, claude.sentence()?),
            fix: Fix::Claude(missing),
        })
    }

    pub(super) fn missing_of_claude(&self) -> Option<Missing> {
        self.not_ready()?.missing
    }

    fn claude_comes(&self) -> bool {
        self.errands.is_under_way(&Errand::Claude)
    }
}
