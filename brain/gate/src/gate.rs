//! The safety gate of one task: which lines run, which ask the user first and
//! which never run.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use freefall_kernel::config::RiskCheck;
use freefall_kernel::{Decider, Frame, Platform};
use freefall_lines::{Command, Element, Hold};
use futures_util::future::LocalBoxFuture;

use crate::asked_for::AskedFor;
use crate::effect::Effect;
use crate::fields::{is_terminal, is_terminal_app};
use crate::harmless::is_harmless;
use crate::keyboard::Keyboard;
use crate::keys::{Held, MODIFIER_KEYS, reported_name};
use crate::reply::Reply;
use crate::rules::Rules;
use crate::verdict::{Action, Verdict};
use crate::words::names_a_password;
use crate::{fast_path, floor, question, risk};

/// Why what they dictated is not sent, for the model.
const LEAVE_IT: &str = "they asked you to write it, not to send it: leave it in its field, and ask nothing";
const TYPE_IT: &str = "they asked you to write it, not to send it: type it without the line break at the end";

/// Where a line lands, as far as the planner can tell before it runs.
#[derive(Debug, Clone, Default)]
pub struct Landing {
    /// The table elements it acts on: under a click or the pointer, or with
    /// keyboard focus for Space, Return and typed text. An element line
    /// carries its own.
    pub targets: Vec<Arc<Element>>,
    /// What the lines planned before it hold down.
    pub held: BTreeSet<Hold>,
}

/// The question a line needs answered before it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    /// In the language they talk in: "Close this tab?", and without the mark
    /// when it goes `by_itself`.
    pub summary: String,
    pub reason: String,
    pub held: BTreeSet<Hold>,
    /// The user wants no questions: whoever shows them this says yes for them
    /// once they had the time to stop it.
    pub by_itself: bool,
}

/// How the user hears of a line that may do what they did not ask for. The deny
/// rules always apply, and what they said not to do always waits for a yes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asks {
    /// It waits for a yes.
    First,
    /// They are told, and it runs a few seconds later unless they say no. Money
    /// that they never spoke of still waits for a yes.
    Announces,
    /// It runs. Only quit and close shortcuts ask.
    Never,
}

/// The user's side of the gate.
pub trait Confirm {
    /// What they asked for, with all that they said about it until now. Without
    /// this, nobody did.
    fn asked_for(&self) -> AskedFor {
        AskedFor::default()
    }

    /// The keys and buttons the client says are down now, as it names them.
    /// `None`: it sent a report nobody can read.
    fn reported_held(&self) -> Option<Vec<String>>;

    /// The verdict of a line in its turn, before the user is asked.
    fn decided(&self, cmd: &Command, verdict: &Verdict);

    /// What they say to it. It is a yes, too, when they let it go `by_itself`.
    fn ask(&self, ask: Ask) -> LocalBoxFuture<'_, Reply>;

    /// The app that the lines go to, by the name it shows. `None`: nobody knows.
    fn app(&self) -> Option<String> {
        None
    }
}

#[derive(Debug, Clone)]
pub struct Settings {
    /// The client's computer, not the brain's.
    pub platform: Platform,
    /// False in a dry run: nothing is posted, so nobody is asked.
    pub live: bool,
    pub asks: Asks,
    /// Off counts in a dry run only.
    pub risk_check: RiskCheck,
    pub fast_path: bool,
    /// 0 to 1; at or above it the user is asked.
    pub threshold: f64,
    pub timeout: Duration,
}

pub struct Gate {
    decider: Option<Rc<dyn Decider>>,
    user: Rc<dyn Confirm>,
    settings: Settings,
    keyboard: Rc<Keyboard>,
    rules: Rules,
}

