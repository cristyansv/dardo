//! What the session tells, and what the user does on the screen.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use freefall_eyes::Hold;
use freefall_hands::{Takeover, Twice};
use freefall_lines::Verb;
use freefall_protocol::brain::{LiveTranscript, Speaker};
use freefall_protocol::{ErrorEvent, Label, NackScope, TaskUpdated};
use freefall_stage::{Touch, plain};
use futures_util::stream::once;

use super::live::Live;
use super::{App, Errand, some_apps_only, then};
use crate::notice::Notice;
use crate::open;
use crate::session::{Sees, Told};
use crate::show::{self, now};
use crate::tongue::stops;
use crate::view::{Fix, Problem, Rehearsal};

impl App {
    pub(super) async fn told(&mut self, news: open::News) {
        let news = match news {
            open::News::Told(news) => news,
            open::News::Takeover(takeover) => return self.takes_over(takeover),
        };
        let only = self.open.as_ref().and_then(|open| open.plan.only_app.clone());
        let stage = &mut self.show.stage;
        match news {
            Told::Label(label) => {
                self.view.doing = Some(label);
                stage.label(label, now());
            }
            Told::Task(task) => self.follow_task(task),
            Told::ToDo(plan) => stage.plan(&plan.steps, plan.done, now()),
            Told::Step(step) => {
                if step.ok {
                    self.has_tried(&step.line);
                }
                self.tasks.did(step);
            }
            Told::Clock(report) => self.tasks.took(&report),
            Told::Order(order) => self.orders.add(order),
            Told::Says(text) => {
                stage.say(&text, now());
                self.reads(&text);
                self.serves();
            }
            Told::Error(error) => self.failed(error),
            Told::Blocked(note) => self.notify(&Notice::line(&note)),
            Told::Asks { by_itself: true, .. } if self.view.settings.ultra_fast && !self.ports.mac.is_locked() => {
                self.answers(true);
            }
            Told::Asks {
                about, by_itself: true, ..
            } if !self.ports.mac.is_locked() => {
                let lasts = Duration::from_secs(self.view.settings.countdown.into());
                stage.notice(&about, stops(self.tongue, self.live.is_on()), lasts, now());
            }
            Told::Asks { about, within, .. } => stage.ask(&about, within, now()),
            Told::NeverMind => stage.answered(false, now()),
            Told::Plans(at) => stage.preview(at, now()),
            Told::GivesUp(why) => {
                stage.cancel_preview(now());
                if let Some(why) = why {
                    self.notify(&Notice::line(&why));
                }
            }
            Told::Acts(at) => stage.fly(at, now()),
            Told::Types(text) => stage.typing(&text, now()),
            Told::Shows(what) => {
                // With the rest of what is there.
                if what.line.verb == Verb::Clear {
                    self.knows_whats_new();
                }
                self.show.draw(*what, only);
            }
            Told::Looked(shape, area, lasts) => self.show.look(shape, area, lasts, only),
            Told::Sees(sees) => self.sees(sees),
            Told::Live(state) => self.follow_live(state),
            Told::Heard(LiveTranscript { role, text, .. }) => match role {
                Speaker::User => {
                    stage.transcript(&text, now());
                    self.tongue.hears(&text);
                }
                Speaker::Agent if text.is_empty() => self.live.answers(),
                Speaker::Agent => {
                    stage.say(&text, now());
                    self.serves();
                }
            },
            Told::Talks(activity) => {
                if activity.who == Speaker::User {
                    self.live.hears(activity.active);
                    self.is_unheard = activity.active;
                }
                if activity.who == Speaker::User && activity.active {
                    self.looks();
                }
                if activity.interrupted == Some(true) {
                    self.ports.sound.hush();
                }
            }
            Told::Voice(samples) => {
                if self.view.settings.speaks {
                    self.ports.sound.play(&samples);
                }
            }
            Told::Tokens(tokens) => self.view.tokens = Some((tokens, since_1970())),
            Told::Ended => self.lost_brain().await,
        }
    }

    fn takes_over(&mut self, takeover: Takeover) {
        match takeover {
            Takeover::Escape => {
                // The first of two ends what goes on, before the second comes.
                self.escaped = [self.escaped[1], self.is_at_work()];
                self.ports.sound.hush();
                self.show.clear();
                if self.show.stage.waits() {
                    self.show.stage.answered(false, now());
                    self.answers(false);
                }
            }
            Takeover::Interrupt => {
                self.show.stage.cancel_preview(now());
                if let Some(open) = &self.open {
                    open.session.stop(NackScope::UserInput);
                }
            }
            Takeover::StopAll => {
                let switches = self.does_esc_switch();
                // Also what the app knows nothing of.
                self.stop();
                if self.escaped != [false; 2] {
                    self.notify(&Notice::line("Stopped"));
                } else if switches {
                    self.switch_with_esc();
                }
            }
            // Who chose other keys means nothing by it.
            Takeover::Control(_) if self.view.settings.talk.is_some() => {}
            Takeover::Control(Twice::Down) => self.talk(true),
            Takeover::Control(Twice::Up) => self.talk(false),
            Takeover::Control(Twice::Lost) => self.meant_another_key(),
        }
    }

