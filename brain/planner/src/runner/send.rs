//! One line on its way out: refuse what may not run, ask the gate, look at the
//! screen once more and hand it to the client.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use freefall_gate::{Action, Landing, Verdict, reader};
use freefall_kernel::Frame;
use freefall_lines::apps::is_terminal;
use freefall_lines::{Command, Element, Place, Verb};
use freefall_protocol::brain::Unread;
use freefall_protocol::{Mode, NotDone};
use tokio::time::sleep;

use super::ended::{came_to_nothing, greyed_out, not_seen};
use super::{Miss, Parts, Runner, Step};
use crate::forecast::{Planned, may_take_none, takes_no_text, text_of, types_a_text};
use crate::hands::{Copied, Hands, Line, LineId, Ran};
use crate::reaction::Before;
use crate::refusal::{self, Refusal, lets_go};
use crate::sight;
use crate::unread::why_unread;

/// How long the field of a search or a new mail that just opened may take to
/// get the keys, in seconds. A refusal costs a turn of the model, and that is
/// longer.
const FIELD_COMES_WITHIN: f64 = 1.0;
const LOOKS_EVERY: Duration = Duration::from_millis(50);
/// How long a page may take to turn a button on after its box was ticked, in
/// seconds.
const TURNS_ON_WITHIN: f64 = 0.3;

pub(super) struct Sent {
    pub(super) id: LineId,
    pub(super) ran: Ran,
    pub(super) before: Before,
    /// Outside a dry run the user would have been asked.
    pub(super) would_ask: bool,
    /// The app's name for what it acted on.
    pub(super) on: Option<String>,
}

impl Runner {
    pub(super) async fn attempt(&self, mut step: Step, frame: &Rc<Frame>) -> Option<Ran> {
        let sent = if self.halt.is_set() {
            Err(Miss::Stopped)
        } else if let Some(refusal) = self.refusal(&step) {
            Err(Miss::Refused(refusal))
        } else {
            self.turned.borrow_mut().ran = true;
            let sent = self.send(&mut step, frame).await;
            if sent.is_err() {
                self.drawings.not_shown(&step.cmd);
            }
            sent
        };
        match sent {
            Ok(sent) => Some(self.ran(step, sent)),
            Err(miss) => {
                self.missed(&step.cmd, miss);
                None
            }
        }
    }

    /// Why a line may not run as things are. Nobody is asked about it.
    fn refusal(&self, step: &Step) -> Option<Refusal> {
        let cmd = &step.cmd;
        let mouse_down = !self.mouse_down.borrow().is_empty() || self.parts.gate.mouse_held();
        let mut turned = self.turned.borrow_mut();
        if turned.refused {
            return (!lets_go(cmd, mouse_down)).then(|| Refusal::skipped("an earlier line was refused"));
        }
        refusal::by_mode(cmd, &self.parts.settings)
            .or_else(|| self.drawings.refuse(cmd, self.parts.clock.now()))
            .or_else(|| turned.strokes.refuse(cmd, mouse_down))
            .or_else(|| (cmd.holds_mouse() && step.planned.presses_at.is_none()).then(|| refusal::unplaced_press(cmd)))
            .or_else(|| self.repeats.borrow_mut().refuse(cmd))
    }