impl Gate {
    /// Without a decider (no key for one yet) the offline word check judges
    /// alone.
    pub fn new(
        decider: Option<Rc<dyn Decider>>,
        user: Rc<dyn Confirm>,
        settings: Settings,
        keyboard: Rc<Keyboard>,
    ) -> Gate {
        let rules = Rules {
            platform: settings.platform,
            risk_check: if settings.live {
                RiskCheck::Mutating
            } else {
                settings.risk_check
            },
        };
        Gate {
            decider,
            user,
            settings,
            keyboard,
            rules,
        }
    }

    /// The rules and a risk score, without asking anybody: safe to run ahead
    /// and for several lines at once. `fast` false skips the fast path, for a
    /// line whose field refused keyboard focus.
    pub async fn assess(
        &self,
        cmd: &Command,
        frame: Option<&Rc<Frame>>,
        context: &str,
        landing: &Landing,
        fast: bool,
    ) -> Verdict {
        let held = self.down(&landing.held);
        let elements = floor::elements(cmd, &landing.targets);
        let plain = self.is_plain(cmd, &held);
        // Nobody knows the field, and the words say that it may be one.
        let hides = elements.is_empty() && cmd.typed().is_some() && names_a_password(context);
        let asked = self.user.asked_for();
        let case = risk::Case {
            cmd,
            elements,
            // A held key turns typing and presses into shortcuts.
            harmless: held.is_empty() && !hides && is_harmless(cmd, elements, plain),
            plain,
            frame,
            context,
            asked: &asked,
        };
        let verdict = self.judge(case, &held, landing, fast).await;
        Verdict {
            target: verdict.target.or_else(|| elements.first().cloned()),
            ..verdict
        }
    }

    async fn judge(&self, case: risk::Case<'_>, held: &Held, landing: &Landing, fast: bool) -> Verdict {
        let cmd = case.cmd;
        if let Some(verdict) = self.rules.rule_check(cmd, held) {
            return verdict;
        }
        if !self.rules.needs_risk_check(cmd, held) {
            return Verdict::allow("");
        }
        if fast
            && self.settings.fast_path
            && let Some(why) = fast_path::allows(cmd, held)
        {
            return Verdict {
                backend: "fast path".into(),
                decision_ms: Some(0.0),
                fast: true,
                ..Verdict::allow(format!("fast path: {why}"))
            };
        }
        let risk = risk::judge(&case, self.decider.as_deref(), self.settings.timeout).await;
        let threshold = self.settings.threshold;
        let asks = match case.harmless {
            true => None,
            false => floor::asks(cmd, &landing.targets, case.plain, case.asked.pays()),
        };
        let target = asks.as_ref().map(|asks| asks.on.clone());
        let asks = asks.map(|asks| Verdict::confirm(asks.why).doing(asks.does));
        let verdict = match risk.score {
            None => Verdict::confirm(format!("no usable risk score: {}", risk.backend)),
            Some(score) if !below(score, threshold) => {
                let scored = Verdict::confirm(format!("risk {score:.2} >= {threshold:?}"));
                // A decider that saw what no word says keeps that to itself.
                let scored = if risk.does.is_empty() {
                    scored
                } else {
                    scored.doing(risk.does)
                };
                scored.or_stricter(asks)
            }
            Some(_) => asks.unwrap_or_else(|| Verdict::allow("")),
        };
        Verdict {
            risk: risk.score,
            backend: risk.backend,
            decision_ms: Some(risk.ms),
            target,
            ..verdict
        }
    }