    /// Something goes on that they may want to stop.
    pub(super) fn is_at_work(&self) -> bool {
        let is_busy = matches!(self.view.doing, Some(Label::Thinking | Label::Working | Label::Asking));
        is_busy || self.tasks.active().is_some()
    }

    /// What it changes on the screen has changed already.
    pub(super) fn touched(&mut self, news: show::News) {
        let touch = match news {
            show::News::Touch(touch) => touch,
            show::News::Drawings(event) => {
                if let Some(open) = &self.open {
                    open.session.drawings_changed(&event);
                }
                return;
            }
        };
        match touch {
            Touch::Stop => self.stop(),
            Touch::Yes | Touch::No => self.answers(touch == Touch::Yes),
            Touch::Copy(text) => self.ports.mac.copy(&text),
            Touch::DismissWhatsNew => self.knows_whats_new(),
            Touch::Over(_) | Touch::Dismiss(_) | Touch::DismissWindow(_) | Touch::Clear | Touch::DismissPlan => {}
        }
    }

    /// To what waits for them.
    pub(super) fn answers(&self, yes: bool) {
        let line = if yes { "It may go on" } else { "It may not go on" };
        self.ports.diary.write(line);
        if let Some(open) = &self.open {
            open.session.answer(yes);
        }
    }

    fn follow_task(&mut self, task: TaskUpdated) {
        let Some(open) = &self.open else { return };
        let (title, state) = (task.title.clone(), task.state.clone());
        let note = task.notes.as_ref().and_then(|notes| notes.last()).cloned();
        let begins = self.tasks.update(task, open.plan.mode, since_1970());
        if state == "done" {
            self.show.stage.done(now());
            self.serves();
        }
        if self.rehearses() {
            match &*state {
                "done" => self.view.rehearsal = Some(Rehearsal::Done),
                "stopped" => {
                    let why = note.unwrap_or_else(|| "It stopped before the end.".into());
                    self.view.rehearsal = Some(Rehearsal::Failed(why));
                }
                _ => {}
            }
        } else if begins {
            self.remember(&title);
        }
        self.save_tasks();
    }

    fn failed(&mut self, error: ErrorEvent) {
        let said = std::mem::take(&mut self.said);
        if error.speech_fallback == Some(true) {
            if !said.is_empty() {
                return self.understand_here(said, error);
            }
            self.misheard();
        }
        let notice = Notice::of(&error);
        if self.rehearses() {
            self.view.rehearsal = Some(Rehearsal::Failed(notice.full.clone()));
        }
        match error.tried {
            Some(tried) => {
                self.reads(&notice.full);
                self.show.failed(notice.full, tried);
            }
            None => self.notify(&notice),
        }
    }

    /// Nobody the brain can ask understood it, and macOS may.
    fn understand_here(&mut self, said: Vec<i16>, error: ErrorEvent) {
        let Some(thinker) = &self.thinker else { return };
        let words = self.ports.sound.transcribe(said, &thinker.config.stt_language);
        let words = async move {
            let words = words.await.unwrap_or_default().trim().to_owned();
            then(move |app| match &app.open {
                Some(open) if !words.is_empty() => {
                    app.show.stage.transcript(&words, now());
                    app.tongue.hears(&words);
                    open.session.ask_as_spoken(words);
                }
                _ => {
                    app.misheard();
                    app.notify(&Notice::of(&error));
                }
            })
        };
        self.errands.start(Errand::Words, once(words));
    }

    fn sees(&mut self, sees: Sees) {
        match sees {
            Sees::Screen => {}
            Sees::Hidden(Hold::NoAccess) => {
                self.look_at_permissions();
                // Nothing is missing then, and yet it cannot read what is there.
                if self.some_apps_only {
                    self.notify(&some_apps_only().notice);
                }
            }
            Sees::Hidden(why) => self.notify(&Notice::line(why.advice())),
            // It tries again by itself.
            Sees::Lost { again: true, .. } => {}
            Sees::Lost { why, .. } => {
                self.look_at_permissions();
                if self.blocked().is_none() {
                    self.notify(&Notice::new("Freefall cannot see the screen", why));
                }
            }
        }
    }

    /// Another session opens after a pause, or for the next thing they want.
    async fn lost_brain(&mut self) {
        let why = self.leave().await;
        let why = why.map_or_else(String::new, |why| format!(" {why}"));
        let notice = Notice::new(
            "Freefall stopped",
            format!("Freefall stopped.{why} It starts again by itself."),
        );
        if self.brain_failed() == 1 {
            self.give_up(&notice);
        }
        self.broken = Some(Problem {
            notice,
            fix: Fix::Again,
        });
    }

    /// To who wants to hear it. In Live the model has a voice of its own.
    fn reads(&self, text: &str) {
        if self.view.settings.speaks && self.live == Live::Off {
            self.read_aloud(&plain(text));
        }
    }

    pub(super) fn read_aloud(&self, text: &str) {
        let settings = &self.view.settings;
        self.ports.sound.read(text, settings.voice.as_deref(), settings.rate);
    }
}

fn since_1970() -> f64 {
    let since_1970 = SystemTime::now().duration_since(UNIX_EPOCH);
    since_1970.unwrap_or_default().as_secs_f64()
}