    /// Ask the gate and post the line.
    async fn send(&self, step: &mut Step, frame: &Rc<Frame>) -> Result<Sent, Miss> {
        let Parts { gate, hands, ring, .. } = &self.parts;
        let snapped = self.on_element(&step.cmd);
        let cmd = snapped.as_ref().unwrap_or(&step.cmd);
        let preview = Preview {
            hands: &**hands,
            id: hands.begin(cmd, frame),
            sent: Cell::new(false),
        };
        let held = gate.held();
        // Nothing ran, and it may be written again for what is there now.
        let undone = |miss| {
            gate.restore_held(held);
            self.repeats.borrow_mut().forget(cmd);
            miss
        };
        let checked = (&mut step.check).await;
        let checked = self.checked_now(cmd, checked, &step.planned, frame).await;
        let checked = match checked.and_then(|checked| self.for_whom_it_knows(cmd, checked)) {
            Ok(checked) => checked,
            Err(refusal) => return Err(undone(Miss::Refused(refusal))),
        };
        let mut verdict = gate.finalize(cmd, checked).await;
        loop {
            if verdict.action == Action::Deny {
                return Err(match verdict.instead {
                    Some(words) => undone(Miss::Answered(words)),
                    None if verdict.unasked => undone(Miss::Refused(refusal::unasked(&cmd.written, &verdict.reason))),
                    None => Miss::Denied(verdict.reason),
                });
            }
            let picture = match self.last_look(cmd, frame, &verdict).await {
                Ok(picture) => picture,
                Err(miss) => return Err(undone(miss)),
            };
            let before = Before::now(ring);
            preview.sent.set(true);
            let line = Line {
                id: preview.id,
                cmd,
                frame,
                picture,
                ax_only: verdict.fast,
                sends: verdict.sends,
            };
            match hands.run(line).await {
                Ok(ran) => {
                    if self.is_greyed_out(cmd, &verdict, frame).await {
                        return Err(Miss::DidNothing(greyed_out(&verdict)));
                    }
                    if self.needs_a_look(cmd, &verdict).await {
                        return Err(Miss::DidNothing(not_seen()));
                    }
                    let would_ask = verdict.action == Action::Confirm;
                    return Ok(Sent {
                        id: preview.id,
                        ran,
                        before,
                        would_ask,
                        on: verdict.on(),
                    });
                }
                Err(why) => match NotDone::of(&why) {
                    // The gate let the line through without a judgment because it
                    // would go into one known field. The field refused keyboard
                    // focus, and nothing was typed: judge it the normal way.
                    Some(NotDone::AxFocusFailed) if verdict.fast => {
                        let landing = step.planned.landing().await;
                        let again = gate.assess(cmd, Some(frame), &self.context(), &landing, false).await;
                        verdict = gate.finalize(cmd, again).await;
                    }
                    Some(NotDone::StaleTarget) => return Err(undone(Miss::Outdated(why))),
                    Some(code @ NotDone::Compacting) => {
                        let why = code.saying(why_unread(Unread::Compacting));
                        return Err(undone(Miss::DidNothing(why)));
                    }
                    code => {
                        if code == Some(NotDone::StillThere) {
                            gate.is_still_there();
                        }
                        let nothing = code.and_then(|code| Some(code.saying(came_to_nothing(code)?)));
                        return Err(nothing.map_or(Miss::Failed(why), Miss::DidNothing));
                    }
                },
            }
        }
    }

    /// When a line was checked, one before it was still to move the keys. In its
    /// turn the app can say where they are, and it is checked again. A text that
    /// nothing there takes is refused.
    async fn checked_now(
        &self,
        cmd: &Command,
        checked: Verdict,
        planned: &Planned,
        frame: &Rc<Frame>,
    ) -> Result<Verdict, Refusal> {
        if !self.needs_the_keys(cmd) || !planned.waits_for_the_keys().await {
            return Ok(checked);
        }
        // In a dry run no click gave them to a field.
        let is_text = types_a_text(cmd) && !self.parts.settings.dry_run();
        let Some(focused) = self.focused(is_text).await else {
            return Ok(checked);
        };
        if is_text && takes_no_text(&focused) {
            return Err(refusal::no_field());
        }
        let landing = Landing {
            targets: vec![focused],
            ..Landing::default()
        };
        let gate = &self.parts.gate;
        Ok(gate.assess(cmd, Some(frame), &self.context(), &landing, true).await)
    }

    /// A step that the model took without looking can end in the chat of somebody
    /// else. What it writes is not for them.
    fn for_whom_it_knows(&self, cmd: &Command, checked: Verdict) -> Result<Verdict, Refusal> {
        let writes = cmd.typed().is_some() || cmd.presses_return();
        let who = checked.target.as_deref().filter(|_| writes).and_then(reader);
        match who.filter(|who| !self.parts.hands.knows(who)) {
            Some(who) => Err(refusal::for_a_stranger(&cmd.written, who)),
            None => Ok(checked),
        }
    }

    /// What has the keys now. A text also waits for the field that something
    /// just opened.
    async fn focused(&self, is_text: bool) -> Option<Arc<Element>> {
        let Parts { hands, clock, .. } = &self.parts;
        let is_settled = hands.report().is_new;
        let latest = clock.now() + if is_settled { 0.0 } else { FIELD_COMES_WITHIN };
        loop {
            let focused = hands.keys().await?;
            if !is_text || !takes_no_text(&focused) || clock.now() >= latest {
                return Some(focused);
            }
            sleep(LOOKS_EVERY).await;
        }
    }