    /// The verdict in line order: checked again with the keys held now, asked
    /// to the user when it must be, and remembered when the line runs.
    pub async fn finalize(&self, cmd: &Command, verdict: Verdict) -> Verdict {
        let (mut verdict, asked_for) = self.in_order(cmd, verdict);
        if !verdict.unasked {
            self.user.decided(cmd, &verdict);
        }
        let asks = verdict.action == Action::Confirm && self.settings.live;
        if asks {
            let question = self.question(cmd, &verdict);
            let by_itself = question.by_itself;
            let (action, answer) = match (self.user.ask(question).await, by_itself) {
                (Reply::Yes, false) => (Action::Allow, " (confirmed by user)"),
                (Reply::No, false) => (Action::Deny, " (not confirmed)"),
                (Reply::Yes, true) => (Action::Allow, " (not stopped by the user)"),
                (Reply::No, true) => (Action::Deny, " (stopped by the user)"),
                (Reply::Else(words), _) => {
                    verdict.instead = Some(words);
                    (Action::Deny, " (the user said something else)")
                }
                (Reply::Nothing, _) => (Action::Deny, " (nobody answered)"),
            };
            verdict.let_go = action == Action::Allow;
            verdict.action = action;
            verdict.reason += answer;
        }
        if verdict.action != Action::Deny {
            self.keyboard.press(cmd);
            let (held, asked) = (self.down(&BTreeSet::new()), self.user.asked_for());
            verdict.sends = self.sends(cmd, &verdict, &held, &asked);
            let on = verdict.target.as_deref();
            self.keyboard
                .follow_typed(cmd, on, &held, asks || asked_for, asked.text());
        }
        verdict
    }

    /// What the last line was to send is still in its field.
    pub fn is_still_there(&self) {
        self.keyboard.keep_draft();
    }

    /// The user wants to hear of what could go wrong.
    pub fn asks(&self) -> bool {
        self.settings.asks != Asks::Never
    }

    /// The keys and buttons held by the lines that ran.
    pub fn held(&self) -> BTreeSet<Hold> {
        self.keyboard.held()
    }

    /// A line that was finalized did not run after all.
    pub fn restore_held(&self, held: BTreeSet<Hold>) {
        self.keyboard.restore_held(held);
    }

    /// By a line that ran or by the user.
    pub fn mouse_held(&self) -> bool {
        self.down(&BTreeSet::new()).mouse()
    }

    /// Lines are assessed at the same time, before the holds in front of them
    /// ran: `hold cmd`, then `press delete`, must ask like `press cmd+delete`.
    /// Only ever stricter than the assessment, unless the user asked for it or
    /// turned confirmations off. Second: whether it runs because they asked.
    fn in_order(&self, cmd: &Command, assessed: Verdict) -> (Verdict, bool) {
        let held = self.down(&BTreeSet::new());
        let withdrawn = (assessed.fast && !held.is_empty())
            .then(|| Verdict::confirm("a key or mouse button is held (fast path withdrawn)"));
        // Where a Return runs nothing, a text that is too long to check is a text.
        let may_run = self.is_command(assessed.target.as_deref()) != Some(false);
        let typed = self.keyboard.check_typed(cmd, &held, &self.rules);
        let typed = typed.map(|typed| Verdict {
            needs_yes: typed.needs_yes && may_run,
            ..typed
        });
        let answers = self.keyboard.check_draft(cmd, assessed.target.as_deref());
        let verdict = assessed
            .or_stricter(self.rules.rule_check(cmd, &held))
            .or_stricter(typed)
            .or_stricter(answers)
            .or_stricter(withdrawn);
        let asked = self.user.asked_for();
        if verdict.action != Action::Deny && self.stays(cmd, &verdict, &held, &asked) {
            let why = if cmd.typed().is_some() { TYPE_IT } else { LEAVE_IT };
            return (verdict.unasked(why), false);
        }
        let does = verdict.does.as_ref();
        if verdict.action == Action::Confirm {
            if let Some(why) = asked.objects(does) {
                let reason = format!("{} ({why})", verdict.reason);
                return (Verdict { reason, ..verdict }, false);
            }
            if does.is_some_and(|does| asked.covers(does, cmd.presses_return())) {
                return (verdict.let_through(" (asked for)"), true);
            }
        }
        match self.settings.asks {
            Asks::First | Asks::Announces => (verdict, false),
            Asks::Never => (self.rules.without_confirmations(cmd, verdict, &held), false),
        }
    }