    /// Whether the line still fits the screen, right before it goes out, and
    /// the picture a `copy` takes. Nothing is awaited between the last checks
    /// here and the post.
    async fn last_look(&self, cmd: &Command, frame: &Rc<Frame>, verdict: &Verdict) -> Result<Option<Copied>, Miss> {
        let Parts {
            settings,
            ring,
            hold,
            clock,
            ..
        } = &self.parts;
        let needs_it = !settings.blind && cmd.is_about_the_screen();
        let looks_different = sight::changed_under(cmd, frame, ring, clock.now()).await;
        let changed = looks_different && !self.is_there_still(cmd, frame, verdict).await;
        let copied = match cmd.verb {
            Verb::Copy(area) => Some(sight::copy(area, frame).await),
            _ => None,
        };
        if self.halt.is_set() {
            Err(Miss::Stopped)
        } else if changed {
            Err(Miss::Outdated(NotDone::StaleTarget.as_str().into()))
        } else if needs_it && hold.covers(frame) {
            Err(Miss::Outdated(hold.message()))
        } else if let Some(None) = copied {
            Err(Miss::Failed(
                NotDone::BadCommand.saying("nothing to copy in that region"),
            ))
        } else {
            Ok(copied.flatten())
        }
    }

    /// What was clicked did not take it: that was greyed out before, and is still.
    async fn is_greyed_out(&self, cmd: &Command, verdict: &Verdict, frame: &Rc<Frame>) -> bool {
        let Parts {
            settings, hands, clock, ..
        } = &self.parts;
        let is_off = |on: Option<&Element>| on.is_some_and(|on| on.is_disabled);
        // A drag can go on from what takes no click.
        let is_click = cmd.has_to_show() && cmd.end_point() == cmd.point();
        let clicked = cmd.point().filter(|_| is_click && !settings.dry_run());
        let Some(at) = clicked.filter(|_| is_off(verdict.target.as_deref())) else {
            return false;
        };
        let latest = clock.now() + TURNS_ON_WITHIN;
        while is_off(hands.under(at, frame).await.as_deref()) {
            if clock.now() >= latest {
                return true;
            }
            sleep(LOOKS_EVERY).await;
        }
        false
    }

    /// A model typed into something that may take no text, as a list, and its app
    /// cannot say. In Background its window may be behind another, and no picture
    /// shows the text.
    async fn needs_a_look(&self, cmd: &Command, verdict: &Verdict) -> bool {
        let Parts {
            settings,
            hands,
            forecast,
            clock,
            ..
        } = &self.parts;
        let Some(text) = text_of(cmd) else { return false };
        let is_sure = verdict.fast || verdict.target.as_ref().is_some_and(|into| !may_take_none(into));
        if is_sure || settings.mode != Mode::Drive || settings.blind {
            return false;
        }
        let into = hands.keys().await.filter(|into| may_take_none(into));
        into.is_some_and(|into| !is_terminal(&into.app) && forecast.borrow_mut().needs_a_look(text, into, clock.now()))
    }

    /// They let the line go for this thing, and its app says that it is there
    /// still, as it was. A count takes longer than a place next to a video looks
    /// the same.
    async fn is_there_still(&self, cmd: &Command, frame: &Rc<Frame>, verdict: &Verdict) -> bool {
        let Some(at) = cmd.point().filter(|at| verdict.let_go && cmd.end_point() == Some(*at)) else {
            return false;
        };
        let there = self.parts.hands.under(at, frame).await;
        there.is_some() && there == verdict.target
    }

    /// `point X Y` on a known element points at the element: the client then
    /// flies to its exact place and not to the model's guess.
    fn on_element(&self, cmd: &Command) -> Option<Command> {
        let Verb::Point(Place::At(at), label) = &cmd.verb else {
            return None;
        };
        let target = self.table()?.elements.at(*at)?;
        Some(Command {
            verb: Verb::Point(Place::On(target), label.clone()),
            written: cmd.written.clone(),
        })
    }
}

/// Where the client shows that a line will act. Taken back if it never does,
/// also when the run is stopped in the middle of the check.
struct Preview<'a> {
    hands: &'a dyn Hands,
    id: LineId,
    sent: Cell<bool>,
}

impl Drop for Preview<'_> {
    fn drop(&mut self) {
        if !self.sent.get() {
            self.hands.withdraw(self.id);
        }
    }
}