    /// It would send what they only dictated. Who wants to be asked is asked about
    /// that, too.
    fn stays(&self, cmd: &Command, verdict: &Verdict, held: &Held, asked: &AskedFor) -> bool {
        let (on, does) = (verdict.target.as_deref(), verdict.does.as_ref());
        // Nobody knows what has the keys. That is no reason to ask, and one to leave
        // a text where it is.
        let is_unknown = self.settings.asks == Asks::Announces && on.is_none() && does.is_none();
        let sends = does.is_some_and(|does| does.contains(&Effect::Sends)) || is_unknown && cmd.presses_return();
        let is_command = self.is_command(on) == Some(true);
        let asks = self.settings.asks == Asks::First;
        sends && !is_command && !asks && self.keyboard.keeps_draft(cmd, on, held, asked.text())
    }

    /// Whether the line is there to send what is written.
    fn sends(&self, cmd: &Command, verdict: &Verdict, held: &Held, asked: &AskedFor) -> bool {
        let does = verdict.does.as_ref();
        let is_command = self.is_command(verdict.target.as_deref()) == Some(true);
        does.is_some_and(|does| does.contains(&Effect::Sends))
            && !is_command
            && !asked.names_it(cmd.presses_return())
            && self.keyboard.sends_draft(cmd, held)
    }

    /// Whether a Return there runs what is written. `None`: nobody knows.
    fn is_command(&self, on: Option<&Element>) -> Option<bool> {
        let in_front = || self.user.app().map(|app| is_terminal_app(&app));
        on.map(is_terminal).or_else(in_front)
    }

    /// Everything down now: by the lines planned before this one, by the lines
    /// that ran, and by the user as the client reports it. The client's report
    /// can miss a key after a reconnect and the lines' own after a pause, so
    /// a key in either counts.
    fn down(&self, planned: &BTreeSet<Hold>) -> Held {
        let windows_keys = self.settings.platform == Platform::Windows;
        let reported: Vec<String> = match self.user.reported_held() {
            Some(names) => names.iter().map(|name| reported_name(name, windows_keys)).collect(),
            None => MODIFIER_KEYS.iter().map(|&key| key.to_owned()).collect(),
        };
        let of_lines = self.keyboard.held();
        let of_lines = planned.iter().chain(&of_lines).map(|hold| hold.name());
        of_lines.chain(reported.iter().map(String::as_str)).collect()
    }

    /// Return alone or with Shift, on a Mac: see `return_may_send`.
    fn is_plain(&self, cmd: &Command, held: &Held) -> bool {
        let keys = held.with_line(cmd);
        self.settings.platform == Platform::Macos && keys.iter().all(|key| key == "return" || key == "shift")
    }

    fn question(&self, cmd: &Command, verdict: &Verdict) -> Ask {
        let (does, asked) = (verdict.does.as_ref(), self.user.asked_for());
        let waits = verdict.needs_yes || asked.waits_for(does);
        let by_itself = self.settings.asks == Asks::Announces && !waits;
        let tongue = asked.tongue();
        let (held, app) = (self.down(&BTreeSet::new()), self.user.app());
        let on = verdict.target.as_deref();
        let is_command = |line: &String| on.is_some_and(is_terminal) || self.rules.text_rules(line).is_some();
        let runs = self.keyboard.run_by(cmd, &held).filter(is_command);
        let line = question::Line {
            cmd,
            on,
            does,
            runs: runs.as_deref(),
            held: &held,
            platform: self.settings.platform,
            app: app.as_deref(),
            tongue,
        };
        let words = line.in_words();
        Ask {
            summary: if by_itself { words } else { tongue.ask(&words) },
            reason: verdict.reason.clone(),
            held: self.keyboard.held(),
            by_itself,
        }
    }
}

/// A threshold that is not a number is no reason to let anything through.
fn below(score: f64, threshold: f64) -> bool {
    score < threshold
}

#[cfg(test)]
mod replay;
